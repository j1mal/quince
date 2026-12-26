//! Connected textures, in the format OptiFine set for resource packs
//! (`optifine/ctm/*.properties`), as Continuity shows them on 1.20.1: a face
//! takes another image by its neighbours or its place, or gets a neighbour's
//! edge drawn over it. The export lists the rules in
//! `assets/pomme/connected_textures.json`.
//!
//! Not supported, and logged: `ctm_compact`, `repeat` and the overlay kinds
//! other than `overlay` itself, `heights`, `name`, `orient`, `symmetry`,
//! `linked` and `innerSeams`. `connect=tile` compares the blocks.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{LazyLock, Mutex, OnceLock};

use pomme_block::BlockState;

use crate::assets::AssetId;
use crate::resources::{ResourceManager, resource_id};
use crate::world::block::model::{Direction, TextureId, determine_tint};
use crate::world::block::render_assets::Tint;
use crate::world::block::{BlockStateData, BlockStateTable, FaceCover};

/// Continuity's `CtmBakedModel.PASSES`: a tile may itself have a rule.
const PASSES: usize = 4;
/// Far more than any pack has.
const MAX_RULES: usize = 4096;
const MAX_TILES: usize = 256;

/// One file, in the order the packs apply.
#[derive(serde::Deserialize)]
struct RuleFile {
    /// Its id, which the tiles are named from.
    path: String,
    properties: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Method {
    Ctm,
    Horizontal,
    Vertical,
    HorizontalVertical,
    VerticalHorizontal,
    Top,
    Random,
    Fixed,
    Overlay,
}

impl Method {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "ctm" | "glass" => Self::Ctm,
            "horizontal" | "bookshelf" => Self::Horizontal,
            "vertical" => Self::Vertical,
            "horizontal+vertical" | "h+v" => Self::HorizontalVertical,
            "vertical+horizontal" | "v+h" => Self::VerticalHorizontal,
            "top" | "sandstone" => Self::Top,
            "random" => Self::Random,
            "fixed" => Self::Fixed,
            "overlay" => Self::Overlay,
            _ => return None,
        })
    }

    /// Whether so many tiles will do; a rule with too few isn't used.
    fn takes(self, tiles: usize) -> bool {
        match self {
            Self::Ctm => tiles >= 47,
            Self::Horizontal | Self::Vertical => tiles == 4,
            Self::HorizontalVertical | Self::VerticalHorizontal => tiles == 7,
            Self::Top | Self::Fixed => tiles == 1,
            Self::Random => tiles >= 1,
            Self::Overlay => tiles >= 17,
        }
    }
}

/// `name` or `name:property=value,value`.
#[derive(Debug, PartialEq)]
struct BlockMatch {
    id: String,
    properties: Vec<(String, Vec<String>)>,
}

impl BlockMatch {
    fn parse(entry: &str) -> Option<Self> {
        let mut parts = entry.split(':').peekable();
        let first = parts.next()?;
        let id = match parts.next_if(|part| !part.contains('=')) {
            Some(path) if first != "minecraft" => format!("{first}:{path}"),
            Some(path) => path.to_owned(),
            None => first.to_owned(),
        };
        let properties = parts.map(|part| {
            let (name, values) = part.split_once('=')?;
            Some((
                name.to_owned(),
                values.split(',').map(str::to_owned).collect(),
            ))
        });
        Some(Self {
            id,
            properties: properties.collect::<Option<_>>()?,
        })
    }

    fn is(&self, block: &BlockStateData) -> bool {
        self.id == block.id()
            && self.properties.iter().all(|(name, values)| {
                block
                    .properties()
                    .get(name)
                    .is_some_and(|value| values.iter().any(|v| v == value))
            })
    }
}

#[derive(Debug)]
struct Rule {
    method: Method,
    blocks: Option<Vec<BlockMatch>>,
    textures: Option<HashSet<String>>,
    tiles: Vec<TextureId>,
    /// By `Direction`; every face when unset.
    faces: Option<[bool; 6]>,
    /// The biomes it applies in, or with a set flag, the others.
    biomes: Option<(bool, HashSet<String>)>,
    /// How often each tile is picked.
    weights: Vec<u32>,
    connect_state: bool,
    connect_blocks: Option<Vec<BlockMatch>>,
    tint: Tint,
}

/// The mesher's view of the blocks around the one it draws.
pub(super) trait Blocks {
    fn block(&self, pos: [i32; 3]) -> &BlockStateData;
    fn state(&self, pos: [i32; 3]) -> BlockState;
    fn biome_name(&self, pos: [i32; 3]) -> &'static str;
}

/// A quad's corners, in the block and in its texture.
#[derive(Clone, Copy)]
pub(super) struct Quadrilateral<'a> {
    pub positions: &'a [[f32; 3]; 4],
    pub uvs: &'a [[f32; 2]; 4],
}

