//! Modded armour and Curios items as a client export recorded them on a
//! player (`worn.json` of the pack, docs/modded/pack-format.md): quads, each
//! following one limb.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use glam::{Mat4, Vec2, Vec3};

use super::recorded::{Blend, Textures};
use crate::renderer::pipelines::entity_renderer::{ArmorRenderInfo, LEGS_SLOT};
use crate::renderer::trims;

/// The model parts the quads follow, by the number the file has for them.
pub const LIMBS: [&str; 6] = [
    "head",
    "body",
    "right_arm",
    "left_arm",
    "right_leg",
    "left_leg",
];
/// Where each limb turns while the player stands straight, in pixels.
const PIVOTS: [Vec3; 6] = [
    Vec3::ZERO,
    Vec3::ZERO,
    Vec3::new(-5.0, 2.0, 0.0),
    Vec3::new(5.0, 2.0, 0.0),
    Vec3::new(-1.9, 12.0, 0.0),
    Vec3::new(1.9, 12.0, 0.0),
];
/// How much smaller a baby wears things, on its head and elsewhere
/// (`AgeableListModel.renderToBuffer` as `HumanoidModel` sets it up).
const BABY_SCALE: [f32; 2] = [0.75, 0.5];

/// Bytes of a vertex: position, texture coordinates, colour, limb, padding.
const VERTEX_SIZE: usize = 28;
/// The most vertices one item may have; the exporter stays below it.
const MAX_VERTICES: usize = 65_536;

#[derive(Default, serde::Deserialize)]
struct Row {
    #[serde(default)]
    worn: Vec<RowPart>,
    #[serde(default)]
    curio: Vec<RowPart>,
}

#[derive(serde::Deserialize)]
struct RowPart {
    texture: String,
    blend: Blend,
    vertices: usize,
    offset: usize,
    /// The colour undyed leather has here, if dye shows.
    dye: Option<u32>,
}

/// One corner: where it is from its limb's pivot, in blocks with Y down.
type Corner = (Vec3, Vec2, [u8; 4]);

struct Quad {
    limb: usize,
    corners: [Corner; 4],
}

struct Part {
    /// It is an armour layer, which a trim goes over.
    trims: bool,
    texture: u16,
    blend: Blend,
    dye: Option<u32>,
    quads: Vec<Quad>,
}

/// What wearing one item draws.
pub struct Worn(Vec<Part>);

/// A quad placed on its wearer.
pub struct PlacedQuad {
    /// Its place in [`super::recorded::textures`].
    pub texture: u16,
    /// A trim goes over it.
    pub trims: bool,
    pub blend: Blend,
    pub corners: [Corner; 4],
}

impl Worn {
    fn read(rows: Vec<RowPart>, data: &[u8], textures: &mut Textures) -> Option<Self> {
        let total = rows
            .iter()
            .try_fold(0usize, |sum, part| sum.checked_add(part.vertices))?;
        if total == 0 || total > MAX_VERTICES {
            return None;
        }
        let read = |row: RowPart| {
            let end = row.offset.checked_add(row.vertices * VERTEX_SIZE)?;
            let (vertices, _) = data.get(row.offset..end)?.as_chunks::<VERTEX_SIZE>();
            let (quads, _) = vertices.as_chunks::<4>();
            Some(Part {
                trims: is_armor_layer(&row.texture),
                texture: textures.index(&row.texture)?,
                blend: row.blend,
                dye: row.dye,
                quads: quads.iter().map(quad).collect::<Option<_>>()?,
            })
        };
        Some(Self(rows.into_iter().map(read).collect::<Option<_>>()?))
    }

