//! Flags waving in the wind (`FlagBlockTileRenderer`): Supplementaries'. The
//! block's model is the pole alone. `flags` in `modded/compat/<mod>.json` says
//! which blocks they are and where their patterns' textures lie.

use std::f32::consts::TAU;
use std::sync::LazyLock;

use glam::{Mat4, Vec3, vec3};
use serde::Deserialize;
use simdnbt::owned::NbtCompound;

use super::bell::Face;
use super::block::banner_items;
use super::block_entity::DYE_COLOR_NAMES;
use super::shown_items::y_rot;
use crate::position::BlockPos;

/// `FlagBlockTileRenderer.getViewDistance`.
pub const VIEW_DISTANCE: f64 = 128.0;
/// The cloth's size, in texels.
const LENGTH: usize = 24;
const HEIGHT: f32 = 16.0;
/// The size of a pattern's texture.
const TEXTURE: [f32; 2] = [32.0, 16.0];
/// The cloth's thickness, in blocks.
const THICK: f32 = 1.0 / 16.0;
// The mod's default settings: ticks for one wave, texels between two of them,
// and how many degrees a texel turns at the pole and more with each one.
const PERIOD: i64 = 100;
const WAVELENGTH: f32 = 4.0;
const AMPLITUDE: f32 = 1.0;
const INCREMENT: f32 = 0.3;

#[derive(Deserialize)]
struct Flags {
    /// What their names start with, before the dye's.
    blocks: String,
    /// The folder of the patterns' textures.
    textures: String,
}

static FLAGS: LazyLock<Vec<Flags>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        flags: Option<Flags>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return Vec::new();
    }
    crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok()?.flags)
        .collect()
});

/// Every texture a flag may show, for them to load.
pub fn textures() -> Vec<String> {
    let patterns = || banner_items::patterns().map(|pattern| pattern.to_string());
    FLAGS
        .iter()
        .flat_map(|flags| {
            let base = "minecraft:base".to_owned();
            patterns()
                .chain([base])
                .map(|pattern| texture(flags, &pattern))
        })
        .collect()
}

/// `ModTextures.FLAG_TEXTURES`: other mods' patterns have a folder each.
fn texture(flags: &Flags, pattern: &str) -> String {
    let (namespace, path) = pattern.split_once(':').unwrap_or(("minecraft", pattern));
    match namespace {
        "minecraft" => format!("{}{path}.png", flags.textures),
        _ => format!("{}{namespace}/{path}.png", flags.textures),
    }
}

/// What `block` with the data `nbt` shows, if it is a flag: each layer's
/// texture and dye, the cloth's own first.
pub fn layers(block: &str, nbt: &NbtCompound) -> Option<Vec<(String, u8)>> {
    let (flags, dye) = FLAGS
        .iter()
        .find_map(|flags| Some((flags, block.strip_prefix(&flags.blocks)?)))?;
    let dye = DYE_COLOR_NAMES.iter().position(|name| *name == dye)? as u8;
    let base = (texture(flags, "minecraft:base"), dye);
    let patterns = banner_items::layers(nbt).into_iter();
    let patterns = patterns.map(|layer| (texture(flags, &layer.asset_id), layer.color));
    Some(std::iter::once(base).chain(patterns).collect())
}

/// How far each texel of the cloth is turned, in radians, `partial` ticks
/// after `time`.
fn angles(pos: BlockPos, time: i64, partial: f32) -> [f32; LENGTH] {
    let offset = i64::from(pos.x) * 7 + i64::from(pos.z) * 13;
    let phase = (offset.wrapping_add(time).rem_euclid(PERIOD) as f32 + partial) / PERIOD as f32;
    std::array::from_fn(|at| {
        let at = at as f32;
        let wave = (at / WAVELENGTH - phase * TAU).sin();
        ((AMPLITUDE + INCREMENT * at) * wave).to_radians()
    })
}

/// The cloth's faces, from the corner of the block at `pos`.
pub fn cloth(facing: Option<&str>, pos: BlockPos, time: i64, partial: f32) -> Vec<Face> {
    let turn = Mat4::from_rotation_y(-y_rot(facing).to_radians());
    let pose = Mat4::from_translation(vec3(0.5, 0.0, 0.5))
        * turn
        * Mat4::from_translation(vec3(0.0, 0.0, THICK));
    let mut faces = Vec::with_capacity(LENGTH * 4 + 1);
    let mut near = Vec3::ZERO;
    let mut before = 0.0;
    for (at, angle) in angles(pos, time, partial).into_iter().enumerate() {
        let far = near + turned(angle, vec3(0.0, 0.0, 1.0 / 16.0));
        let column = at as f32;
        segment(&mut faces, (near, far), (before, angle), column);
        (near, before) = (far, angle);
    }
    // The end, which shows the last column again.
    let u = |x: f32| (LENGTH as f32 - 1.0 + x) / TEXTURE[0];
    let end = [
        (-0.5, 1.0, 0.0),
        (-0.5, 0.0, 0.0),
        (0.5, 0.0, 1.0),
        (0.5, 1.0, 1.0),
    ];
    faces.push(Face {
        corners: end.map(|(x, y, across)| (near + vec3(x * THICK, y, 0.0), [u(across), 1.0 - y])),
        normal: Vec3::Z,
    });
    for face in &mut faces {
        face.normal = pose.transform_vector3(face.normal);
        for (corner, _) in &mut face.corners {
            *corner = pose.transform_point3(*corner);
        }
    }
    faces
}