impl Quadrilateral<'_> {
    /// Only a whole side of the block takes overlays.
    fn is_whole_face(&self) -> bool {
        let whole = |at: f32| at.abs() < 1e-4 || (at - 1.0).abs() < 1e-4;
        self.positions.iter().flatten().all(|&at| whole(at))
    }
}

/// The block being drawn.
#[derive(Clone, Copy)]
pub(super) struct Spot<'a> {
    pub pos: [i32; 3],
    pub state: BlockState,
    pub block: &'a BlockStateData,
}

/// An edge drawn over a face.
pub(super) struct Overlay {
    pub face: Direction,
    pub tile: TextureId,
    pub tint: Tint,
}

/// The rules of a block, as indices in their order.
type RuleSet = Box<[u16]>;

#[derive(Default)]
pub(crate) struct ConnectedTextures {
    rules: Vec<Rule>,
    /// By block state, of the rules that name blocks: an index into `sets`
    /// plus one. Filled at the first block, which brings the state table.
    states: OnceLock<(Vec<u16>, Vec<RuleSet>)>,
    /// By texture, of the rules that name none.
    textures: HashMap<TextureId, RuleSet>,
}

impl ConnectedTextures {
    /// The rules' file, empty without one.
    pub(super) fn read(resources: &dyn ResourceManager) -> Vec<u8> {
        let id = resource_id!("pomme:connected_textures.json");
        crate::assets::resource_content(resources, &id)
            .ok()
            .and_then(|content| content.read_all().ok())
            .unwrap_or_default()
    }

    pub(super) fn parse(json: &[u8]) -> Self {
        if json.is_empty() {
            return Self::default();
        }
        let files: Vec<RuleFile> = match serde_json::from_slice(json) {
            Ok(files) => files,
            Err(error) => {
                tracing::warn!("Connected textures: {error}");
                return Self::default();
            }
        };
        let mut rules = Vec::new();
        for file in files.iter().take(MAX_RULES) {
            match Rule::parse(file) {
                Ok(rule) => rules.push(rule),
                Err(why) => tracing::warn!("Connected textures {}: {why}", file.path),
            }
        }
        // The rules by texture go first.
        rules.sort_by_key(|rule| rule.textures.is_none());
        let names = TextureId::all_names();
        let mut textures: HashMap<TextureId, Vec<u16>> = HashMap::new();
        for (index, rule) in rules.iter().enumerate() {
            let Some(wanted) = rule.textures.as_ref().filter(|_| rule.blocks.is_none()) else {
                continue;
            };
            for name in &names {
                if wanted.contains(&canonical(name)) {
                    textures
                        .entry(TextureId::intern(name))
                        .or_default()
                        .push(index as u16);
                }
            }
        }
        if !rules.is_empty() {
            tracing::info!("{} connected texture rules", rules.len());
        }
        Self {
            rules,
            states: OnceLock::new(),
            textures: textures
                .into_iter()
                .map(|(texture, rules)| (texture, rules.into()))
                .collect(),
        }
    }

    /// Every tile, for the atlas.
    pub(crate) fn tiles(&self) -> impl Iterator<Item = &'static str> {
        self.rules
            .iter()
            .flat_map(|rule| &rule.tiles)
            .map(|tile| tile.name())
    }

    fn of_state(&self, state: BlockState, table: BlockStateTable) -> &[u16] {
        let (states, sets) = self.states.get_or_init(|| self.by_state(table));
        let set = states.get(u32::from(state) as usize).copied().unwrap_or(0);
        match usize::from(set).checked_sub(1) {
            Some(set) => &sets[set],
            None => &[],
        }
    }

    fn by_state(&self, table: BlockStateTable) -> (Vec<u16>, Vec<RuleSet>) {
        let mut by_id: HashMap<&str, Vec<u16>> = HashMap::new();
        for (index, rule) in self.rules.iter().enumerate() {
            for block in rule.blocks.iter().flatten() {
                let rules = by_id.entry(&block.id).or_default();
                if rules.last() != Some(&(index as u16)) {
                    rules.push(index as u16);
                }
            }
        }
        let mut known: HashMap<RuleSet, u16> = HashMap::new();
        let mut sets = Vec::new();
        let mut states = Vec::new();
        for id in 0.. {
            let Some(state) = table.try_state(id) else {
                break;
            };
            let block = table.block_state_data(state);
            let rules: RuleSet = by_id
                .get(block.id())
                .into_iter()
                .flatten()
                .copied()
                .filter(|&rule| {
                    let blocks = self.rules[usize::from(rule)].blocks.as_ref();
                    blocks.is_some_and(|blocks| matches(blocks, block))
                })
                .collect();
            states.push(if rules.is_empty() {
                0
            } else if let Some(&set) = known.get(&rules) {
                set
            } else if let Ok(set) = u16::try_from(sets.len() + 1) {
                sets.push(rules.clone());
                known.insert(rules, set);
                set
            } else {
                0
            });
        }
        (states, sets)
    }

    /// The rules for the block at `spot`; none for most.
    pub(super) fn at<'a>(&'a self, spot: Spot<'a>, table: BlockStateTable) -> Option<Faces<'a>> {
        if self.rules.is_empty() {
            return None;
        }
        let rules = self.of_state(spot.state, table);
        (!rules.is_empty() || !self.textures.is_empty()).then_some(Faces {
            all: self,
            rules,
            spot,
        })
    }
}

