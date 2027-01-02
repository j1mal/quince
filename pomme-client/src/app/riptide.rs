//! Riptide: letting go of such a trident in water or rain throws its holder.
//! The server leaves that to the client.
// TODO: the spin (`startAutoSpinAttack`): its pose, its swirl, and being no
// taller than a swimmer meanwhile.

use glam::{DVec3, dvec3};
use pomme_item::ItemStackData;
use pomme_item::components::Enchantments;
use pomme_registry::builtin::ItemKind;

use super::phases::in_game::GameState;
use crate::physics::block_shape::CollisionContext;
use crate::physics::collision::{CollisionWorld, resolve_collision};
use crate::player::interaction::held::Enchanted;
use crate::renderer::pipelines::weather::{Precip, precipitation_for};

/// How long a trident has to be drawn back.
pub const DRAW_TICKS: i32 = 10;
/// How far off the ground its holder is lifted first.
const HOP: f64 = 1.199_999_928_474_426_3;

/// Throws the player who let go of a riptide trident in this tick. `stacks`
/// are the main and the off hand's.
pub fn tick(game: &mut GameState, stacks: [Option<&ItemStackData>; 2]) {
    let Some(hand) = game.interaction.thrown_trident.take() else {
        return;
    };
    let level = stacks[hand as usize].map_or(0, |stack| level(game, stack, "minecraft:riptide"));
    if level <= 0 || !wet(game) {
        return;
    }
    let player = &mut game.player;
    let look = crate::physics::movement::view_vector(
        player.look_dir.x_rot_deg(),
        player.look_dir.y_rot_deg(),
    );
    *player.velocity += throw(look, level);
    if player.on_ground {
        let world = CollisionWorld::new(&game.chunk_store, game.block_registry.block_state_table());
        let context = CollisionContext::entity(player.position.y, false, false);
        let body = player.bounding_box();
        let hop = dvec3(0.0, HOP, 0.0);
        let (moved, _) = resolve_collision(world, body, hop.into(), 0.0, false, &context);
        player.position += moved;
        player.on_ground = false;
    }
}

/// `TridentItem.releaseUsing`'s push.
fn throw(look: DVec3, level: i32) -> DVec3 {
    look.normalize_or_zero() * (3.0 * (1.0 + f64::from(level.min(255))) / 4.0)
}

/// What `stack`'s enchantments make of holding it in use.
pub fn held(game: &GameState, stack: &ItemStackData) -> Enchanted {
    let level = |right: bool, name| match right {
        true => level(game, stack, name),
        false => 0,
    };
    Enchanted {
        quick_charge: level(
            pomme_item::modded::is_crossbow(stack.kind),
            "minecraft:quick_charge",
        ),
        dry_riptide: level(stack.kind == ItemKind::Trident, "minecraft:riptide") > 0 && !wet(game),
    }
}

/// `Entity.isInWaterOrRain`.
fn wet(game: &GameState) -> bool {
    game.player.in_water || in_rain(game)
}

fn level(game: &GameState, stack: &ItemStackData, wanted: &str) -> i32 {
    let registry = crate::net::ENCHANTMENT_REGISTRY.into();
    let name = |id| {
        let (name, _) = game.registries.entry(&registry, id)?;
        Some(name.to_string())
    };
    stack.component::<Enchantments>().map_or(0, |enchantments| {
        enchantments
            .levels
            .iter()
            .find(|(enchantment, _)| {
                use pomme_registry::DataRegistry;
                name(enchantment.protocol_id()).as_deref() == Some(wanted)
            })
            .map_or(0, |(_, level)| *level)
    })
}

/// `Entity.isInRain`, at the feet.
fn in_rain(game: &GameState) -> bool {
    let feet = crate::position::BlockPos::containing(game.player.position.into());
    let (x, y, z) = (feet.x, feet.y, feet.z);
    let climate = game.biome_climate.get(&game.chunk_store.biome_id(x, y, z));
    game.sky_state.rain() > 0.2
        && game.chunk_store.motion_blocking_height(x, z) <= y
        && climate.is_some_and(|climate| precipitation_for(climate, y) == Precip::Rain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_higher_level_throws_further() {
        assert_eq!(throw(DVec3::Y, 1), dvec3(0.0, 1.5, 0.0));
        assert_eq!(throw(DVec3::X * 2.0, 3), dvec3(3.0, 0.0, 0.0));
    }
}
