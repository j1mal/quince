//! Modded entities as a client export recorded them: the quads their own
//! renderers drew, standing still and walking (`entities/` of the pack,
//! docs/modded/pack-format.md). Playing them back needs none of the mod's
//! code, whichever animation library it uses.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, OnceLock};

use glam::{Mat3, Vec2, Vec3};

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
    pub width: f32,
    pub height: f32,
    pub living: bool,
    row: Row,
    /// Read when the first such entity is drawn.
    parts: OnceLock<Vec<Part>>,
    first_texture: usize,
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
    /// The quads of the entity `age` ticks old, facing `y_rot`.
    pub fn pose(&self, age: f32, walk: &Walk, partial: f32, y_rot: f32) -> Vec<PosedQuad> {
        let turn = Mat3::from_rotation_y(-y_rot.to_radians());
        let idle = frames(age, self.row.idle_ticks, self.row.idle_frames);
        let (position, speed) = walk.at(partial);
        let walking = frames(position, self.row.walk_length, self.row.walk_frames);
        let blend_walk = if self.row.walk_frames == 0 {
            0.0
        } else {
            speed
        };
        let mut quads = Vec::new();
        for part in self.parts() {
            let count = part.looks.len();
            let sample = |(first, second, between): (usize, usize, f32), vertex: usize| {
                let at = |frame: usize| {
                    let [x, y, z] = part.positions[frame * count + vertex];
                    Vec3::new(f32::from(x), f32::from(y), f32::from(z))
                };
                at(first).lerp(at(second), between)
            };
            let walk_base = self.row.idle_frames.max(1);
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

    fn parts(&self) -> &[Part] {
        self.parts.get_or_init(|| {
            let (Some(root), Some(file)) = (root(), &self.row.file) else {
                return Vec::new();
            };
            let parts = std::fs::read(root.join(file))
                .map_err(|error| error.to_string())
                .and_then(|data| self.read_parts(&data).ok_or_else(|| "cut short".to_owned()));
            parts.unwrap_or_else(|error| {
                tracing::warn!("Recording of {}: {error}", self.name);
                Vec::new()
            })
        })
    }

    fn read_parts(&self, data: &[u8]) -> Option<Vec<Part>> {
        let frames = self.row.idle_frames.max(1) + self.row.walk_frames;
        if frames > MAX_FRAMES {
            return None;
        }
        let read = |(index, part): (usize, &RowPart)| {
            if part.vertices > MAX_VERTICES || part.vertices % 4 != 0 {
                return None;
            }
            let looks_end = part.offset.checked_add(part.vertices * LOOK_SIZE)?;
            let looks = data.get(part.offset..looks_end)?;
            let positions =
                data.get(looks_end..looks_end + part.vertices * frames * POSITION_SIZE)?;
            let float = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            let short = |b: &[u8]| i16::from_le_bytes([b[0], b[1]]);
            Some(Part {
                texture: u16::try_from(self.first_texture + index).ok()?,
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
        self.row.parts.iter().enumerate().map(read).collect()
    }
}

#[derive(Default)]
struct Recordings {
    types: HashMap<String, Recording>,
    textures: Vec<ResourceId>,
}

fn root() -> Option<PathBuf> {
    Some(pomme_modpack::active()?.root().join("entities"))
}

impl Recordings {
    fn new(rows: std::collections::BTreeMap<String, Row>) -> Self {
        let mut all = Self::default();
        for (name, row) in rows {
            let first_texture = all.textures.len();
            let textures: Option<Vec<ResourceId>> = row
                .parts
                .iter()
                .map(|part| {
                    let (namespace, path) = part.texture.split_once(':')?;
                    ResourceId::from_parts(namespace, path).ok()
                })
                .collect();
            let Some(textures) = textures else {
                tracing::warn!("Recording of {name}: unusable texture name");
                continue;
            };
            all.textures.extend(textures);
            all.types.insert(
                name.clone(),
                Recording {
                    name,
                    width: row.width.clamp(0.0, 64.0),
                    height: row.height.clamp(0.0, 64.0),
                    living: row.living,
                    row,
                    parts: OnceLock::new(),
                    first_texture,
                },
            );
        }
        all
    }
}

fn recordings() -> &'static Recordings {
    static ALL: LazyLock<Recordings> = LazyLock::new(|| {
        let Some(path) = root().map(|root| root.join("entities.json")) else {
            return Recordings::default();
        };
        if !path.exists() {
            return Recordings::default();
        }
        let rows = std::fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|json| serde_json::from_slice(&json).map_err(|error| error.to_string()));
        match rows {
            Ok(rows) => Recordings::new(rows),
            Err(error) => {
                tracing::warn!("{}: {error}", path.display());
                Recordings::default()
            }
        }
    });
    &ALL
}

/// The recording of the entity type `name`, `mod:type`.
pub fn of_type(name: &str) -> Option<&'static Recording> {
    recordings().types.get(name)
}

/// Every texture the recordings use, by the index their quads give.
pub fn textures() -> &'static [ResourceId] {
    &recordings().textures
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One quad with two idle frames, a block apart, and one walking frame.
    fn recording(cut: usize) -> Option<Vec<Part>> {
        let row: Row = serde_json::from_str(
            r#"{"width":1,"height":2,"living":true,"file":"a.bin","idle_frames":2,"idle_ticks":20,
            "walk_frames":1,"walk_length":9,"parts":[{"texture":"mod:textures/a.png",
            "blend":"cutout","vertices":4,"offset":0}]}"#,
        )
        .unwrap();
        let all = Recordings::new([("mod:a".to_owned(), row)].into());
        let mut data = vec![0u8; 4 * LOOK_SIZE];
        for frame in [0i16, 512, 1024] {
            for _ in 0..4 {
                data.extend([frame, 0, 0].iter().flat_map(|v| v.to_le_bytes()));
            }
        }
        data.truncate(data.len() - cut);
        let recording = &all.types["mod:a"];
        let parts = recording.read_parts(&data)?;
        recording.parts.set(parts).ok()?;
        let x = |age, walk: &Walk| recording.pose(age, walk, 1.0, 0.0)[0].corners[0].0.x;
        assert_eq!(x(0.0, &Walk::default()), 0.0);
        assert_eq!(x(5.0, &Walk::default()), 0.5);
        assert_eq!(x(10.0, &Walk::default()), 1.0);
        let running = Walk {
            prev_speed: 1.0,
            speed: 1.0,
            position: 3.0,
        };
        assert_eq!(x(0.0, &running), 2.0);
        recording.read_parts(&data)
    }

    #[test]
    fn frames_blend_and_loop() {
        assert!(recording(0).is_some());
        assert_eq!(frames(-5.0, 20.0, 4), (3, 0, 0.0));
        assert_eq!(frames(5.0, 0.0, 4), (0, 0, 0.0));
    }

    #[test]
    fn a_file_cut_short_is_refused() {
        assert!(recording(1).is_none());
    }
}