pub(super) struct Faces<'a> {
    all: &'a ConnectedTextures,
    rules: &'a [u16],
    spot: Spot<'a>,
}

impl Faces<'_> {
    /// The texture a quad facing `face` shows in place of its own, the edges
    /// drawn over it added to `overlays`.
    pub(super) fn texture(
        &self,
        blocks: &impl Blocks,
        texture: TextureId,
        quad: Quadrilateral<'_>,
        face: Direction,
        overlays: &mut Vec<Overlay>,
    ) -> TextureId {
        let of_texture = |texture| self.all.textures.get(&texture).map_or(&[][..], |set| set);
        if self.rules.is_empty() && of_texture(texture).is_empty() {
            return texture;
        }
        let mut shown = texture;
        let around = around(quad, face);
        for pass in 0..PASSES {
            let name = canonical(shown.name());
            let tile = merged(of_texture(shown), self.rules).find_map(|index| {
                let rule = self.all.rules.get(usize::from(index))?;
                // A later pass only takes the rules made for the tile.
                let named = rule.textures.as_ref().map(|wanted| wanted.contains(&name));
                if !named.unwrap_or(pass == 0) || !rule.allows(blocks, &self.spot, face) {
                    return None;
                }
                if rule.method == Method::Overlay {
                    if quad.is_whole_face() {
                        rule.overlay(blocks, &self.spot, face, overlays);
                    }
                    return None;
                }
                rule.tile(blocks, &self.spot, &around, face)
            });
            match tile {
                Some(tile) if tile != shown => shown = tile,
                _ => break,
            }
        }
        shown
    }
}

/// Two ascending lists as one.
fn merged<'a>(a: &'a [u16], b: &'a [u16]) -> impl Iterator<Item = u16> + 'a {
    let (mut a, mut b) = (a.iter().copied().peekable(), b.iter().copied().peekable());
    std::iter::from_fn(move || match (a.peek(), b.peek()) {
        (Some(x), Some(y)) if x <= y => a.next(),
        (Some(_), None) => a.next(),
        _ => b.next(),
    })
}

/// A texture's name in full: the atlas leaves out `minecraft:` and `block/`.
fn canonical(name: &str) -> String {
    let id = AssetId::parse(name);
    if id.path.contains('/') || name.contains(':') {
        format!("{}:{}", id.namespace, id.path)
    } else {
        format!("{}:block/{}", id.namespace, id.path)
    }
}

fn matches(blocks: &[BlockMatch], block: &BlockStateData) -> bool {
    blocks.iter().any(|wanted| wanted.is(block))
}

/// The world directions of a face's left, bottom, right and top, as its
/// texture lies on it.
fn around(quad: Quadrilateral<'_>, face: Direction) -> [Direction; 4] {
    let edge = |from: usize| {
        let to = from + 1;
        let side = |i| quad.positions[to][i] - quad.positions[from][i];
        let turn = |i| quad.uvs[to][i] - quad.uvs[from][i];
        ([side(0), side(1), side(2)], [turn(0), turn(1)])
    };
    let (mut right, mut down) = (None, None);
    for (side, [du, dv]) in [edge(0), edge(1)] {
        let (length, toward) = if du.abs() > dv.abs() {
            (du, &mut right)
        } else {
            (dv, &mut down)
        };
        if length != 0.0 {
            *toward = nearest(side.map(|s| s * length.signum()), face);
        }
    }
    match (right, down) {
        (Some(right), Some(down)) if right.axis() != down.axis() => {
            [right.opposite(), down, right, down.opposite()]
        }
        _ => upright(face),
    }
}

/// The axis `along` runs closest to, other than the face's own.
fn nearest(along: [f32; 3], face: Direction) -> Option<Direction> {
    let axis = (0..3)
        .filter(|&axis| axis != face.axis())
        .max_by(|&a, &b| along[a].abs().total_cmp(&along[b].abs()))?;
    let wanted = along[axis];
    Direction::VALUES
        .into_iter()
        .find(|direction| direction.offset()[axis] as f32 * wanted > 0.0)
}

