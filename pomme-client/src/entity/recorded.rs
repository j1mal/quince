//! Modded entities as a client export recorded them: the quads their own
//! renderers drew, standing still and walking (`entities/` of the pack,
//! docs/modded/pack-format.md). Playing them back needs none of the mod's
//! code, whichever animation library it uses.

mod follow;
pub mod painted;
mod places;

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};

use glam::{Mat3, Vec2, Vec3};

use self::follow::Follow;
pub use self::places::Gear;
use super::worn::AllWorn;
use crate::renderer::pipelines::custom_geometry::CustomRender;
use crate::resources::ResourceId;

/// Positions are 16-bit, in this many steps a block.
const STEPS: f32 = 512.0;
/// Bytes of a vertex's texture coordinates and colour, and of one position.
const LOOK_SIZE: usize = 12;
const POSITION_SIZE: usize = 6;
/// The most vertices and frames a recording may have; the exporter stays
/// below both.
const MAX_VERTICES: usize = 65_536;
const MAX_FRAMES: usize = 256;

#[derive(serde::Deserialize)]
struct Row {
    width: f32,
    height: f32,
    eye_height: Option<f32>,
    #[serde(default)]
    living: bool,
    /// The display context of what it holds, if it isn't the one of a hand.
    held_as: Option<String>,
    file: Option<String>,
    #[serde(flatten)]
    motion: Motion,
    #[serde(default)]
    looks: Vec<RowLook>,
    #[serde(default = "pickable")]
    pickable: bool,
    /// Its separate pieces, each with a frame per pitch.
    #[serde(default)]
    body: Vec<Motion>,
    #[serde(default)]
    actions: Vec<RowAction>,
}

/// What it does once, its frames spread over `idle_ticks` with the last at the
/// end.
#[derive(serde::Deserialize)]
struct RowAction {
    kind: String,
    number: u32,
    value: Option<String>,
    #[serde(default, rename = "loop")]
    repeats: bool,
    #[serde(flatten)]
    motion: Motion,
}

impl RowAction {
    fn cue(&self) -> Option<Cue> {
        Some(match self.kind.as_str() {
            "swing" => Cue::Swing,
            "death" => Cue::Death,
            "fly" => Cue::Flying,
            "animation" => Cue::Animation(self.number),
            "event" => Cue::Event(self.number),
            "data" => Cue::Data(
                u8::try_from(self.number).ok()?,
                bytes(self.value.as_ref()?)?,
            ),
            _ => return None,
        })
    }
}

fn pickable() -> bool {
    true
}

/// How the entity looks once its data has certain values.
#[derive(serde::Deserialize)]
struct RowLook {
    /// By entity data index, the values in hexadecimal as a server writes
    /// them.
    when: BTreeMap<u8, Vec<String>>,
    /// It is the one with `when`, having something in its main hand.
    #[serde(default)]
    holds: bool,
    width: f32,
    height: f32,
    #[serde(flatten)]
    motion: Motion,
}

#[derive(Default, serde::Deserialize)]
struct Motion {
    #[serde(default)]
    idle_frames: usize,
    #[serde(default)]
    idle_ticks: f32,
    #[serde(default)]
    walk_frames: usize,
    #[serde(default)]
    walk_length: f32,
    #[serde(default)]
    parts: Vec<RowPart>,
    #[serde(default)]
    marks: places::Marks,
}

#[derive(serde::Deserialize)]
struct RowPart {
    texture: String,
    blend: Blend,
    vertices: usize,
    offset: usize,
    /// Right after the look if missing.
    positions: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    Cutout,
    Translucent,
    /// Drawn at full light.
    Emissive,
    /// Its light is added to what is behind, as vanilla's `RenderType.eyes`:
    /// black shows nothing.
    Additive,
}

impl Blend {
    /// Whether it is at full light.
    pub fn glows(self) -> bool {
        matches!(self, Self::Emissive | Self::Additive)
    }

    /// The render type it is drawn with.
    pub fn render(self) -> CustomRender {
        match self {
            Self::Cutout => CustomRender::CutoutNoCull,
            Self::Translucent | Self::Emissive => CustomRender::Translucent,
            Self::Additive => CustomRender::Eyes,
        }
    }
}

