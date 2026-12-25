//! The blocks that Athena, a mod for connected textures, shapes from what is
//! beside them: Chipped's glass, panes, pillars, carpets and large patterns.
//! The export lists them in `assets/pomme/connected_models.json`.

use std::collections::HashMap;

use super::connected::{Blocks, Spot, axis_of, step, upright};
use crate::resources::{ResourceManager, resource_id};
use crate::world::block::model::{BakedQuad, Direction, TextureId};
use crate::world::block::render_assets::Tint;

#[derive(serde::Deserialize)]
struct Entry {
    loader: String,
    textures: HashMap<String, String>,
    #[serde(default = "one")]
    width: i32,
    #[serde(default = "one")]
    height: i32,
}

fn one() -> i32 {
    1
}

/// The images of a connected face, each used by the quarter: which one
/// depends on the two sides at that corner, and what is past it.
#[derive(Debug)]
struct Pieces {
    /// Neither side connects.
    alone: TextureId,
    /// Both connect, and the block past the corner too.
    empty: TextureId,
    /// Both connect, but not the one past the corner.
    center: TextureId,
    vertical: TextureId,
    horizontal: TextureId,
}

impl Pieces {
    fn pick(&self, vertical: bool, horizontal: bool, corner: bool) -> TextureId {
        match (vertical, horizontal) {
            (true, true) if corner => self.empty,
            (true, true) => self.center,
            (true, false) => self.vertical,
            (false, true) => self.horizontal,
            (false, false) => self.alone,
        }
    }
}

/// The images along a pillar.
#[derive(Debug)]
struct Column {
    /// Its ends.
    cap: TextureId,
    top: TextureId,
    center: TextureId,
    bottom: TextureId,
    alone: TextureId,
}

impl Column {
    fn pick(&self, above: bool, below: bool) -> TextureId {
        match (above, below) {
            (true, true) => self.center,
            (true, false) => self.bottom,
            (false, true) => self.top,
            (false, false) => self.alone,
        }
    }
}

#[derive(Debug)]
enum Shape {
    Cube(Pieces),
    Carpet(Pieces),
    Pane(Pieces),
    /// A pillar along the block's axis.
    Pillar(Column),
    /// One that only stands.
    UprightPillar(Column),
    PanePillar(Column),
    /// A picture of so many blocks across and up.
    Giant(i32, i32, Vec<TextureId>),
}

/// The widest picture allowed, in blocks.
const MAX_GIANT: i32 = 16;

#[derive(Default)]
pub(crate) struct AthenaModels(HashMap<String, Shape>);

/// Where a face's image points: its left, bottom, right and top.
type Frame = [Direction; 4];

/// Part of a face: left, right, bottom and top, from its lower left corner.
type Part = [f32; 4];

const WHOLE: Part = [0.0, 1.0, 0.0, 1.0];
const NEAR: f32 = 7.0 / 16.0;
const FAR: f32 = 9.0 / 16.0;

impl AthenaModels {
    pub(super) fn read(resources: &dyn ResourceManager) -> Vec<u8> {
        let id = resource_id!("pomme:connected_models.json");
        crate::assets::resource_content(resources, &id)
            .ok()
            .and_then(|content| content.read_all().ok())
            .unwrap_or_default()
    }

    pub(super) fn parse(json: &[u8]) -> Self {
        if json.is_empty() {
            return Self::default();
        }
        let entries: HashMap<String, Entry> = match serde_json::from_slice(json) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!("Connected models: {error}");
                return Self::default();
            }
        };
        let shapes = entries.into_iter().filter_map(|(block, entry)| {
            let shape = Shape::parse(&entry);
            if shape.is_none() {
                tracing::warn!("Connected model of {block}: can't use {}", entry.loader);
            }
            Some((block, shape?))
        });
        Self(shapes.collect())
    }

    pub(super) fn textures(&self) -> impl Iterator<Item = &'static str> {
        self.0
            .values()
            .flat_map(Shape::textures)
            .map(TextureId::name)
    }

    /// The block's quads where it stands; none for a block of no such mod.
    pub(super) fn quads(&self, blocks: &impl Blocks, spot: Spot<'_>) -> Option<Vec<BakedQuad>> {
        if self.0.is_empty() {
            return None;
        }
        let shape = self.0.get(spot.block.id())?;
        let mut quads = Vec::new();
        for face in Direction::VALUES {
            shape.face(blocks, &spot, face, &mut quads);
        }
        Some(quads)
    }
}

