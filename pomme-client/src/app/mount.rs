//! The mount the local player steers: what its tick needs of the game.

use super::phases::in_game::GameState;
use crate::entity::mount::{Rider, tick_steered};
use crate::physics::collision::CollisionWorld;

pub(super) fn tick(game: &mut GameState) {
    let Some(id) = game.steered_mount() else {
        return;
    };
    let colliders = game.collidable_player_boxes();
    let rider = Rider {
        look: game.player.look_dir,
        strafe: game.player.move_strafe,
        forward: game.player.move_forward,
        sprinting: game.player.sprinting,
    };
    let Some(mount) = game.entity_store.living.get_mut(&id) else {
        return;
    };
    let world = CollisionWorld::with_block_entities(
        &game.chunk_store,
        game.block_registry.block_state_table(),
        &game.block_entity_anim,
    );
    tick_steered(mount, rider, &colliders, world, game.block_registry.tags());
}