/// One texture's quads, four vertices each.
struct Part {
    /// Its place in [`textures`].
    texture: u16,
    blend: Blend,
    looks: Vec<(Vec2, [u8; 4])>,
    /// The idle frames and then the walking ones, each as long as `looks`.
    positions: Vec<[i16; 3]>,
}

pub struct Recording {
    name: String,
    painted: Vec<painted::Layer>,
    pub living: bool,
    /// It holds things as they lie on the ground, like a fish in its mouth.
    pub holds_as_ground: bool,
    /// In the plain look.
    eye_height: Option<f32>,
    file: Option<String>,
    /// The plain look, then those some entity data gives.
    looks: Vec<Look>,
    /// Whether the entity itself can be aimed at, not only its pieces.
    pub pickable: bool,
    body: Vec<Look>,
    actions: Vec<Action>,
}

/// What a server says for an entity to do something.
#[derive(Clone, Debug, PartialEq)]
pub enum Cue {
    Swing,
    Death,
    /// It flies, which this client finds out by itself.
    Flying,
    /// The place in the entity's list of animations.
    Animation(u32),
    /// An entity event.
    Event(u32),
    /// Entity data at an index, as a server writes it.
    Data(u8, Vec<u8>),
}

struct Action {
    cue: Cue,
    repeats: bool,
    look: Look,
    /// How each of the recording's looks moves in it.
    follows: Vec<OnceLock<Option<Follows>>>,
}

impl Action {
    /// The two frames to show `at` ticks in and how far between them that is;
    /// `None` once it is over.
    fn frames(&self, at: f32) -> Option<(usize, usize, f32)> {
        let motion = &self.look.motion;
        let last = motion.idle_frames.checked_sub(1)?;
        let done = at >= motion.idle_ticks;
        let part = if last == 0 || motion.idle_ticks <= 0.0 {
            0.0
        } else if self.repeats {
            (at / motion.idle_ticks).rem_euclid(1.0)
        } else if done && !matches!(self.cue, Cue::Death | Cue::Data(..)) {
            return None;
        } else {
            (at / motion.idle_ticks).clamp(0.0, 1.0)
        };
        let place = part * last as f32;
        let first = (place as usize).min(last);
        Some((first, (first + 1).min(last), place.fract()))
    }
}

struct Look {
    /// Every one of these entity data values has to be one of its list.
    when: Vec<(u8, Vec<Vec<u8>>)>,
    size: (f32, f32),
    motion: Motion,
    /// Each part's place in [`textures`].
    textures: Vec<u16>,
    /// Read when the first such entity is drawn.
    parts: OnceLock<Vec<Part>>,
    marks: OnceLock<Vec<Option<Part>>>,
    /// The one it has with something in its main hand, if that differs.
    armed: Option<usize>,
    /// It is such a one, which no entity data gives.
    holds: bool,
}

impl Look {
    fn new(
        when: Vec<(u8, Vec<Vec<u8>>)>,
        (width, height): (f32, f32),
        motion: Motion,
        textures: &mut Textures,
    ) -> Option<Self> {
        Some(Self {
            when,
            size: (width.clamp(0.0, 64.0), height.clamp(0.0, 64.0)),
            textures: motion
                .parts
                .iter()
                .map(|part| textures.index(&part.texture))
                .collect::<Option<_>>()?,
            motion,
            parts: OnceLock::new(),
            marks: OnceLock::new(),
            armed: None,
            holds: false,
        })
    }

    /// Where its hands and limbs are, once its parts are read.
    fn marks(&self) -> &[Option<Part>] {
        self.marks.get().map_or(&[], Vec::as_slice)
    }
}

impl std::fmt::Debug for Recording {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Recording({})", self.name)
    }
}

impl PartialEq for Recording {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

/// How a mob is moving, for [`Recording::pose`]; vanilla's
/// `WalkAnimationState`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Walk {
    prev_speed: f32,
    speed: f32,
    position: f32,
}

impl Walk {
    /// `LivingEntity.updateWalkAnimation`, for a tick that moved it `distance`
    /// blocks sideways.
    pub fn tick(&mut self, distance: f32) {
        self.prev_speed = self.speed;
        self.speed += ((distance * 4.0).min(1.0) - self.speed) * 0.4;
        self.position += self.speed;
    }

