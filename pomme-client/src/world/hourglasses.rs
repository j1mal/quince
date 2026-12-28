//! The sand in an hourglass (`HourGlassBlockTileRenderer`): Supplementaries'.
//! `hourglasses` in `modded/compat/<mod>.json` says which blocks, and how each
//! dust looks and how long it runs.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::Vec3;
use serde::Deserialize;
use simdnbt::owned::NbtCompound;

use super::block::BlockStateData;
use super::cauldrons;
use super::jars::{Filling, cuboid};

pub const VIEW_DISTANCE: f64 = 48.0;
/// Where the sand is on its image.
const AT_IMAGE: [f32; 2] = [0.375, 0.3125];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hourglasses {
    blocks: Vec<String>,
    dusts: HashMap<String, Dust>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dust {
    texture: String,
    /// The ticks it takes to run through.
    duration: f32,
}

static HOURGLASSES: LazyLock<Option<Hourglasses>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        hourglasses: Option<Hourglasses>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return None;
    }
    let read = |json| serde_json::from_str::<File>(json).ok()?.hourglasses;
    crate::compat::FILES.iter().find_map(|(_, json)| read(json))
});

/// The images of all dusts, for the blocks atlas.
pub fn atlas_sprites<'a>() -> impl Iterator<Item = &'a str> {
    let dusts = HOURGLASSES.iter().flat_map(|all| all.dusts.values());
    dusts.map(|dust| -> &'a str { cauldrons::atlas_name(&dust.texture) })
}

pub fn is_hourglass(block: &str) -> bool {
    let named = |all: &Hourglasses| all.blocks.iter().any(|name| name == block);
    HOURGLASSES.as_ref().is_some_and(named)
}

/// The sand in `block`, `ticks` after its data came.
pub fn sand(block: &BlockStateData, nbt: &NbtCompound, ticks: f32) -> Vec<Filling> {
    if !is_hourglass(block.id()) {
        return Vec::new();
    }
    let dust =
        super::mimics::item_in(nbt, 0).and_then(|item| HOURGLASSES.as_ref()?.dusts.get(&item));
    let Some(dust) = dust else {
        return Vec::new();
    };
    let facing = block.properties().get("facing");
    let (runs, out) = match facing {
        Some("up") => (1.0, Vec3::Y),
        Some("down") => (-1.0, Vec3::NEG_Y),
        Some("north") => (0.0, Vec3::NEG_Z),
        Some("south") => (0.0, Vec3::Z),
        Some("west") => (0.0, Vec3::NEG_X),
        _ => (0.0, Vec3::X),
    };
    let progress = nbt.float("Progress").filter(|part| part.is_finite());
    let progress = progress.unwrap_or(0.0) + runs * ticks.max(0.0) / dust.duration.max(1.0);
    let progress = progress.clamp(0.0, 1.0);
    let part = |side: f32, full: f32, falls: bool| {
        let height = full * 0.25;
        let bottom = Vec3::Y * 0.375 + out * side * 0.25;
        let mut cubes = Vec::new();
        if height > 0.0 {
            cubes.push((0.25, height, bottom));
            // What runs down from the upper half.
            if falls {
                cubes.push((0.0625, height + 0.25, bottom - Vec3::Y * 0.25));
            }
        }
        cubes
    };
    let cubes =
        part(-1.0, progress, runs < 0.0)
            .into_iter()
            .chain(part(1.0, 1.0 - progress, runs > 0.0));
    let faces = cubes.flat_map(|(width, height, at)| {
        cuboid(width, height, 0.0).into_iter().map(move |mut face| {
            for (corner, [u, v]) in &mut face.corners {
                *corner += at;
                *u += AT_IMAGE[0];
                *v += AT_IMAGE[1] - (1.0 - height.max(width));
            }
            face
        })
    });
    vec![Filling {
        texture: cauldrons::atlas_name(&dust.texture),
        color: 0xFF_FFFF,
        light: 0,
        clear: false,
        faces: faces.collect(),
    }]
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;
    use crate::world::block::BlockStateTable;

    #[test]
    fn a_block_that_is_no_hourglass_has_no_sand() {
        let table = BlockStateTable::native();
        let stone = table.block_state_data(table.find_state("stone", &[]));
        let nbt = NbtCompound::from_values(vec![("Progress".into(), NbtTag::Float(0.5))]);
        assert!(sand(stone, &nbt, 0.0).is_empty());
        assert!(is_hourglass("supplementaries:hourglass"));
    }

    #[test]
    fn every_dust_takes_some_time() {
        let all = HOURGLASSES.as_ref().unwrap();
        assert!(all.dusts.values().all(|dust| dust.duration >= 1.0));
        assert_eq!(all.dusts["minecraft:sand"].duration, 70.0);
    }
}