/// [`around`] for a texture that isn't turned.
pub(super) fn upright(face: Direction) -> [Direction; 4] {
    use Direction::{Down, East, North, South, Up, West};
    match face {
        Down => [West, North, East, South],
        Up => [West, South, East, North],
        North => [East, Down, West, Up],
        South => [West, Down, East, Up],
        West => [North, Down, South, Up],
        East => [South, Down, North, Up],
    }
}

pub(super) fn step([x, y, z]: [i32; 3], direction: Direction) -> [i32; 3] {
    let [dx, dy, dz] = direction.offset();
    [x + dx, y + dy, z + dz]
}

pub(super) fn axis_of(block: &BlockStateData) -> Option<usize> {
    match block.properties().get("axis")? {
        "x" => Some(0),
        "y" => Some(1),
        "z" => Some(2),
        _ => None,
    }
}

/// A lying log's faces are named as if it stood.
fn standing(face: Direction, block: &BlockStateData) -> Direction {
    use Direction::{Down, East, North, South, Up, West};
    match (axis_of(block), face) {
        (Some(0), Up) => East,
        (Some(0), East) => Down,
        (Some(0), Down) => West,
        (Some(0), West) => Up,
        (Some(2), Up) => South,
        (Some(2), South) => Down,
        (Some(2), Down) => North,
        (Some(2), North) => Up,
        _ => face,
    }
}

fn is_full(block: &BlockStateData) -> bool {
    // Only the shapes that fill a part of the block are kept.
    block.collision_boxes().is_none()
}

impl Rule {
    fn parse(file: &RuleFile) -> Result<Self, String> {
        let get = |name: &str| {
            let value = file.properties.get(name)?.trim();
            (!value.is_empty()).then_some(value)
        };
        for unknown in [
            "heights",
            "name",
            "orient",
            "symmetry",
            "linked",
            "innerSeams",
        ] {
            if get(unknown).is_some_and(|value| value != "false") {
                return Err(format!("{unknown} isn't supported"));
            }
        }
        let method = get("method").unwrap_or("ctm");
        let method =
            Method::parse(method).ok_or_else(|| format!("method {method} isn't supported"))?;
        let blocks = |name: &str| {
            let list = get(name)?.split_whitespace().filter_map(BlockMatch::parse);
            Some(list.collect::<Vec<_>>())
        };
        let id = AssetId::parse(&file.path);
        let (folder, name) = id.path.rsplit_once('/').unwrap_or(("", id.path));
        let base = name.strip_suffix(".properties").unwrap_or(name);
        let mut matched = blocks("matchBlocks");
        let textures = get("matchTiles").map(|list| {
            let names = list.split_whitespace().map(|name| {
                let id = AssetId::parse(name.strip_suffix(".png").unwrap_or(name));
                let path = id.path.strip_prefix("textures/").unwrap_or(id.path);
                let block = if path.contains('/') { "" } else { "block/" };
                format!("{}:{block}{path}", id.namespace)
            });
            names.collect::<HashSet<_>>()
        });
        if matched.is_none() && textures.is_none() {
            let block = base.strip_prefix("block_").ok_or("matches nothing")?;
            matched = Some(BlockMatch::parse(block).into_iter().collect());
        }
        let tiles = tiles(get("tiles").unwrap_or(""), id.namespace, folder)?;
        if !method.takes(tiles.len()) {
            return Err(format!("{} tiles don't suit it", tiles.len()));
        }
        let faces = get("faces").map(faces);
        let biomes = get("biomes").map(|list| {
            let others = list.starts_with('!');
            let names = list.trim_start_matches('!').split_whitespace();
            let names = names.map(|name| {
                let id = AssetId::parse(name);
                format!("{}:{}", id.namespace, id.path)
            });
            (others, names.collect())
        });
        let weights = get("weights").into_iter().flat_map(str::split_whitespace);
        let weights: Vec<u32> = weights.filter_map(|weight| weight.parse().ok()).collect();
        let tint = match (get("tintBlock"), get("tintIndex")) {
            (Some(block), Some(index)) => index.parse().map_or(Tint::None, |index| {
                let block = block.strip_prefix("minecraft:").unwrap_or(block);
                determine_tint(block, index, None)
            }),
            _ => Tint::None,
        };
        Ok(Self {
            connect_state: get("connect") == Some("state"),
            connect_blocks: blocks("connectBlocks"),
            method,
            blocks: matched,
            textures,
            tiles,
            faces,
            biomes,
            weights,
            tint,
        })
    }

    fn allows(&self, blocks: &impl Blocks, spot: &Spot<'_>, face: Direction) -> bool {
        let face_allowed = |faces: &[bool; 6]| faces[standing(face, spot.block) as usize];
        self.faces.as_ref().is_none_or(face_allowed)
            && self.biomes.as_ref().is_none_or(|(others, names)| {
                names.contains(blocks.biome_name(spot.pos)) != *others
            })
    }