    /// How far it is lifted by its steps, as some mods bob their mobs.
    pub fn bounce(&self, partial: f32) -> f32 {
        let (position, speed) = self.at(partial);
        ((position * 0.9).sin() * speed * 0.25).abs()
    }

    fn at(&self, partial: f32) -> (f32, f32) {
        let speed = self.prev_speed + (self.speed - self.prev_speed) * partial;
        (
            self.position - self.speed * (1.0 - partial),
            speed.clamp(0.0, 1.0),
        )
    }
}

/// How a look moves in an action.
struct Follows {
    /// Whom each of its quads follows, part by part.
    rows: Vec<Vec<Follow>>,
    /// And each of its marks.
    marks: Vec<Option<Follow>>,
    /// Its size beside the plain look the action was recorded in.
    scale: f32,
}

/// An action being shown.
struct Acting<'a> {
    parts: &'a [Part],
    follows: Option<&'a Follows>,
    at: (usize, usize, f32),
}

impl Acting<'_> {
    fn quad(&self, part: usize, quad: usize) -> [Vec3; 4] {
        let quad = self.parts[part].quad(self.at, quad);
        let scale = self.follows.map_or(1.0, |follows| follows.scale);
        quad.map(|corner| corner * scale)
    }

    /// Where a quad of the look `parts`, standing as in `idle`, is in it;
    /// `None` if it isn't drawn.
    fn follow(
        &self,
        parts: &[Part],
        idle: (usize, usize, f32),
        part: usize,
        quad: usize,
    ) -> Option<[Vec3; 4]> {
        let follow = *self.follows?.rows.get(part)?.get(quad)?;
        self.moved(follow, parts, idle, &parts[part], quad)
    }

    /// Where a quad of `part` is in it, going as `follow` says with the look's
    /// `parts`.
    fn moved(
        &self,
        follow: Follow,
        parts: &[Part],
        idle: (usize, usize, f32),
        part: &Part,
        quad: usize,
    ) -> Option<[Vec3; 4]> {
        let acted = match follow {
            Follow::Hidden => return None,
            Follow::Same(part, quad) => self.quad(part, quad),
            Follow::With((anchor, at), (to, place)) => follow::carried(
                part.quad(idle, quad),
                parts[anchor].quad(idle, at),
                self.quad(to, place),
            )?,
        };
        (!is_hidden(&acted)).then_some(acted)
    }
}

/// A quad to draw, turned but still around the entity's feet.
pub struct PosedQuad {
    pub texture: u16,
    pub blend: Blend,
    pub corners: [(Vec3, Vec2, [u8; 4]); 4],
}

impl Part {
    fn place(&self, frame: usize, vertex: usize) -> Vec3 {
        let [x, y, z] = self.positions[frame * self.looks.len() + vertex];
        Vec3::new(f32::from(x), f32::from(y), f32::from(z))
    }

    /// The corners of a quad between two frames. One that is shrunk to nothing
    /// in either isn't drawn there, so it doesn't move.
    fn quad(&self, (first, second, between): (usize, usize, f32), quad: usize) -> [Vec3; 4] {
        let at = |frame| [0, 1, 2, 3].map(|corner| self.place(frame, quad * 4 + corner));
        blend(at(first), at(second), between)
    }
}

/// How far a look is through its standing and walking.
struct Moment {
    idle: (usize, usize, f32),
    walking: (usize, usize, f32),
    speed: f32,
}

impl Moment {
    fn new(look: &Look, age: f32, walk: &Walk, partial: f32) -> Self {
        let motion = &look.motion;
        let (position, speed) = walk.at(partial);
        let walking = frames(position, motion.walk_length, motion.walk_frames);
        let base = motion.idle_frames.max(1);
        Self {
            idle: frames(age, motion.idle_ticks, motion.idle_frames),
            walking: (base + walking.0, base + walking.1, walking.2),
            speed: if motion.walk_frames == 0 { 0.0 } else { speed },
        }
    }