fn turned(angle: f32, at: Vec3) -> Vec3 {
    Mat4::from_rotation_y(angle).transform_vector3(at)
}

/// `FlagBlockTileRenderer.renderCurvedSegment`, a texel long from `near` to
/// `far`. Its sides stay beside each other: they aren't turned with it.
fn segment(faces: &mut Vec<Face>, (near, far): (Vec3, Vec3), angles: (f32, f32), column: f32) {
    let (u0, u1) = (column / TEXTURE[0], (column + 1.0) / TEXTURE[0]);
    let half = vec3(THICK / 2.0, 0.0, 0.0);
    let up = vec3(0.0, HEIGHT / 16.0, 0.0);
    let edge = THICK * 16.0 / TEXTURE[1];
    // One normal for a face: between those of its two ends.
    let normal = turned((angles.0 + angles.1) / 2.0, Vec3::X);
    faces.push(Face {
        corners: [
            (near + half, [u0, 1.0]),
            (near + half + up, [u0, 0.0]),
            (far + half + up, [u1, 0.0]),
            (far + half, [u1, 1.0]),
        ],
        normal,
    });
    faces.push(Face {
        corners: [
            (near - half + up, [u0, 0.0]),
            (near - half, [u0, 1.0]),
            (far - half, [u1, 1.0]),
            (far - half + up, [u1, 0.0]),
        ],
        normal: -normal,
    });
    faces.push(Face {
        corners: [
            (near + half + up, [u0, 0.0]),
            (near - half + up, [u0, edge]),
            (far - half + up, [u1, edge]),
            (far + half + up, [u1, 0.0]),
        ],
        normal: Vec3::Y,
    });
    faces.push(Face {
        corners: [
            (near - half, [u0, 1.0 - edge]),
            (near + half, [u0, 1.0]),
            (far + half, [u1, 1.0]),
            (far - half, [u1, 1.0 - edge]),
        ],
        normal: Vec3::NEG_Y,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cloth_is_whole_and_looks_outwards() {
        let faces = cloth(Some("south"), BlockPos::new(3, 64, -7), 1234, 0.5);
        assert_eq!(faces.len(), LENGTH * 4 + 1);
        for face in &faces {
            let [a, b, c, _] = face.corners.map(|(at, _)| at);
            let normal = (b - a).cross(c - b).normalize();
            assert!(normal.dot(face.normal) > 0.9, "{:?}", face.normal);
            for (at, uv) in face.corners {
                assert!((0.0..=1.0).contains(&at.y));
                assert!(uv.iter().all(|at| (0.0..=1.0).contains(at)));
            }
        }
        // Out over the block it faces, half a block and a pole's side away.
        let far = faces.iter().flat_map(|face| face.corners);
        let far = far.map(|(at, _)| at.z).fold(0.0, f32::max);
        assert!((1.9..2.07).contains(&far), "{far}");
    }

    #[test]
    fn it_waves_and_comes_round_again() {
        let pos = BlockPos::new(-5, 0, i32::MIN);
        assert_eq!(angles(pos, 7, 0.0), angles(pos, 7 + PERIOD, 0.0));
        assert_ne!(angles(pos, 7, 0.0), angles(pos, 8, 0.0));
        angles(pos, i64::MAX, 0.0);
    }

    #[test]
    fn its_layers_are_the_dye_and_the_patterns() {
        let mut layer = NbtCompound::new();
        layer.insert("Pattern", "cr");
        layer.insert("Color", 14);
        let mut nbt = NbtCompound::new();
        nbt.insert("Patterns", simdnbt::owned::NbtList::Compound(vec![layer]));
        let folder = "supplementaries:textures/entity/banner/flags/";
        let expected = vec![
            (format!("{folder}base.png"), 14),
            (format!("{folder}cross.png"), 14),
        ];
        assert_eq!(layers("supplementaries:flag_red", &nbt), Some(expected));
        let mod_pattern = texture(&FLAGS[0], "alexsmobs:bear");
        assert_eq!(mod_pattern, format!("{folder}alexsmobs/bear.png"));
        assert!(textures().contains(&format!("{folder}base.png")));
    }
}