    fn connects(&self, blocks: &impl Blocks, spot: &Spot<'_>, at: [i32; 3]) -> bool {
        if self.connect_state {
            blocks.state(at) == spot.state
        } else {
            blocks.block(at).id() == spot.block.id()
        }
    }

    fn tile(
        &self,
        blocks: &impl Blocks,
        spot: &Spot<'_>,
        around: &[Direction; 4],
        face: Direction,
    ) -> Option<TextureId> {
        let linked = |sides: &[usize]| {
            let at = sides.iter().fold(spot.pos, |at, &i| step(at, around[i]));
            self.connects(blocks, spot, at)
        };
        const LEFT: usize = 0;
        const DOWN: usize = 1;
        const RIGHT: usize = 2;
        const UP: usize = 3;
        let row = |left, right| match (left, right) {
            (false, true) => 0,
            (true, true) => 1,
            (true, false) => 2,
            (false, false) => 3,
        };
        let across = || row(linked(&[LEFT]), linked(&[RIGHT]));
        let upward = || row(linked(&[DOWN]), linked(&[UP]));
        // The second direction leaves out neighbours that link up the first
        // way themselves.
        let free = |side, a, b| linked(&[side]) && !linked(&[side, a]) && !linked(&[side, b]);
        let second = |tile| if tile == 3 { 3 } else { 4 + tile };
        let index = match self.method {
            Method::Ctm => {
                let side = [LEFT, DOWN, RIGHT, UP].map(|side| linked(&[side]));
                let corner = [(0, 1), (1, 2), (2, 3), (3, 0)]
                    .map(|(a, b)| side[a] && side[b] && linked(&[a, b]));
                ctm_tile(side, corner)
            }
            Method::Horizontal => across(),
            Method::Vertical => upward(),
            Method::HorizontalVertical => match across() {
                3 => second(row(free(DOWN, LEFT, RIGHT), free(UP, LEFT, RIGHT))),
                tile => tile,
            },
            Method::VerticalHorizontal => match upward() {
                3 => second(row(free(LEFT, DOWN, UP), free(RIGHT, DOWN, UP))),
                tile => tile,
            },
            Method::Top => {
                let axis = axis_of(spot.block).unwrap_or(1);
                if face.axis() == axis {
                    return None;
                }
                let up = [Direction::East, Direction::Up, Direction::South][axis];
                if !self.connects(blocks, spot, step(spot.pos, up)) {
                    return None;
                }
                0
            }
            Method::Random => self.pick(random(spot.pos, face)),
            Method::Fixed => 0,
            Method::Overlay => return None,
        };
        self.tiles.get(index).copied()
    }

    fn pick(&self, random: i32) -> usize {
        let count = self.tiles.len();
        let weight = |tile: usize| self.weights.get(tile).copied().unwrap_or(1);
        let sum: u64 = (0..count).map(|tile| u64::from(weight(tile))).sum();
        let mut left = u64::from(random.unsigned_abs()) % sum.max(1);
        for tile in 0..count {
            let weight = u64::from(weight(tile));
            if left < weight {
                return tile;
            }
            left -= weight;
        }
        0
    }

    /// The edges that the blocks beside a face lay over it.
    fn overlay(
        &self,
        blocks: &impl Blocks,
        spot: &Spot<'_>,
        face: Direction,
        out: &mut Vec<Overlay>,
    ) {
        let around = upright(face);
        // A neighbour whose own face is covered neither lays an edge nor
        // passes one on.
        let open = |at| !is_solid(blocks.block(step(at, face)));
        let lays = |at| {
            let block = blocks.block(at);
            is_full(block)
                && self
                    .connect_blocks
                    .as_ref()
                    .is_none_or(|wanted| matches(wanted, block))
                && !self.connects(blocks, spot, at)
        };
        let beside = around.map(|side| step(spot.pos, side));
        let seen = beside.map(open);
        let edges = [0, 1, 2, 3].map(|i| seen[i] && lays(beside[i]));
        let same = [0, 1, 2, 3].map(|i| {
            let wanted = self.blocks.as_ref();
            seen[i] && wanted.is_none_or(|wanted| matches(wanted, blocks.block(beside[i])))
        });
        // The corner between side `i` and the next.
        let corner = |i: usize| {
            let at = step(beside[i], around[(i + 1) % 4]);
            (same[i] || same[(i + 1) % 4]) && open(at) && lays(at)
        };
        const CORNERS: [usize; 4] = [2, 0, 14, 16];
        let mut add = |index: usize| {
            if let Some(&tile) = self.tiles.get(index) {
                let tint = self.tint;
                out.push(Overlay { face, tile, tint });
            }
        };
        let (sides, corners): (&[usize], &[usize]) = match edges {
            [true, true, true, true] => (&[8], &[]),
            [true, true, true, false] => (&[5], &[]),
            [true, true, false, true] => (&[6], &[]),
            [true, false, true, true] => (&[13], &[]),
            [false, true, true, true] => (&[12], &[]),
            [true, false, true, false] => (&[9, 7], &[]),
            [false, true, false, true] => (&[1, 15], &[]),
            [true, true, false, false] => (&[4], &[2]),
            [false, true, true, false] => (&[3], &[3]),
            [false, false, true, true] => (&[10], &[0]),
            [true, false, false, true] => (&[11], &[1]),
            [true, false, false, false] => (&[9], &[1, 2]),
            [false, true, false, false] => (&[1], &[2, 3]),
            [false, false, true, false] => (&[7], &[3, 0]),
            [false, false, false, true] => (&[15], &[0, 1]),
            [false, false, false, false] => (&[], &[0, 1, 2, 3]),
        };
        sides.iter().for_each(|&tile| add(tile));
        for &i in corners {
            if corner(i) {
                add(CORNERS[i]);
            }
        }
    }
}