    /// Where a quad is now: `acted` is where an action has it, if one is going
    /// on, and `None` inside that if it isn't drawn.
    fn quad(
        &self,
        part: &Part,
        quad: usize,
        acted: Option<Option<[Vec3; 4]>>,
    ) -> Option<[Vec3; 4]> {
        let standing = part.quad(self.idle, quad);
        let mut at = standing;
        if self.speed > 0.0 {
            at = blend(at, part.quad(self.walking, quad), self.speed);
        }
        let Some(acted) = acted else {
            return Some(at);
        };
        // What walking adds goes on top of the action.
        let acted = acted?;
        Some(if is_hidden(&at) || is_hidden(&standing) {
            acted
        } else {
            std::array::from_fn(|i| acted[i] + at[i] - standing[i])
        })
    }
}

fn is_hidden(quad: &[Vec3; 4]) -> bool {
    quad.iter().all(|corner| *corner == quad[0])
}

fn blend(from: [Vec3; 4], to: [Vec3; 4], between: f32) -> [Vec3; 4] {
    if is_hidden(&from) || is_hidden(&to) {
        return if between < 0.5 { from } else { to };
    }
    std::array::from_fn(|corner| from[corner].lerp(to[corner], between))
}

/// Two frames and how far between them `at` of `length` is, in a loop of
/// `count`.
fn frames(at: f32, length: f32, count: usize) -> (usize, usize, f32) {
    if count < 2 || length <= 0.0 {
        return (0, 0, 0.0);
    }
    let place = (at / length).rem_euclid(1.0) * count as f32;
    let first = place as usize % count;
    (first, (first + 1) % count, place.fract())
}

impl Recording {
    /// The entity type's, `mod:type`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The width and height the entity has in `look`.
    pub fn size(&self, look: usize) -> (f32, f32) {
        self.looks.get(look).unwrap_or(&self.looks[0]).size
    }

    /// How high its eyes are in `look`, where the light on it is taken.
    pub fn eye_height(&self, look: usize) -> f32 {
        let height = self.size(look).1;
        let plain = self.looks[0].size.1;
        match self.eye_height {
            Some(eyes) if eyes.is_finite() && plain > 0.0 => {
                eyes.clamp(-64.0, 64.0) * height / plain
            }
            _ => height * 0.85,
        }
    }

    /// The look entity data gives, the most particular if several match.
    pub fn look_for(&self, data: &HashMap<u8, Vec<u8>>) -> usize {
        let matches = |look: &Look| {
            look.when
                .iter()
                .all(|(index, values)| data.get(index).is_some_and(|value| values.contains(value)))
        };
        let looks = self.looks.iter().enumerate();
        looks
            .filter(|(_, look)| !look.holds && matches(look))
            .max_by_key(|(index, look)| (look.when.len(), std::cmp::Reverse(*index)))
            .map_or(0, |(index, _)| index)
    }

    /// How many bytes the entity data at `index` takes, `data` beginning with
    /// it, if that is a value a look knows.
    pub fn known_value(&self, index: u8, data: &[u8]) -> Option<usize> {
        self.looks
            .iter()
            .flat_map(|look| &look.when)
            .filter(|(at, _)| *at == index)
            .flat_map(|(_, values)| values)
            .filter(|value| !value.is_empty() && data.starts_with(value))
            .map(Vec::len)
            .max()
    }

