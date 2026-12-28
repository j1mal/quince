//! Leaves as a mod such as Sodium Leaf Culling draws them, once they have
//! leaves or solid blocks on all four sides: faces against them are hidden,
//! and they have no holes unless their model has leaves that stick out.
//! `hidden_leaves` in `modded/compat/<mod>.json` turns it on, as the pack's own
//! settings do.

use std::sync::LazyLock;

use serde::Deserialize;

use crate::world::block::model::Direction;
use crate::world::block::{BlockStateData, BlockTags};

const SIDES: [Direction; 4] = [
    Direction::North,
    Direction::South,
    Direction::West,
    Direction::East,
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    /// The only leaves without holes in a pack with Continuity. It wraps every
    /// block's model, and Embeddium draws those in a way the mod doesn't
    /// reach, unless another mod has wrapped them once more.
    solid_with_continuity: Vec<String>,
}

impl Rule {
    fn may_be_solid(&self, block: &str, continuity: bool) -> bool {
        !continuity || self.solid_with_continuity.iter().any(|name| name == block)
    }
}

static RULE: LazyLock<Option<Rule>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("hidden_leaves"));
static CONTINUITY: LazyLock<bool> =
    LazyLock::new(|| crate::ui::pack_tooltips::client_has_mod("continuity"));

/// Whether `block`'s face against the block at `neighbour` isn't drawn.
pub(super) fn hidden<'a>(
    block: &BlockStateData,
    neighbour: [i32; 3],
    tags: &BlockTags,
    at: impl Fn([i32; 3]) -> &'a BlockStateData,
) -> bool {
    RULE.is_some() && covered(block, neighbour, tags, at)
}

/// Whether the leaves at `pos` are drawn without holes; `loose` is whether
/// their model has quads no neighbour hides.
pub(super) fn solid<'a>(
    pos: [i32; 3],
    tags: &BlockTags,
    at: impl Fn([i32; 3]) -> &'a BlockStateData,
    loose: impl FnOnce() -> bool,
) -> bool {
    let block = at(pos);
    RULE.as_ref().is_some_and(|rule| {
        is_leaves(block, tags)
            && rule.may_be_solid(block.id(), *CONTINUITY)
            && closed_in(pos, tags, at)
            && !loose()
    })
}

fn covered<'a>(
    block: &BlockStateData,
    neighbour: [i32; 3],
    tags: &BlockTags,
    at: impl Fn([i32; 3]) -> &'a BlockStateData,
) -> bool {
    is_leaves(block, tags) && is_leaves(at(neighbour), tags) && closed_in(neighbour, tags, at)
}

fn closed_in<'a>(
    pos: [i32; 3],
    tags: &BlockTags,
    at: impl Fn([i32; 3]) -> &'a BlockStateData,
) -> bool {
    SIDES.into_iter().all(|side| {
        let offset = side.offset();
        let beside = at(std::array::from_fn(|axis| pos[axis] + offset[axis]));
        is_leaves(beside, tags) || beside.occludes_neighbor_faces()
    })
}

/// Of mods' blocks only what the tag has, as they name flat layers of leaves
/// so too.
fn is_leaves(block: &BlockStateData, tags: &BlockTags) -> bool {
    if block.id().contains(':') {
        tags.contains("minecraft:leaves", block.id())
    } else {
        block.is_leaves()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::BlockStateTable;

    #[test]
    fn a_face_is_hidden_by_leaves_that_are_closed_in() {
        let blocks = BlockStateTable::native();
        let block = |name| blocks.block_state_data(blocks.find_state(name, &[]));
        let [oak, birch, stone, air] = ["oak_leaves", "birch_leaves", "stone", "air"].map(block);
        let hidden = |own, middle, west, east| {
            covered(own, [0, 1, 0], BlockTags::empty(), |pos| match pos {
                [0, 1, 0] => middle,
                [-1, 1, 0] => west,
                [1, 1, 0] => east,
                [0, 1, _] => birch,
                _ => air,
            })
        };
        assert!(hidden(oak, birch, oak, stone));
        assert!(!hidden(oak, birch, oak, air));
        assert!(!hidden(oak, stone, oak, oak));
        assert!(!hidden(stone, birch, oak, oak));
    }

    #[test]
    fn continuity_leaves_few_of_them_solid() {
        let json = include_str!("../../../../modded/compat/sodium_leaf_culling.json");
        let file: serde_json::Value = serde_json::from_str(json).unwrap();
        let rule: Rule = serde_json::from_value(file["hidden_leaves"].clone()).unwrap();
        assert!(rule.may_be_solid("oak_leaves", false));
        assert!(!rule.may_be_solid("oak_leaves", true));
        assert!(rule.may_be_solid("twilightforest:canopy_leaves", true));
        assert!(!rule.may_be_solid("twilightforest:dark_leaves", true));
    }
}
