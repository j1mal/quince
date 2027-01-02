//! The letters that fly from bookshelves to an enchanting table
//! (`EnchantmentTableBlock.animateTick`).

use std::sync::LazyLock;

use glam::dvec3;
use serde::Deserialize;

use super::BlockTags;
use super::particles::LevelParticle;
use crate::particle::ServerParticleKind;
use crate::physics::block_shape::{CollisionContext, collision_shape};
use crate::position::BlockPos;
use crate::world::level::LevelContext;

/// What `enchanting_tables` in `modded/compat/<mod>.json` changes.
#[derive(Default, Deserialize)]
struct Rules {
    /// Anything but a full block may stand between a shelf and the table.
    #[serde(default)]
    shelves_behind_things: bool,
}

static RULES: LazyLock<Rules> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("enchanting_tables").unwrap_or_default());

/// `EnchantmentTableBlock.BOOKSHELF_OFFSETS`.
fn shelves() -> impl Iterator<Item = (i32, i32, i32)> {
    (-2..=2)
        .flat_map(|x| (0..=1).flat_map(move |y| (-2..=2).map(move |z| (x, y, z))))
        .filter(|&(x, _, z): &(i32, i32, i32)| x.abs() == 2 || z.abs() == 2)
}

// TODO: Easy Magic's chiseled bookshelves, which count by their books.
pub(crate) fn tick(
    pos: BlockPos,
    level: &mut LevelContext<'_>,
    tags: &BlockTags,
    random: &mut fastrand::Rng,
) {
    if level.block_data(pos).id() != "enchanting_table" {
        return;
    }
    for (x, y, z) in shelves() {
        if random.u32(..16) != 0 {
            continue;
        }
        let at = |x, z| {
            let y = pos.y.saturating_add(y);
            level.block_data(BlockPos::new(
                pos.x.saturating_add(x),
                y,
                pos.z.saturating_add(z),
            ))
        };
        let between = at(x / 2, z / 2);
        let open = if RULES.shelves_behind_things {
            collision_shape(between, 0, &CollisionContext::EMPTY).is_some()
        } else {
            tags.contains("minecraft:enchantment_power_transmitter", between.id())
        };
        if !open || !tags.contains("minecraft:enchantment_power_provider", at(x, z).id()) {
            continue;
        }
        let from = dvec3(x.into(), y.into(), z.into())
            + dvec3(random.f64() - 0.5, -random.f64() - 1.0, random.f64() - 0.5);
        level.particles.push(LevelParticle {
            kind: ServerParticleKind::Enchant,
            pos: pos.corner() + dvec3(0.5, 2.0, 0.5),
            velocity: from,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelves_stand_in_a_ring_two_high() {
        assert_eq!(shelves().count(), 32);
        assert!(shelves().all(|(x, y, z)| x.abs().max(z.abs()) == 2 && (0..2).contains(&y)));
    }
}