    /// Where the entity data at `index` goes in native entity data, if it is
    /// a painted layer's.
    pub fn painted_places(&self, index: u8) -> impl Iterator<Item = u8> + '_ {
        painted::places(&self.painted, index)
    }

    /// Gives a quad of [`Recording::pose`] the colour and pattern its layer
    /// has.
    pub fn paint(&self, quad: &mut PosedQuad, paint: &painted::Paint) {
        paint.apply(&self.painted, quad);
    }

    /// The action `cue` starts.
    pub fn action(&self, cue: &Cue) -> Option<usize> {
        self.actions.iter().position(|action| action.cue == *cue)
    }

    /// Whether an action may take the place of the one going on for some
    /// ticks: nothing does of a death, and a swing of nothing but a swing.
    pub fn may_follow(&self, now: Option<(usize, f32)>, next: Option<usize>) -> bool {
        let now = now.and_then(|(now, at)| {
            let now = self.actions.get(now)?;
            now.frames(at).map(|_| &now.cue)
        });
        match (now, next.and_then(|next| self.actions.get(next))) {
            (Some(Cue::Death), _) => false,
            (Some(now), Some(next)) if next.cue == Cue::Swing => *now == Cue::Swing,
            _ => true,
        }
    }

    pub fn is_dying(&self, action: Option<(usize, f32)>) -> bool {
        let action = action.and_then(|(action, _)| self.actions.get(action));
        action.is_some_and(|action| action.cue == Cue::Death)
    }

    /// The quads of the entity `age` ticks old, facing `y_rot`, some ticks
    /// into an action if it is doing one.
    pub fn pose(
        &self,
        look: usize,
        age: f32,
        walk: &Walk,
        partial: f32,
        y_rot: f32,
        action: Option<(usize, f32)>,
    ) -> Vec<PosedQuad> {
        let index = if look < self.looks.len() { look } else { 0 };
        self.pose_look(
            &self.looks[index],
            age,
            walk,
            partial,
            y_rot,
            self.acting(index, action),
        )
    }

    /// An action as the look `index` shows it.
    fn acting(&self, index: usize, action: Option<(usize, f32)>) -> Option<Acting<'_>> {
        let look = &self.looks[index];
        action.and_then(|(action, at)| {
            let action = self.actions.get(action)?;
            let at = action.frames(at)?;
            let acting = self.parts(&action.look);
            let follows = action.follows.get(index)?.get_or_init(|| {
                let frames = look.motion.idle_frames.max(1);
                let (parts, plain) = (self.parts(look), self.parts(&self.looks[0]));
                let rows = follow::follow(parts, plain, acting, frames)?;
                Some(Follows {
                    marks: places::follow(look, parts, &rows),
                    scale: follow::scale(parts, acting, &rows),
                    rows,
                })
            });
            Some(Acting {
                parts: acting,
                follows: follows.as_ref(),
                at,
            })
        })
    }

    /// The quads of its `index`th piece, around that piece's feet.
    pub fn pose_piece(&self, index: usize, y_rot: f32, x_rot: f32) -> Vec<PosedQuad> {
        self.body.get(index).map_or_else(Vec::new, |piece| {
            let pitch = x_rot.clamp(-90.0, 90.0) + 90.0;
            self.pose_look(piece, pitch, &Walk::default(), 0.0, y_rot, None)
        })
    }

    fn pose_look(
        &self,
        look: &Look,
        age: f32,
        walk: &Walk,
        partial: f32,
        y_rot: f32,
        action: Option<Acting<'_>>,
    ) -> Vec<PosedQuad> {
        let turn = Mat3::from_rotation_y(-y_rot.to_radians());
        let moment = Moment::new(look, age, walk, partial);
        let parts = self.parts(look);
        // One with too little in common with the look shows as it was recorded.
        let alone = action.as_ref().filter(|action| action.follows.is_none());
        let shown = alone.map_or(parts, |action| action.parts);
        let mut quads = Vec::new();
        for (index, part) in shown.iter().enumerate() {
            for quad in 0..part.looks.len() / 4 {
                let at = if let Some(action) = alone {
                    action.quad(index, quad)
                } else {
                    let acted = action
                        .as_ref()
                        .map(|action| action.follow(parts, moment.idle, index, quad));
                    let Some(at) = moment.quad(part, quad, acted) else {
                        continue;
                    };
                    at
                };
                if is_hidden(&at) {
                    continue;
                }
                quads.push(PosedQuad {
                    texture: part.texture,
                    blend: part.blend,
                    corners: std::array::from_fn(|corner| {
                        let (uv, color) = part.looks[quad * 4 + corner];
                        (turn * (at[corner] / STEPS), uv, color)
                    }),
                });
            }
        }
        quads
    }

    fn parts<'a>(&self, look: &'a Look) -> &'a [Part] {
        look.parts.get_or_init(|| {
            let (Some(root), Some(file)) = (root(), &self.file) else {
                return Vec::new();
            };
            let parts = std::fs::File::open(root.join(file))
                .and_then(|file| Ok((file.metadata()?.len(), file)))
                .map_err(|error| error.to_string())
                .and_then(|(size, mut file)| {
                    let mut read = |at: usize, length: usize| {
                        let end = at.checked_add(length)?;
                        if end as u64 > size {
                            return None;
                        }
                        let mut data = vec![0; length];
                        file.seek(SeekFrom::Start(at as u64)).ok()?;
                        file.read_exact(&mut data).ok()?;
                        Some(data)
                    };
                    let motion = &look.motion;
                    let frames = motion.idle_frames.max(1).saturating_add(motion.walk_frames);
                    let parts = look.read_parts(&mut read);
                    let _ = look
                        .marks
                        .set(places::read(&motion.marks, frames, &mut read));
                    parts.ok_or_else(|| "cut short".to_owned())
                });
            parts.unwrap_or_else(|error| {
                tracing::warn!("Recording of {}: {error}", self.name);
                Vec::new()
            })
        })
    }
}