impl Shape {
    fn parse(entry: &Entry) -> Option<Self> {
        let texture = |name: &str| Some(TextureId::intern(entry.textures.get(name)?));
        let pieces = || {
            Some(Pieces {
                alone: texture("particle")?,
                empty: texture("empty")?,
                center: texture("center")?,
                vertical: texture("vertical")?,
                horizontal: texture("horizontal")?,
            })
        };
        let column = || {
            Some(Column {
                cap: texture("particle")?,
                top: texture("top")?,
                center: texture("center")?,
                bottom: texture("bottom")?,
                alone: texture("self")?,
            })
        };
        Some(match entry.loader.as_str() {
            "athena:ctm" => Self::Cube(pieces()?),
            "athena:carpet_ctm" => Self::Carpet(pieces()?),
            "athena:pane_ctm" => Self::Pane(pieces()?),
            "athena:pillar" => Self::Pillar(column()?),
            "athena:limited_pillar" => Self::UprightPillar(column()?),
            "athena:pane_pillar" => Self::PanePillar(column()?),
            "athena:giant" => {
                let (width, height) = (entry.width, entry.height);
                if !(1..=MAX_GIANT).contains(&width) || !(1..=MAX_GIANT).contains(&height) {
                    return None;
                }
                let tiles = (1..=width * height).map(|tile| texture(&tile.to_string()));
                Self::Giant(width, height, tiles.collect::<Option<_>>()?)
            }
            _ => return None,
        })
    }

    fn textures(&self) -> Vec<TextureId> {
        match self {
            Self::Cube(p) | Self::Carpet(p) | Self::Pane(p) => {
                vec![p.alone, p.empty, p.center, p.vertical, p.horizontal]
            }
            Self::Pillar(c) | Self::UprightPillar(c) | Self::PanePillar(c) => {
                vec![c.cap, c.top, c.center, c.bottom, c.alone]
            }
            Self::Giant(_, _, tiles) => tiles.clone(),
        }
    }

    fn face(
        &self,
        blocks: &impl Blocks,
        spot: &Spot<'_>,
        face: Direction,
        out: &mut Vec<BakedQuad>,
    ) {
        let frame = upright(face);
        let next = |toward: Direction| step(spot.pos, toward);
        let same_block = |at| blocks.block(at).id() == spot.block.id();
        let same_state = |at| blocks.state(at) == spot.state;
        match self {
            Self::Cube(_) | Self::UprightPillar(_) if same_block(next(face)) => {}
            Self::Cube(pieces) => {
                let sides = Sides::of(spot.pos, &frame, same_state);
                sides.quarters(pieces, |texture, part| {
                    out.push(quad(texture, face, &frame, part, 0.0));
                });
            }
            Self::Carpet(pieces) => {
                let (down, up) = (Direction::Down, Direction::Up);
                if face != down && face != up {
                    let part = [0.0, 1.0, 0.0, 1.0 / 16.0];
                    out.push(quad(pieces.alone, face, &frame, part, 0.0));
                    return;
                }
                let depth = if face == up { 15.0 / 16.0 } else { 0.0 };
                let sides = Sides::of(spot.pos, &frame, same_state);
                sides.quarters(pieces, |texture, part| {
                    out.push(quad(texture, face, &frame, part, depth));
                });
            }
            Self::Pillar(column) => {
                let axis = axis_of(spot.block).unwrap_or(1);
                if face.axis() == axis {
                    out.push(quad(column.cap, face, &frame, WHOLE, 0.0));
                    return;
                }
                let above = [Direction::West, Direction::Up, Direction::North][axis];
                let texture =
                    column.pick(same_state(next(above)), same_state(next(above.opposite())));
                out.push(quad(texture, face, &turned(frame, above), WHOLE, 0.0));
            }
            Self::UprightPillar(column) => {
                let texture = if face.axis() == 1 {
                    column.cap
                } else {
                    column.pick(
                        same_block(next(Direction::Up)),
                        same_block(next(Direction::Down)),
                    )
                };
                out.push(quad(texture, face, &frame, WHOLE, 0.0));
            }
            Self::Giant(width, height, tiles) => {
                let [x, y, z] = spot.pos.map(i32::wrapping_abs);
                let mirrored = |at: i32| (width - 1).wrapping_sub(at).wrapping_abs();
                let (across, up) = match face {
                    Direction::East => (mirrored(z), y),
                    Direction::West => (z, y),
                    Direction::North => (mirrored(x), y),
                    Direction::South => (x, y),
                    Direction::Down => (x, mirrored(z)),
                    Direction::Up => (x, z),
                };
                let index = across.rem_euclid(*width) + up.rem_euclid(*height) * height;
                let tile = usize::try_from(index).ok().and_then(|i| tiles.get(i));
                if let Some(&texture) = tile {
                    out.push(quad(texture, face, &frame, WHOLE, 0.0));
                }
            }
            Self::Pane(_) | Self::PanePillar(_) => self.pane(blocks, spot, face, out),
        }
    }

