//! Opening shulkers push the player (`Shulker.onPeekAmountChange`).
// TODO: vanilla's client moves other entities too; the server's position
// updates do it here.

use pomme_registry::builtin::EntityKind;

use super::phases::in_game::GameState;
use crate::physics::collision::CollisionWorld;
use crate::physics::movement;
use crate::player::is_spectator;

/// After the entities' tick.
pub fn push_player(game: &mut GameState) {
    let rides = game.riding_vehicle_id.is_some();
    if !game.position_set || rides || is_spectator(game.player.game_mode) {
        return;
    }
    let living = game.entity_store.living.values();
    let shulkers = living.filter(|e| e.entity_type == EntityKind::Shulker);
    let sweeps: Vec<_> = shulkers
        .filter_map(|e| e.shulker.sweep(*e.position))
        .filter(|(swept, _)| swept.intersects(&game.player.bounding_box()))
        .collect();
    if sweeps.is_empty() {
        return;
    }
    let extra_boxes = game.collidable_player_boxes();
    let world = CollisionWorld::with_block_entities(
        &game.chunk_store,
        game.block_registry.block_state_table(),
        &game.block_entity_anim,
    )
    .with_extra_boxes(&extra_boxes);
    for (_, by) in sweeps {
        movement::move_by_shulker(&mut game.player, world, game.block_registry.tags(), by);
    }
}