    /// The quads on a wearer whose limbs are at `frames`, in blocks with Y
    /// down.
    pub fn place(
        &self,
        frames: &[Mat4; 6],
        is_baby: bool,
        dyed_color: Option<u32>,
    ) -> Vec<PlacedQuad> {
        let mut placed = Vec::new();
        for part in &self.0 {
            let tint = part.dye.map(|undyed| dyed_color.unwrap_or(undyed));
            placed.extend(part.quads.iter().map(|quad| {
                let scale = if is_baby {
                    BABY_SCALE[usize::from(quad.limb != 0)]
                } else {
                    1.0
                };
                PlacedQuad {
                    texture: part.texture,
                    trims: part.trims,
                    blend: part.blend,
                    corners: quad.corners.map(|(at, uv, color)| {
                        let at = frames[quad.limb].transform_point3(at * scale);
                        (at, uv, tint.map_or(color, |tint| dyed(color, tint)))
                    }),
                }
            }));
        }
        placed
    }
}

/// Whether the mod gives this texture to the game's own armour layer, which
/// draws the trims, going by the names those have: `.../armor/<name>_layer_1`.
fn is_armor_layer(texture: &str) -> bool {
    let stem = texture.strip_suffix(".png").unwrap_or(texture);
    let stem = stem.strip_suffix("_dyed").unwrap_or(stem);
    texture.contains("/armor/") && (stem.ends_with("_1") || stem.ends_with("_2"))
}

fn dyed([r, g, b, a]: [u8; 4], tint: u32) -> [u8; 4] {
    let [_, red, green, blue] = tint.to_be_bytes();
    let mix = |a: u8, b: u8| (u16::from(a) * u16::from(b) / 255) as u8;
    [mix(r, red), mix(g, green), mix(b, blue), a]
}

fn quad(vertices: &[[u8; VERTEX_SIZE]; 4]) -> Option<Quad> {
    let limb = usize::from(vertices[0][24]);
    let pivot = *PIVOTS.get(limb)? / 16.0;
    let corners = vertices.map(|vertex| {
        let float = |i: usize| {
            let at = i * 4;
            f32::from_le_bytes([vertex[at], vertex[at + 1], vertex[at + 2], vertex[at + 3]])
        };
        let at = Vec3::new(float(0), float(1), float(2)) - pivot;
        let color = [vertex[20], vertex[21], vertex[22], vertex[23]];
        (at, Vec2::new(float(3), float(4)), color)
    });
    let finite = corners
        .iter()
        .all(|(at, uv, _)| at.is_finite() && uv.is_finite());
    finite.then_some(Quad { limb, corners })
}

/// Every recorded item by name: in an armour slot, and as a Curios item.
#[derive(Default)]
pub(super) struct AllWorn {
    worn: HashMap<String, Worn>,
    curios: HashMap<String, Worn>,
}

impl AllWorn {
    pub(super) fn load(pack: &Path, textures: &mut Textures) -> Self {
        let path = pack.join("worn.json");
        if !path.exists() {
            return Self::default();
        }
        let read = || -> Result<_, String> {
            let json = std::fs::read(&path).map_err(|e| e.to_string())?;
            let rows = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
            let data = std::fs::read(pack.join("worn.bin")).map_err(|e| e.to_string())?;
            Ok((rows, data))
        };
        match read() {
            Ok((rows, data)) => Self::new(rows, &data, textures),
            Err(error) => {
                tracing::warn!("{}: {error}", path.display());
                Self::default()
            }
        }
    }

    fn new(rows: BTreeMap<String, Row>, data: &[u8], textures: &mut Textures) -> Self {
        let mut all = Self::default();
        for (name, row) in rows {
            for (parts, items) in [(row.worn, &mut all.worn), (row.curio, &mut all.curios)] {
                if parts.is_empty() {
                    continue;
                }
                match Worn::read(parts, data, textures) {
                    Some(worn) => {
                        items.insert(name.clone(), worn);
                    }
                    None => tracing::warn!("Recording of {name} worn: unusable"),
                }
            }
        }
        all
    }
}

/// What the modded item `name`, `mod:item`, looks like in its armour slot.
pub fn armor(name: &str) -> Option<&'static Worn> {
    super::recorded::worn().worn.get(name)
}

/// The name [`armor`] knows a modded item by, if it was recorded.
pub fn asset_of(item: &pomme_item::ItemStack) -> Option<std::sync::Arc<str>> {
    pomme_modpack::active()?;
    let name = crate::player::inventory::item_resource_name(item.kind());
    armor(&name).map(|_| name.into())
}