impl Look {
    /// Reads the parts with `data`, which gives so many bytes from a place in
    /// the file.
    fn read_parts(
        &self,
        data: &mut dyn FnMut(usize, usize) -> Option<Vec<u8>>,
    ) -> Option<Vec<Part>> {
        let motion = &self.motion;
        let frames = motion.idle_frames.max(1).checked_add(motion.walk_frames)?;
        if frames > MAX_FRAMES {
            return None;
        }
        let read = |(part, texture): (&RowPart, &u16)| {
            if part.vertices > MAX_VERTICES || part.vertices % 4 != 0 {
                return None;
            }
            let looks_end = part.offset.checked_add(part.vertices * LOOK_SIZE)?;
            let looks = data(part.offset, part.vertices * LOOK_SIZE)?;
            let at = part.positions.unwrap_or(looks_end);
            let positions = data(at, part.vertices * frames * POSITION_SIZE)?;
            let float = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            let short = |b: &[u8]| i16::from_le_bytes([b[0], b[1]]);
            Some(Part {
                texture: *texture,
                blend: part.blend,
                looks: looks
                    .as_chunks::<LOOK_SIZE>()
                    .0
                    .iter()
                    .map(|v| {
                        let uv = Vec2::new(float(&v[0..4]), float(&v[4..8]));
                        (uv, [v[8], v[9], v[10], v[11]])
                    })
                    .collect(),
                positions: positions
                    .as_chunks::<POSITION_SIZE>()
                    .0
                    .iter()
                    .map(|p| [short(&p[0..2]), short(&p[2..4]), short(&p[4..6])])
                    .collect(),
            })
        };
        motion.parts.iter().zip(&self.textures).map(read).collect()
    }
}

/// The images recordings draw, each once.
#[derive(Default)]
pub(super) struct Textures {
    ids: Vec<ResourceId>,
    known: HashMap<String, u16>,
}

impl Textures {
    pub(super) fn index(&mut self, name: &str) -> Option<u16> {
        if let Some(index) = self.known.get(name) {
            return Some(*index);
        }
        let (namespace, path) = name.split_once(':')?;
        let id = ResourceId::from_parts(namespace, path).ok()?;
        let index = u16::try_from(self.ids.len()).ok()?;
        self.ids.push(id);
        self.known.insert(name.to_owned(), index);
        Some(index)
    }
}

#[derive(Default)]
struct Recordings {
    types: HashMap<String, Recording>,
    textures: Textures,
    worn: AllWorn,
}

/// Bytes written in hexadecimal.
pub fn bytes(hex: &str) -> Option<Vec<u8>> {
    let digits = hex.as_bytes().as_chunks::<2>();
    if !digits.1.is_empty() {
        return None;
    }
    let byte = |pair: &[u8; 2]| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
    digits.0.iter().map(byte).collect()
}

fn root() -> Option<PathBuf> {
    Some(pomme_modpack::active()?.root().join("entities"))
}

impl Recordings {
    fn load(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        let rows = std::fs::read(path)
            .map_err(|error| error.to_string())
            .and_then(|json| serde_json::from_slice(&json).map_err(|error| error.to_string()));
        match rows {
            Ok(rows) => Self::new(rows),
            Err(error) => {
                tracing::warn!("{}: {error}", path.display());
                Self::default()
            }
        }
    }