    fn pane(
        &self,
        blocks: &impl Blocks,
        spot: &Spot<'_>,
        face: Direction,
        out: &mut Vec<BakedQuad>,
    ) {
        let frame = upright(face);
        let next = |toward: Direction| step(spot.pos, toward);
        let edge = match self {
            Self::Pane(pieces) => pieces.alone,
            Self::PanePillar(column) => column.cap,
            _ => return,
        };
        let mut push = |texture, part, depth| out.push(quad(texture, face, &frame, part, depth));
        let reaches = |toward: Direction| joins(spot.block, toward);
        if face.axis() == 1 {
            // A pane of the same shape above hides the edge.
            if blocks.state(next(face)) == spot.state {
                return;
            }
            push(edge, [NEAR, FAR, NEAR, FAR], 0.0);
            for (toward, part) in frame.into_iter().zip([
                [0.0, NEAR, NEAR, FAR],
                [NEAR, FAR, 0.0, NEAR],
                [FAR, 1.0, NEAR, FAR],
                [NEAR, FAR, FAR, 1.0],
            ]) {
                if reaches(toward) {
                    push(edge, part, 0.0);
                }
            }
            return;
        }
        let [left, _, right, _] = frame;
        // Up to the arm that comes out of this face, if there is one.
        let arm = if reaches(face) { NEAR } else { FAR };
        // Only a pane that goes on to both sides connects.
        let connects = |at| {
            let block = blocks.block(at);
            block.id() == spot.block.id() && joins(block, left) && joins(block, right)
        };
        match (reaches(left), reaches(right)) {
            (true, true) => {
                let middle = if reaches(face) { NEAR } else { 0.5 };
                let pieces = match self {
                    Self::Pane(pieces) => pieces,
                    Self::PanePillar(column) => {
                        let above = connects(next(Direction::Up));
                        let texture = column.pick(above, connects(next(Direction::Down)));
                        push(texture, [0.0, middle, 0.0, 1.0], NEAR);
                        push(texture, [1.0 - middle, 1.0, 0.0, 1.0], NEAR);
                        return;
                    }
                    _ => return,
                };
                let sides = Sides::of(spot.pos, &frame, connects);
                sides.quarters(pieces, |texture, [from, to, low, high]| {
                    // The arm hides the middle.
                    let clear = |at: f32, inner: f32| if at == 0.5 { inner } else { at };
                    let part = [clear(from, 1.0 - middle), clear(to, middle), low, high];
                    push(texture, part, NEAR);
                });
            }
            (true, false) => push(edge, [0.0, arm, 0.0, 1.0], NEAR),
            (false, true) => push(edge, [1.0 - arm, 1.0, 0.0, 1.0], NEAR),
            (false, false) => {
                if !reaches(face) && blocks.block(next(face)).id() != spot.block.id() {
                    push(edge, [NEAR, FAR, 0.0, 1.0], NEAR);
                }
            }
        }
    }
}

/// What a face connects to around it.
struct Sides {
    /// Left, bottom, right and top.
    side: [bool; 4],
    /// The corner after each of them.
    corner: [bool; 4],
}

impl Sides {
    fn of(pos: [i32; 3], frame: &Frame, connects: impl Fn([i32; 3]) -> bool) -> Self {
        let at = frame.map(|toward| step(pos, toward));
        Self {
            side: at.map(&connects),
            corner: std::array::from_fn(|i| connects(step(at[i], frame[(i + 1) % 4]))),
        }
    }

    fn quarters(&self, pieces: &Pieces, mut push: impl FnMut(TextureId, Part)) {
        let [left, down, right, up] = self.side;
        let [down_left, down_right, up_right, up_left] = self.corner;
        if self.side == [true; 4] && self.corner == [true; 4] {
            // One image, unless the middle is cut out of it.
            push(pieces.empty, [0.0, 0.5, 0.0, 1.0]);
            push(pieces.empty, [0.5, 1.0, 0.0, 1.0]);
            return;
        }
        push(pieces.pick(up, left, up_left), [0.0, 0.5, 0.5, 1.0]);
        push(pieces.pick(up, right, up_right), [0.5, 1.0, 0.5, 1.0]);
        push(pieces.pick(down, left, down_left), [0.0, 0.5, 0.0, 0.5]);
        push(pieces.pick(down, right, down_right), [0.5, 1.0, 0.0, 0.5]);
    }
}

fn joins(block: &crate::world::block::BlockStateData, toward: Direction) -> bool {
    let name = match toward {
        Direction::North => "north",
        Direction::South => "south",
        Direction::West => "west",
        Direction::East => "east",
        Direction::Up | Direction::Down => return false,
    };
    block.properties().get(name) == Some("true")
}

/// The frame turned so that its image's top points to `top`.
fn turned(frame: Frame, top: Direction) -> Frame {
    let at = frame.iter().position(|&side| side == top).unwrap_or(3);
    std::array::from_fn(|i| frame[(at + 1 + i) % 4])
}

