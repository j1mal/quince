//! Modded entities as a client export recorded them: the quads their own
//! renderers drew, standing still and walking (`entities/` of the pack,
//! docs/modded/pack-format.md). Playing them back needs none of the mod's
//! code, whichever animation library it uses.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};

use glam::{Mat3, Vec2, Vec3};

use super::worn::AllWorn;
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
    #[serde(default)]
    living: bool,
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
    pub living: bool,
    file: Option<String>,
    /// The plain look, then those some entity data gives.
    looks: Vec<Look>,
    /// Whether the entity itself can be aimed at, not only its pieces.
    pub pickable: bool,
    body: Vec<Look>,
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
        })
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

    fn at(&self, partial: f32) -> (f32, f32) {
        let speed = self.prev_speed + (self.speed - self.prev_speed) * partial;
        (
            self.position - self.speed * (1.0 - partial),
            speed.clamp(0.0, 1.0),
        )
    }
}

/// A quad to draw, turned but still around the entity's feet.
pub struct PosedQuad {
    pub texture: u16,
    pub blend: Blend,
    pub corners: [(Vec3, Vec2, [u8; 4]); 4],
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
    /// The width and height the entity has in `look`.
    pub fn size(&self, look: usize) -> (f32, f32) {
        self.looks.get(look).unwrap_or(&self.looks[0]).size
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
            .filter(|(_, look)| matches(look))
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

    /// The quads of the entity `age` ticks old, facing `y_rot`.
    pub fn pose(
        &self,
        look: usize,
        age: f32,
        walk: &Walk,
        partial: f32,
        y_rot: f32,
    ) -> Vec<PosedQuad> {
        let look = self.looks.get(look).unwrap_or(&self.looks[0]);
        self.pose_look(look, age, walk, partial, y_rot)
    }

    /// The quads of its `index`th piece, around that piece's feet.
    pub fn pose_piece(&self, index: usize, y_rot: f32, x_rot: f32) -> Vec<PosedQuad> {
        self.body.get(index).map_or_else(Vec::new, |piece| {
            let pitch = x_rot.clamp(-90.0, 90.0) + 90.0;
            self.pose_look(piece, pitch, &Walk::default(), 0.0, y_rot)
        })
    }

    fn pose_look(
        &self,
        look: &Look,
        age: f32,
        walk: &Walk,
        partial: f32,
        y_rot: f32,
    ) -> Vec<PosedQuad> {
        let motion = &look.motion;
        let turn = Mat3::from_rotation_y(-y_rot.to_radians());
        let idle = frames(age, motion.idle_ticks, motion.idle_frames);
        let (position, speed) = walk.at(partial);
        let walking = frames(position, motion.walk_length, motion.walk_frames);
        let blend_walk = if motion.walk_frames == 0 { 0.0 } else { speed };
        let mut quads = Vec::new();
        for part in self.parts(look) {
            let count = part.looks.len();
            let sample = |(first, second, between): (usize, usize, f32), vertex: usize| {
                let at = |frame: usize| {
                    let [x, y, z] = part.positions[frame * count + vertex];
                    Vec3::new(f32::from(x), f32::from(y), f32::from(z))
                };
                at(first).lerp(at(second), between)
            };
            let walk_base = motion.idle_frames.max(1);
            for quad in 0..count / 4 {
                let corners = [0, 1, 2, 3].map(|corner| {
                    let vertex = quad * 4 + corner;
                    let mut at = sample(idle, vertex);
                    if blend_walk > 0.0 {
                        let (first, second, between) = walking;
                        let walked =
                            sample((walk_base + first, walk_base + second, between), vertex);
                        at = at.lerp(walked, blend_walk);
                    }
                    let (uv, color) = part.looks[vertex];
                    (turn * (at / STEPS), uv, color)
                });
                quads.push(PosedQuad {
                    texture: part.texture,
                    blend: part.blend,
                    corners,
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
            let parts = std::fs::read(root.join(file))
                .map_err(|error| error.to_string())
                .and_then(|data| look.read_parts(&data).ok_or_else(|| "cut short".to_owned()));
            parts.unwrap_or_else(|error| {
                tracing::warn!("Recording of {}: {error}", self.name);
                Vec::new()
            })
        })
    }
}

impl Look {
    fn read_parts(&self, data: &[u8]) -> Option<Vec<Part>> {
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
            let looks = data.get(part.offset..looks_end)?;
            let at = part.positions.unwrap_or(looks_end);
            let positions =
                data.get(at..at.checked_add(part.vertices * frames * POSITION_SIZE)?)?;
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
fn bytes(hex: &str) -> Option<Vec<u8>> {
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
                Look::new(when, size, look.motion, &mut all.textures)
            }));
            let body = row
                .body
                .into_iter()
                .map_while(|piece| Look::new(Vec::new(), (0.0, 0.0), piece, &mut all.textures));
            let body: Vec<_> = body.collect();
            all.types.insert(
                name.clone(),
                Recording {
                    name,
                    living: row.living,
                    file: row.file,
                    looks,
                    // For any other it only means it was hidden or asleep.
                    pickable: row.pickable || body.is_empty(),
                    body,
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

/// Every texture the recordings use, by the index their quads give.
pub fn textures() -> &'static [ResourceId] {
    &recordings().textures.ids
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One quad with two idle frames, a block apart, and one walking frame;
    /// and a look with the walking frame alone while entry 16 is true.
    fn recording(cut: usize) -> Option<Recording> {
        let row: Row = serde_json::from_str(
            r#"{"width":1,"height":2,"living":true,"file":"a.bin","idle_frames":2,"idle_ticks":20,
            "walk_frames":1,"walk_length":9,"parts":[{"texture":"mod:textures/a.png",
            "blend":"cutout","vertices":4,"offset":0}],"looks":[{"when":{"16":["01"]},"width":0.5,
            "height":1,"idle_frames":1,"parts":[{"texture":"mod:textures/a.png","blend":"cutout",
            "vertices":4,"offset":0,"positions":96}]}]}"#,
        )
        .unwrap();
        let mut all = Recordings::new([("mod:a".to_owned(), row)].into());
        let mut data = vec![0u8; 4 * LOOK_SIZE];
        for frame in [0i16, 512, 1024] {
            for _ in 0..4 {
                data.extend([frame, 0, 0].iter().flat_map(|v| v.to_le_bytes()));
            }
        }
        data.truncate(data.len() - cut);
        assert_eq!(all.textures.ids.len(), 1);
        let recording = all.types.remove("mod:a")?;
        for look in &recording.looks {
            look.parts.set(look.read_parts(&data)?).ok()?;
        }
        Some(recording)
    }

    #[test]
    fn frames_blend_and_loop() {
        let recording = recording(0).unwrap();
        let x =
            |look, age, walk: &Walk| recording.pose(look, age, walk, 1.0, 0.0)[0].corners[0].0.x;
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
    fn a_file_cut_short_is_refused() {
        assert!(recording(1).is_none());
    }
}