    fn new(rows: BTreeMap<String, Row>) -> Self {
        let mut all = Self::default();
        for (name, row) in rows {
            let size = (row.width, row.height);
            let Some(plain) = Look::new(Vec::new(), size, row.motion, &mut all.textures) else {
                tracing::warn!("Recording of {name}: unusable texture name");
                continue;
            };
            let mut looks = vec![plain];
            looks.extend(row.looks.into_iter().filter_map(|look| {
                let values = |values: Vec<String>| {
                    let values = values.iter().map(|hex| bytes(hex));
                    values.collect::<Option<Vec<_>>>()
                };
                let when = look.when.into_iter();
                let when = when
                    .map(|(index, list)| Some((index, values(list)?)))
                    .collect::<Option<Vec<_>>>()?;
                let size = (look.width, look.height);
                let mut read = Look::new(when, size, look.motion, &mut all.textures)?;
                read.holds = look.holds;
                Some(read)
            }));
            for armed in 0..looks.len() {
                let twin = |bare: &Look| !bare.holds && bare.when == looks[armed].when;
                if looks[armed].holds
                    && let Some(bare) = looks.iter().position(twin)
                {
                    looks[bare].armed = Some(armed);
                }
            }
            let body = row
                .body
                .into_iter()
                .map_while(|piece| Look::new(Vec::new(), (0.0, 0.0), piece, &mut all.textures));
            let body: Vec<_> = body.collect();
            let count = looks.len();
            let actions = row.actions.into_iter().filter_map(|action| {
                Some(Action {
                    follows: (0..count).map(|_| OnceLock::new()).collect(),
                    cue: action.cue()?,
                    repeats: action.repeats,
                    look: Look::new(Vec::new(), (0.0, 0.0), action.motion, &mut all.textures)?,
                })
            });
            let actions: Vec<_> = actions.collect();
            all.types.insert(
                name.clone(),
                Recording {
                    painted: painted::layers(&name, &mut all.textures),
                    name,
                    living: row.living,
                    holds_as_ground: row.held_as.as_deref() == Some("ground"),
                    eye_height: row.eye_height,
                    file: row.file,
                    looks,
                    // For any other it only means it was hidden or asleep.
                    pickable: row.pickable || body.is_empty(),
                    body,
                    actions,
                },
            );
        }
        all
    }
}

fn recordings() -> &'static Recordings {
    static ALL: LazyLock<Recordings> = LazyLock::new(|| {
        let Some(pack) = pomme_modpack::active() else {
            return Recordings::default();
        };
        let mut all = Recordings::load(&pack.root().join("entities").join("entities.json"));
        all.worn = AllWorn::load(pack.root(), &mut all.textures);
        for runes in crate::app::phases::mod_blocks::RUNES {
            all.textures.index(runes);
        }
        for texture in crate::app::phases::mod_blocks::figure_textures()
            .chain(crate::app::phases::tool_grid::textures())
        {
            all.textures.index(&texture);
        }
        for texture in super::tether::textures() {
            all.textures.index(texture);
        }
        all
    });
    &ALL
}

pub(super) fn worn() -> &'static AllWorn {
    &recordings().worn
}

/// The recording of the entity type `name`, `mod:type`.
pub fn of_type(name: &str) -> Option<&'static Recording> {
    recordings().types.get(name)
}

/// The place of `name` in [`textures`].
pub fn texture_index(name: &str) -> Option<u16> {
    recordings().textures.known.get(name).copied()
}