/// A part of the face, `depth` into the block, showing the same part of the
/// image.
fn quad(
    texture: TextureId,
    face: Direction,
    frame: &Frame,
    [left, right, bottom, top]: Part,
    depth: f32,
) -> BakedQuad {
    let positive = |direction: Direction| direction.offset()[direction.axis()] > 0;
    let along = |direction: Direction, at: f32| if positive(direction) { at } else { 1.0 - at };
    let corners = [(left, top), (left, bottom), (right, bottom), (right, top)];
    BakedQuad {
        positions: corners.map(|(u, v)| {
            let mut at = [0.0; 3];
            at[face.axis()] = along(face, 1.0 - depth);
            at[frame[2].axis()] = along(frame[2], u);
            at[frame[3].axis()] = along(frame[3], v);
            at
        }),
        uvs: corners.map(|(u, v)| [u, 1.0 - v]),
        texture,
        cullface: (depth == 0.0).then_some(face),
        tint: Tint::None,
        tint_index: None,
        shade_light: 1.0,
        shade_face: Some(face),
        emission: 0,
        ambient_occlusion: true,
    }
}

#[cfg(test)]
mod tests {
    use pomme_block::BlockState;

    use super::*;
    use crate::world::block::model::direction_from_positions;
    use crate::world::block::{BlockStateData, BlockStateTable};

    /// Glass at these places, air elsewhere.
    struct World(Vec<[i32; 3]>);

    impl Blocks for World {
        fn block(&self, pos: [i32; 3]) -> &BlockStateData {
            BlockStateTable::native().block_state_data(self.state(pos))
        }
        fn state(&self, pos: [i32; 3]) -> BlockState {
            let name = if self.0.contains(&pos) {
                "glass"
            } else {
                "air"
            };
            BlockStateTable::native().first_state_of(name).unwrap()
        }
        fn biome_name(&self, _: [i32; 3]) -> &'static str {
            ""
        }
    }

    fn models(loader: &str) -> AthenaModels {
        let names = [
            "particle",
            "empty",
            "center",
            "vertical",
            "horizontal",
            "top",
            "bottom",
            "self",
            "1",
            "2",
            "3",
            "4",
        ];
        let textures: HashMap<_, _> = names.map(|name| (name, format!("t:{name}"))).into();
        let entry = serde_json::json!({
            "loader": loader, "textures": textures, "width": 2, "height": 2
        });
        AthenaModels::parse(serde_json::json!({ "glass": entry }).to_string().as_bytes())
    }

    fn quads(loader: &str, glass: &[[i32; 3]], pos: [i32; 3]) -> Vec<BakedQuad> {
        let world = World(glass.to_vec());
        let spot = Spot {
            pos,
            state: world.state(pos),
            block: world.block(pos),
        };
        models(loader).quads(&world, spot).unwrap()
    }

    #[test]
    fn quads_face_outwards() {
        for loader in [
            "athena:ctm",
            "athena:pillar",
            "athena:giant",
            "athena:carpet_ctm",
        ] {
            for quad in quads(loader, &[[0; 3]], [0; 3]) {
                assert_eq!(direction_from_positions(&quad.positions), quad.shade_face);
            }
        }
    }

    #[test]
    fn a_wall_joins_in_quarters() {
        // Two side by side, and one above this one.
        let quads = quads("athena:ctm", &[[0; 3], [1, 0, 0], [0, 1, 0]], [0; 3]);
        // From the south, the other is to the right.
        let south: Vec<_> = quads
            .iter()
            .filter(|quad| quad.shade_face == Some(Direction::South))
            .map(|quad| quad.texture.name())
            .collect();
        assert_eq!(
            south,
            ["t:vertical", "t:center", "t:particle", "t:horizontal"]
        );
        // Nothing between them.
        let faces = |face| quads.iter().any(|quad| quad.shade_face == Some(face));
        assert!(!faces(Direction::East) && !faces(Direction::Up) && faces(Direction::Down));
    }

    #[test]
    fn a_large_pattern_repeats_in_place() {
        let tile = |pos| {
            let quads = quads("athena:giant", &[pos], pos);
            let south = |quad: &&BakedQuad| quad.shade_face == Some(Direction::South);
            quads.iter().find(south).unwrap().texture.name()
        };
        assert_eq!(tile([0, 0, 0]), "t:1");
        assert_eq!(tile([1, 0, 0]), "t:2");
        assert_eq!(tile([4, 1, 0]), "t:3");
        assert_eq!(tile([i32::MIN; 3]), "t:1");
    }

    #[test]
    fn a_lone_pane_is_a_post() {
        // Without the sides of a real pane: a post and its two ends.
        assert_eq!(quads("athena:pane_ctm", &[[0; 3]], [0; 3]).len(), 6);
        assert!(models("athena:unknown").0.is_empty());
    }
}