/// What the Curios item `name` looks like.
pub fn curio(name: &str) -> Option<&'static Worn> {
    let curio = super::recorded::worn().curios.get(name);
    curio.or_else(|| armor(name).filter(|_| super::back_wings::is_armor(name)))
}

/// A recording of something worn.
pub struct Gear {
    pub worn: &'static Worn,
    pub dye: Option<u32>,
    pub trim: Option<Arc<trims::Key>>,
    /// Whether the glint slides over it; not over Curios items, which are left
    /// to their mods.
    pub shines: bool,
}

/// The picture of a worn piece's trim. `armor` is its item.
pub fn trim_of(info: &ArmorRenderInfo, armor: &str, legs: bool) -> Option<Arc<trims::Key>> {
    let trim = info.trim.as_ref()?;
    Some(Arc::new(trims::Key::on_item(trim, armor, legs)))
}

/// The recordings of what is worn.
pub fn recorded_gear(
    armor: &[Option<ArmorRenderInfo>; 4],
    curios: &[ArmorRenderInfo],
) -> Vec<Gear> {
    let armor = armor.iter().enumerate().filter_map(|(slot, info)| {
        let info = info.as_ref()?;
        Some(Gear {
            // The game's own are recorded for mobs that are recordings.
            worn: self::armor(&info.asset_id)
                .filter(|_| !info.asset_id.starts_with("minecraft:"))?,
            dye: info.dyed_color,
            trim: trim_of(info, &info.asset_id, slot == LEGS_SLOT),
            shines: info.foil,
        })
    });
    let curios = curios.iter().filter_map(|info| {
        Some(Gear {
            worn: curio(&info.asset_id)?,
            dye: info.dyed_color,
            trim: None,
            shines: false,
        })
    });
    armor.chain(curios).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(limb: u8, vertices: usize) -> AllWorn {
        let json = format!(
            r#"{{"mod:hat":{{"slot":"head","worn":[{{"texture":"mod:textures/a.png",
            "blend":"cutout","vertices":{vertices},"offset":0,"dye":255}}]}}}}"#
        );
        let mut data = Vec::new();
        for _ in 0..4 {
            for v in [-5.0f32 / 16.0, 1.0, 0.0, 0.5, 0.5] {
                data.extend(v.to_le_bytes());
            }
            data.extend([255, 255, 255, 255, limb, 0, 0, 0]);
        }
        let rows = serde_json::from_str(&json).unwrap();
        AllWorn::new(rows, &data, &mut Textures::default())
    }

    #[test]
    fn a_quad_follows_its_limb_and_takes_dye() {
        let all = load(2, 4);
        let mut frames = [Mat4::IDENTITY; 6];
        frames[2] = Mat4::from_translation(Vec3::X);
        let at = |baby, dye| all.worn["mod:hat"].place(&frames, baby, dye)[0].corners[0];
        assert_eq!(
            at(false, None),
            (
                Vec3::new(1.0, 0.875, 0.0),
                Vec2::splat(0.5),
                [0, 0, 255, 255]
            )
        );
        assert_eq!(at(true, Some(0xFF_00_00)).0.y, 0.4375);
        assert_eq!(at(false, Some(0xFF_00_00)).2, [255, 0, 0, 255]);
    }

    #[test]
    fn trims_go_over_armour_layers() {
        assert!(is_armor_layer("a:textures/models/armor/zanite_layer_2.png"));
        assert!(is_armor_layer("a:textures/armor/arctic_1_dyed.png"));
        assert!(!is_armor_layer(
            "a:textures/models/armor/leather_layer_1_overlay.png"
        ));
        assert!(!is_armor_layer("a:textures/armor/sombrero.png"));
    }

    #[test]
    fn broken_files_are_refused() {
        assert!(load(6, 4).worn.is_empty());
        assert!(load(0, 8).worn.is_empty());
        assert!(load(0, usize::MAX).worn.is_empty());
    }
}