/// Every texture the recordings use, by the index their quads give.
pub fn textures() -> &'static [ResourceId] {
    &recordings().textures.ids
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// One quad with two idle frames, a block apart, and one walking frame;
    /// and a look with the walking frame alone while entry 16 is true.
    pub(crate) fn recording(cut: usize) -> Option<Recording> {
        let row: Row = serde_json::from_str(
            r#"{"width":1,"height":2,"living":true,"file":"a.bin","idle_frames":2,"idle_ticks":20,
            "walk_frames":1,"walk_length":9,"parts":[{"texture":"mod:textures/a.png",
            "blend":"cutout","vertices":4,"offset":0}],"looks":[{"when":{"16":["01"]},"width":0.5,
            "height":1,"idle_frames":1,"parts":[{"texture":"mod:textures/a.png","blend":"cutout",
            "vertices":4,"offset":0,"positions":96}]}],"actions":[{"kind":"death","number":0,
            "idle_frames":2,"idle_ticks":20,"parts":[{"texture":"mod:textures/a.png",
            "blend":"cutout","vertices":4,"offset":0,"positions":72}]},{"kind":"swing","number":0,
            "idle_frames":2,"idle_ticks":6,"parts":[]},{"kind":"data","number":16,"value":"05",
            "idle_frames":2,"idle_ticks":6,"loop":true,"parts":[]},{"kind":"new","number":0}]}"#,
        )
        .unwrap();
        let mut all = Recordings::new([("mod:a".to_owned(), row)].into());
        let mut data = vec![0u8; 4 * LOOK_SIZE];
        for frame in [0i16, 512, 1024] {
            for corner in 0..4 {
                data.extend([frame, corner, 0].iter().flat_map(|v| v.to_le_bytes()));
            }
        }
        data.truncate(data.len() - cut);
        assert_eq!(all.textures.ids.len(), 1);
        let recording = all.types.remove("mod:a")?;
        let actions = recording.actions.iter().map(|action| &action.look);
        for look in recording.looks.iter().chain(actions) {
            let mut read = |at: usize, length: usize| Some(data.get(at..at + length)?.to_vec());
            look.parts.set(look.read_parts(&mut read)?).ok()?;
        }
        Some(recording)
    }

    #[test]
    fn frames_blend_and_loop() {
        let recording = recording(0).unwrap();
        let x = |look, age, walk: &Walk| {
            recording.pose(look, age, walk, 1.0, 0.0, None)[0].corners[0]
                .0
                .x
        };
        assert_eq!(x(0, 0.0, &Walk::default()), 0.0);
        assert_eq!(x(0, 5.0, &Walk::default()), 0.5);
        assert_eq!(x(0, 10.0, &Walk::default()), 1.0);
        let running = Walk {
            prev_speed: 1.0,
            speed: 1.0,
            position: 3.0,
        };
        assert_eq!(x(0, 0.0, &running), 2.0);
        assert_eq!(x(1, 0.0, &Walk::default()), 2.0);
        assert_eq!(frames(-5.0, 20.0, 4), (3, 0, 0.0));
        assert_eq!(frames(5.0, 0.0, 4), (0, 0, 0.0));
    }

    #[test]
    fn entity_data_picks_the_look() {
        let recording = recording(0).unwrap();
        let look = |value: &[u8]| recording.look_for(&[(16, value.to_vec())].into());
        assert_eq!((look(&[1]), look(&[0])), (1, 0));
        assert_eq!(recording.look_for(&HashMap::new()), 0);
        assert_eq!(
            (recording.size(1), recording.size(9)),
            ((0.5, 1.0), (1.0, 2.0))
        );
        assert_eq!(recording.known_value(16, &[1, 7]), Some(1));
        assert_eq!(recording.known_value(17, &[1, 7]), None);
        assert_eq!(
            (bytes("0aff"), bytes("0"), bytes("zz")),
            (Some(vec![10, 255]), None, None)
        );
    }

    #[test]
    fn an_action_takes_the_place_of_standing() {
        let recording = recording(0).unwrap();
        let [death, swing, data] = [Cue::Death, Cue::Swing, Cue::Data(16, vec![5])]
            .map(|cue| recording.action(&cue).unwrap());
        assert_eq!(recording.action(&Cue::Event(4)), None);
        let x = |at| {
            let action = Some((death, at));
            recording.pose(0, 0.0, &Walk::default(), 1.0, 0.0, action)[0].corners[0]
                .0
                .x
        };
        // From the second idle frame to the walking one, where it stays.
        assert_eq!((x(0.0), x(10.0), x(99.0)), (1.0, 1.5, 2.0));
        let at = |action: usize, at| recording.actions[action].frames(at);
        assert_eq!(at(swing, 3.0), Some((0, 1, 0.5)));
        assert_eq!(at(swing, 6.0), None);
        assert_eq!(at(data, 9.0), Some((0, 1, 0.5)));

        assert!(!recording.may_follow(Some((death, 50.0)), None));
        assert!(!recording.may_follow(Some((data, 50.0)), Some(swing)));
        assert!(recording.may_follow(Some((swing, 3.0)), Some(data)));
        assert!(recording.may_follow(Some((data, 3.0)), None));
        assert!(recording.is_dying(Some((death, 3.0))) && !recording.is_dying(Some((data, 3.0))));
    }

    #[test]
    fn a_file_cut_short_is_refused() {
        assert!(recording(1).is_none());
    }
}