fn is_solid(block: &BlockStateData) -> bool {
    Direction::VALUES
        .into_iter()
        .all(|face| matches!(block.render().face_cover(face), FaceCover::Full))
}

/// `tiles`: numbers, ranges and names, beside the file unless they say where.
fn tiles(list: &str, namespace: &str, folder: &str) -> Result<Vec<TextureId>, String> {
    let mut found = Vec::new();
    let mut add = |name: &str| {
        let id = if name.contains(':') {
            AssetId::parse(name)
        } else {
            AssetId {
                namespace,
                path: name,
            }
        };
        let path = id.path.strip_suffix(".png").unwrap_or(id.path);
        let path = path.strip_prefix("./").unwrap_or(path);
        // The export keeps the tiles beside the block textures.
        found.push(TextureId::intern(&match path.strip_prefix("textures/") {
            Some(path) => format!("{}:{path}", id.namespace),
            None if path.contains('/') => format!("{}:block/{path}", id.namespace),
            None => format!("{}:block/{folder}/{path}", id.namespace),
        }));
    };
    let mut count = 0;
    for token in list
        .split([' ', ',', '\t'])
        .filter(|token| !token.is_empty())
    {
        let range = token
            .split_once('-')
            .and_then(|(from, to)| Some((from.parse::<usize>().ok()?, to.parse::<usize>().ok()?)));
        let (from, to) = range.unwrap_or((0, 0));
        count += to.saturating_sub(from).saturating_add(1);
        if count > MAX_TILES {
            return Err("too many tiles".into());
        }
        if range.is_some() {
            (from..=to).for_each(|tile| add(&tile.to_string()));
        } else {
            add(token);
        }
    }
    Ok(found)
}

fn faces(list: &str) -> [bool; 6] {
    use Direction::{Down, East, North, South, Up, West};
    let mut faces = [false; 6];
    for name in list.split([' ', ',']) {
        let named: &[Direction] = match name.to_ascii_lowercase().as_str() {
            "bottom" | "down" => &[Down],
            "top" | "up" => &[Up],
            "north" => &[North],
            "south" => &[South],
            "west" => &[West],
            "east" => &[East],
            "sides" => &[North, South, West, East],
            "all" => &Direction::VALUES,
            _ => &[],
        };
        for &face in named {
            faces[face as usize] = true;
        }
    }
    faces
}

/// The place of a face among the 47 tiles of a `ctm`, by which of its left,
/// bottom, right and top sides connect, and the corners after each of them.
fn ctm_tile([left, down, right, up]: [bool; 4], corner: [bool; 4]) -> usize {
    let [down_left, down_right, up_right, up_left] = corner;
    match (left, down, right, up) {
        (false, false, false, false) => 0,
        (false, false, true, false) => 1,
        (true, false, true, false) => 2,
        (true, false, false, false) => 3,
        (false, true, false, false) => 12,
        (false, true, false, true) => 24,
        (false, false, false, true) => 36,
        (false, true, true, false) => pick(down_right, 13, 4),
        (true, true, false, false) => pick(down_left, 15, 5),
        (false, false, true, true) => pick(up_right, 37, 16),
        (true, false, false, true) => pick(up_left, 39, 17),
        (false, true, true, true) => match (down_right, up_right) {
            (false, false) => 6,
            (true, false) => 28,
            (false, true) => 30,
            (true, true) => 25,
        },
        (true, true, true, false) => match (down_left, down_right) {
            (false, false) => 7,
            (true, false) => 29,
            (false, true) => 31,
            (true, true) => 14,
        },
        (true, false, true, true) => match (up_right, up_left) {
            (false, false) => 18,
            (true, false) => 40,
            (false, true) => 42,
            (true, true) => 38,
        },
        (true, true, false, true) => match (up_left, down_left) {
            (false, false) => 19,
            (true, false) => 41,
            (false, true) => 43,
            (true, true) => 27,
        },
        (true, true, true, true) => {
            let bits = corner
                .iter()
                .rev()
                .fold(0, |bits, &set| bits << 1 | usize::from(set));
            [46, 21, 9, 22, 8, 34, 23, 45, 20, 10, 35, 44, 11, 32, 33, 26][bits]
        }
    }
}

