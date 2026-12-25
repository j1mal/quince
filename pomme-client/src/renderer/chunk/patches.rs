//! Patches of moss or clover a mod shapes in code: a thin slab as large as
//! chance has it, joined to its neighbours', with tufts along its edges if
//! `shaggy`. `patches` in `modded/compat/<mod>.json` names them.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::compat::FILES;
use crate::util::JavaRandom;
use crate::world::block::BlockStateData;
use crate::world::block::model::{BakedQuad, Direction, TextureId, face_positions, face_uvs};
use crate::world::block::render_assets::Tint;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    texture: String,
    #[serde(default)]
    shaggy: bool,
}

static PATCHES: LazyLock<HashMap<String, Patch>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        patches: HashMap<String, Patch>,
    }
    if pomme_modpack::active().is_none() && !cfg!(test) {
        return HashMap::new();
    }
    let files = FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok());
    files.flat_map(|file| file.patches).collect()
});

pub(crate) fn is_patch(block: &str) -> bool {
    PATCHES.contains_key(block)
}

/// From one corner to the other, in sixteenths.
#[derive(Clone, Copy)]
struct Slab {
    min: [f32; 3],
    max: [f32; 3],
}

/// The patch's quads, `random` being the block's.
pub(super) fn quads(
    block: &BlockStateData,
    random: impl Fn() -> Option<JavaRandom>,
) -> Option<Vec<BakedQuad>> {
    let patch = PATCHES.get(block.id())?;
    let texture = TextureId::intern(&patch.texture);
    let mut random = random()?;
    let mut quads = Vec::new();
    let [a, b, c, d] = draws(random.next_long());
    let slab = Slab {
        min: [1.0 + b, 0.0, 1.0 + d],
        max: [15.0 - a, 1.0, 15.0 - c],
    };
    let joins = |side: &str| block.properties().get(side) == Some("true");
    let mut whole = slab;
    if joins("west") {
        whole.min[0] = 0.0;
    }
    if joins("north") {
        whole.min[2] = 0.0;
    }
    if joins("east") {
        whole.max[0] = 16.0;
    }
    if joins("south") {
        whole.max[2] = 16.0;
    }
    push(&mut quads, texture, whole);
    if patch.shaggy {
        // West, east, north and south: `out` across the edge, 2 - `out`
        // along it.
        for (out, positive, salt) in [(0, false, 7), (0, true, 17), (2, false, 23), (2, true, 11)] {
            let long = random.next_long();
            let long = long
                .wrapping_mul(long)
                .wrapping_mul(42_317_861)
                .wrapping_add(long.wrapping_mul(salt));
            let [skip, first, inset, second] = draws(long).map(|draw| draw + 1.0);
            let along = 2 - out;
            let mut tuft = slab;
            if positive {
                tuft.min[out] = slab.max[out];
                tuft.max[out] = slab.max[out] + 1.0;
            } else {
                tuft.max[out] = slab.min[out];
                tuft.min[out] = slab.min[out] - 1.0;
            }
            tuft.min[along] += skip;
            let end = slab.max[along];
            let both = end - (first + inset + second) > tuft.min[along];
            if out == 0 && !both {
                tuft.max[along] = end - inset;
                push(&mut quads, texture, tuft);
                continue;
            }
            tuft.max[along] = tuft.min[along] + first;
            push(&mut quads, texture, tuft);
            tuft.max[along] = end - inset;
            tuft.min[along] = tuft.max[along] - second;
            push(&mut quads, texture, tuft);
        }
    }
    Some(quads)
}

/// `PatchBlock.AABBFromLong`'s four draws, 0 to 3 each.
fn draws(long: i64) -> [f32; 4] {
    [12, 15, 18, 21].map(|shift| (long >> shift & 3) as f32)
}

/// Its top and sides.
fn push(quads: &mut Vec<BakedQuad>, texture: TextureId, slab: Slab) {
    let Slab { min, max } = slab;
    let sides = [
        (Direction::Up, [min[0], min[2], max[0], max[2]], 0),
        (Direction::North, [max[0], min[2] + 1.0, min[0], min[2]], 0),
        (Direction::East, [max[0], min[2], max[0] - 1.0, max[2]], 90),
        (Direction::South, [min[0], max[2], max[0], max[2] - 1.0], 0),
        (Direction::West, [min[0], max[2], min[0] + 1.0, min[2]], 90),
    ];
    for (side, uv, rotation) in sides {
        let (from, to) = (min.map(|at| at / 16.0), max.map(|at| at / 16.0));
        quads.push(BakedQuad {
            positions: face_positions(side, from, to),
            uvs: face_uvs(side, from, to, Some(&uv), Some(rotation)),
            texture,
            cullface: None,
            tint: Tint::None,
            tint_index: None,
            shade_light: side.shade_light(),
            shade_face: Some(side),
            emission: 0,
            ambient_occlusion: false,
        });
    }
}

pub(super) fn textures() -> impl Iterator<Item = &'static str> {
    PATCHES
        .values()
        .map(|patch| TextureId::intern(&patch.texture).name())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::BlockStateTable;

    #[test]
    fn a_patch_stays_in_its_block() {
        assert!(is_patch("twilightforest:moss_patch"));
        let texture = TextureId::intern("t:moss");
        for seed in 0..200 {
            let [a, b, c, d] = draws(JavaRandom::new(seed).next_long());
            for draw in [a, b, c, d] {
                assert!((0.0..=3.0).contains(&draw));
            }
        }
        let mut quads = Vec::new();
        let slab = Slab {
            min: [4.0, 0.0, 4.0],
            max: [12.0, 1.0, 12.0],
        };
        push(&mut quads, texture, slab);
        assert_eq!(quads.len(), 5);
        // The top shows the same part of the image as it covers.
        assert_eq!(quads[0].uvs[0], [0.25, 0.25]);
        let stone = BlockStateTable::native().first_state_of("stone").unwrap();
        let stone = BlockStateTable::native().block_state_data(stone);
        assert!(super::quads(stone, || Some(JavaRandom::new(1))).is_none());
    }
}
