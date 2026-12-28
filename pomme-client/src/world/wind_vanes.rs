//! The turning part of a wind vane (`WindVaneBlockTileRenderer`):
//! Supplementaries'. `wind_vanes` in `modded/compat/<mod>.json` says which
//! blocks they are and how they swing.

use std::sync::LazyLock;

use glam::{Mat4, Vec3, vec3};
use pomme_registry::builtin::BlockEntityKind;
use serde::Deserialize;

use super::bell::{Face, cube};
use super::block::BlockStateData;
use crate::position::BlockPos;

pub const VIEW_DISTANCE: f64 = 64.0;
const SHEET: [f32; 2] = [32.0, 32.0];
const DAY: i64 = 24000;

/// `[blocks.wind_vane]` of the mod's settings, as it comes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WindVanes {
    blocks: Vec<String>,
    texture: String,
    power_scaling: f32,
    /// Two swings: how far, in degrees, and how many ticks each takes.
    swings: [[f32; 2]; 2],
}

static WIND_VANES: LazyLock<Option<WindVanes>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        wind_vanes: Option<WindVanes>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return None;
    }
    let read = |json| serde_json::from_str::<File>(json).ok()?.wind_vanes;
    crate::compat::FILES.iter().find_map(|(_, json)| read(json))
});

pub fn textures() -> impl Iterator<Item = &'static str> {
    WIND_VANES.iter().map(|vanes| vanes.texture.as_str())
}

/// The entity of the block `name`, if it is a wind vane: the server sends no
/// data for one that is placed.
pub fn entity_of(name: &str) -> Option<BlockEntityKind> {
    of(name).and_then(|_| name.parse().ok())
}

fn of(block: &str) -> Option<&'static WindVanes> {
    let named = |vanes: &&WindVanes| vanes.blocks.iter().any(|name| name == block);
    WIND_VANES.as_ref().filter(named)
}

/// The texture and the faces of the vane on `block`, from its corner.
pub fn vane(
    block: &BlockStateData,
    pos: BlockPos,
    now: (i64, f32),
) -> Option<(&'static str, Vec<Face>)> {
    let vanes = of(block.id())?;
    let wind = block.properties().get("wind_strength");
    let wind = wind.and_then(|wind| wind.parse().ok()).unwrap_or(0.0);
    let pose = Mat4::from_translation(Vec3::splat(0.5))
        * Mat4::from_scale(vec3(1.0, -1.0, -1.0))
        * Mat4::from_rotation_y(yaw(vanes, pos, wind, now).to_radians())
        * Mat4::from_scale(Vec3::splat(1.0 / 16.0));
    let faces = cube(
        SHEET,
        [0.0, -11.0],
        vec3(0.0, -8.0, -5.5),
        [0.0, 11.0, 11.0],
    );
    let faces = faces.into_iter().map(|face| Face {
        corners: face.corners.map(|(at, uv)| (pose.transform_point3(at), uv)),
        normal: pose.transform_vector3(face.normal).normalize_or_zero(),
    });
    Some((&vanes.texture, faces.collect()))
}

/// `WindVaneBlockTile.tick`, in degrees. The mod's turns by at most eight
/// degrees a tick, so it takes a moment to follow a change of the weather.
fn yaw(vanes: &WindVanes, pos: BlockPos, wind: f32, (time, partial): (i64, f32)) -> f32 {
    use std::f32::consts::TAU;
    let part = |at: i32| (0.005 * at as f32 % TAU).sin();
    let offset = 400.0 * (part(pos.x) + part(pos.z) + part(pos.y));
    let time = time.rem_euclid(DAY) as f32 + partial + offset;
    let power = (wind * vanes.power_scaling).max(1.0);
    let swing = |[far, period]: [f32; 2]| far * (TAU * (time * power / period % 360.0)).sin();
    vanes.swings.into_iter().map(swing).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_swings_about_and_faster_in_the_wind() {
        let vanes = of("supplementaries:wind_vane").unwrap();
        let at = |wind, time| yaw(vanes, BlockPos::new(0, 0, 0), wind, (time, 0.0));
        assert_eq!(at(0.0, 0), 0.0);
        assert!((at(0.0, 75) - 30.0 * (TAU_SIXTH).sin()).abs() < 1e-3);
        assert!((at(1.0, 25) - at(0.0, 75)).abs() < 1e-3);
        assert!((0..500).all(|time| at(15.0, time).abs() <= 40.0));
        assert!(of("minecraft:stone").is_none());
    }

    const TAU_SIXTH: f32 = std::f32::consts::TAU / 6.0;
}