fn pick(corner: bool, with: usize, without: usize) -> usize {
    if corner { with } else { without }
}

/// The number a face draws its random tile by: the block's own seed, mixed
/// with the face as Continuity does.
fn random([x, y, z]: [i32; 3], face: Direction) -> i32 {
    const GOLDEN: i64 = -7046029254386353131;
    let side = {
        let mut bits = GOLDEN.wrapping_mul(1 + face as i64);
        bits = (bits ^ ((bits as u64) >> 30) as i64).wrapping_mul(-4658895280553007687);
        bits = (bits ^ ((bits as u64) >> 27) as i64).wrapping_mul(-7723592293110705685);
        bits ^ ((bits as u64) >> 31) as i64
    };
    let mut bits = (crate::world::block::position_seed(x, y, z) ^ side).wrapping_add(GOLDEN);
    bits = (bits ^ ((bits as u64) >> 33) as i64).wrapping_mul(7109453100751455733);
    bits = (bits ^ ((bits as u64) >> 28) as i64).wrapping_mul(-3808689974395783757);
    ((bits as u64) >> 32) as i32
}

/// A biome's id in full, kept for the whole run: there are only so many.
pub(crate) fn biome_name(id: &str) -> &'static str {
    static NAMES: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Mutex::default);
    let id = AssetId::parse(id);
    let name = format!("{}:{}", id.namespace, id.path);
    let Ok(mut names) = NAMES.lock() else {
        return "";
    };
    if let Some(known) = names.get(name.as_str()) {
        return known;
    }
    let name: &'static str = name.leak();
    names.insert(name);
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(properties: &[(&str, &str)]) -> Result<Rule, String> {
        Rule::parse(&RuleFile {
            path: "minecraft:optifine/ctm/glass/glass.properties".into(),
            properties: properties
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
        })
    }

    /// Connects where `there` says so.
    struct World(Vec<[i32; 3]>, BlockStateTable);

    impl World {
        fn new(there: &[[i32; 3]]) -> Self {
            Self(there.to_vec(), BlockStateTable::native())
        }

        fn spot(&self) -> Spot<'_> {
            Spot {
                pos: [0; 3],
                state: self.state([0; 3]),
                block: self.block([0; 3]),
            }
        }
    }

    impl Blocks for World {
        fn block(&self, pos: [i32; 3]) -> &BlockStateData {
            self.1.block_state_data(self.state(pos))
        }

        fn state(&self, pos: [i32; 3]) -> BlockState {
            let name = if pos == [0; 3] || self.0.contains(&pos) {
                "glass"
            } else {
                "air"
            };
            self.1.first_state_of(name).unwrap()
        }

        fn biome_name(&self, _: [i32; 3]) -> &'static str {
            "minecraft:plains"
        }
    }

    fn tile(rule: &Rule, there: &[[i32; 3]]) -> String {
        let world = World::new(there);
        let tile = rule.tile(
            &world,
            &world.spot(),
            &upright(Direction::North),
            Direction::North,
        );
        let name = tile.unwrap().name();
        name.rsplit('/').next().unwrap().to_owned()
    }

    // Facing the north side, east is left.
    const LEFT: [i32; 3] = [1, 0, 0];
    const RIGHT: [i32; 3] = [-1, 0, 0];
    const UP: [i32; 3] = [0, 1, 0];
    const DOWN: [i32; 3] = [0, -1, 0];

    #[test]
    fn glass_joins_its_neighbours() {
        let glass = [
            ("matchBlocks", "glass"),
            ("method", "ctm"),
            ("tiles", "0-46"),
        ];
        let glass = rule(&glass).unwrap();
        assert_eq!(tile(&glass, &[]), "0");
        assert_eq!(tile(&glass, &[RIGHT]), "1");
        assert_eq!(tile(&glass, &[LEFT]), "3");
        assert_eq!(tile(&glass, &[LEFT, RIGHT]), "2");
        assert_eq!(tile(&glass, &[DOWN, RIGHT]), "4");
        assert_eq!(tile(&glass, &[DOWN, RIGHT, [-1, -1, 0]]), "13");
        assert_eq!(tile(&glass, &[UP, DOWN, LEFT, RIGHT]), "46");
        let all: Vec<_> = (-1..2)
            .flat_map(|x| (-1..2).map(move |y| [x, y, 0]))
            .collect();
        assert_eq!(tile(&glass, &all), "26");
    }

    #[test]
    fn every_arrangement_has_a_tile_of_its_own() {
        let mut seen = HashSet::new();
        for bits in 0..256 {
            let bit = |i: usize| bits >> i & 1 == 1;
            let side = [0, 1, 2, 3].map(bit);
            let corner = [0, 1, 2, 3].map(|i| side[i] && side[(i + 1) % 4] && bit(4 + i));
            seen.insert(ctm_tile(side, corner));
        }
        assert_eq!(seen.len(), 47);
        assert_eq!(seen.into_iter().max(), Some(46));
    }

    #[test]
    fn rows_and_columns() {
        let logs = [
            ("matchBlocks", "glass"),
            ("method", "horizontal"),
            ("tiles", "0-3"),
        ];
        let logs = rule(&logs).unwrap();
        assert_eq!(tile(&logs, &[RIGHT]), "0");
        assert_eq!(tile(&logs, &[LEFT, RIGHT]), "1");
        assert_eq!(tile(&logs, &[LEFT]), "2");
        assert_eq!(tile(&logs, &[UP]), "3");
        let both = [
            ("matchBlocks", "glass"),
            ("method", "vertical+horizontal"),
            ("tiles", "0-6"),
        ];
        let both = rule(&both).unwrap();
        assert_eq!(tile(&both, &[UP]), "0");
        assert_eq!(tile(&both, &[DOWN, LEFT]), "2");
        assert_eq!(tile(&both, &[LEFT, RIGHT]), "5");
        // The left block belongs to a column.
        assert_eq!(tile(&both, &[LEFT, RIGHT, [1, 1, 0]]), "4");
    }

    #[test]
    fn a_turned_texture_turns_its_sides() {
        let positions = [[1.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3], [0.0, 1.0, 0.0]];
        let mut uvs = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        let sides = |uvs: &[[f32; 2]; 4]| {
            let positions = &positions;
            around(Quadrilateral { positions, uvs }, Direction::North)
        };
        assert_eq!(sides(&uvs), upright(Direction::North));
        uvs.rotate_left(1);
        use Direction::{Down, East, Up, West};
        assert_eq!(sides(&uvs), [Up, East, Down, West]);
    }

    #[test]
    fn rules_the_format_refuses() {
        assert!(rule(&[("matchBlocks", "glass"), ("tiles", "0-16")]).is_err());
        assert!(rule(&[("matchBlocks", "glass"), ("tiles", "0-99999999999")]).is_err());
        assert!(rule(&[("tiles", "0-46")]).is_err());
        assert!(rule(&[("method", "sparkle"), ("tiles", "0")]).is_err());
        let named = rule(&[("matchTiles", "birch_leaves"), ("tiles", "0-46")]).unwrap();
        assert!(named.textures.unwrap().contains(&canonical("birch_leaves")));
        assert_eq!(
            named.tiles[7].name(),
            "minecraft:block/optifine/ctm/glass/7"
        );
    }

    #[test]
    fn grass_grows_over_the_edge_of_stone() {
        struct Lawn(BlockStateTable);
        impl Blocks for Lawn {
            fn block(&self, pos: [i32; 3]) -> &BlockStateData {
                self.0.block_state_data(self.state(pos))
            }
            fn state(&self, [x, y, _]: [i32; 3]) -> BlockState {
                let name = match (x, y) {
                    (_, 1..) => "air",
                    (..0, _) => "grass_block",
                    _ => "stone",
                };
                self.0.first_state_of(name).unwrap()
            }
            fn biome_name(&self, _: [i32; 3]) -> &'static str {
                ""
            }
        }
        let grass = rule(&[
            ("matchBlocks", "stone"),
            ("connectBlocks", "grass_block"),
            ("method", "overlay"),
            ("tiles", "0-16"),
            ("tintIndex", "0"),
            ("tintBlock", "grass_block"),
        ])
        .unwrap();
        let lawn = Lawn(BlockStateTable::native());
        let mut out = Vec::new();
        let state = lawn.state([0; 3]);
        let spot = Spot {
            pos: [0; 3],
            state,
            block: lawn.0.block_state_data(state),
        };
        grass.overlay(&lawn, &spot, Direction::Up, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].tile, grass.tiles[9]);
        assert_eq!(out[0].tint, Tint::Grass);
    }

    #[test]
    fn blocks_are_matched_by_state() {
        let wanted = BlockMatch::parse("minecraft:oak_log:axis=x,z").unwrap();
        assert_eq!(wanted.id, "oak_log");
        assert_eq!(
            wanted.properties,
            [("axis".to_owned(), vec!["x".to_owned(), "z".to_owned()])]
        );
        assert_eq!(BlockMatch::parse("byg:x").unwrap().id, "byg:x");
    }
}
