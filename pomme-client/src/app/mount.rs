//! The mount the local player steers: what its tick needs of the game.

use pomme_protocol::serverbound::GamePacket;

use super::input::{Action, InputState};
use super::phases::in_game::GameState;
use crate::entity::components::LookDirection;
use crate::entity::modded_mount::{self, Keys};
use crate::entity::mount::{Rider, tick_steered};
use crate::net::connection::ConnectionHandle;
use crate::physics::collision::CollisionWorld;

pub(super) fn tick(game: &mut GameState) {
    let Some(id) = game.steered_mount() else {
        return;
    };
    let colliders = game.collidable_player_boxes();
    let rider = rider(game);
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

fn rider(game: &GameState) -> Rider {
    Rider {
        look: game.player.look_dir,
        strafe: game.player.move_strafe,
        forward: game.player.move_forward,
        sprinting: game.player.sprinting,
    }
}

/// What the server has heard of a mod's mount and its rider.
#[derive(Default)]
pub struct Told {
    /// The mount whose step height it knows.
    step_height: Option<i32>,
    /// The channel's mount and that the jump key is down.
    jumping: Option<&'static modded_mount::Tells>,
}

/// [`tick`] for a mod's mount, telling the server what the mod's client does.
pub(super) fn tick_modded(game: &mut GameState, input: &InputState, connection: &ConnectionHandle) {
    let steered = game.steered_modded();
    let send = |(id, data)| {
        connection
            .packet_tx
            .send(GamePacket::CustomPayload { id, data });
    };
    let me = game.player.entity_id;
    let keys = Keys {
        jump: input.performing_action(Action::Jump),
        sneak: input.performing_action(Action::Sneak),
    };
    let tells = steered
        .and_then(|id| game.non_living_store.get(id)?.recording)
        .and_then(|recording| modded_mount::tells(recording.name()));
    let told = &mut game.mount_told;
    if told.jumping.is_some() != (keys.jump && tells.is_some())
        && let Some(tells) = tells.or(told.jumping)
    {
        told.jumping = keys.jump.then_some(tells).filter(|_| steered.is_some());
        send(tells.jumping(me, told.jumping.is_some()));
    }
    if told.step_height != steered {
        told.step_height = steered;
        if let (Some(id), Some(tells)) = (steered, tells) {
            send(tells.step_height(id));
        }
    }

    let Some(id) = steered else {
        return;
    };
    let colliders = game.collidable_player_boxes();
    let rider = rider(game);
    let Some(mount) = game.non_living_store.get_mut(id) else {
        return;
    };
    let world = CollisionWorld::with_block_entities(
        &game.chunk_store,
        game.block_registry.block_state_table(),
        &game.block_entity_anim,
    );
    let tags = game.block_registry.tags();
    modded_mount::tick(mount, rider, keys, &colliders, world, tags);
    game.entity_positions.insert(id, mount.position);
}

/// Where the steered mount of a mod is, as the server is told each tick.
pub(super) fn move_packet(game: &GameState) -> Option<Vec<u8>> {
    let mount = game.non_living_store.get(game.steered_modded()?)?;
    Some(pomme_protocol::wire::encode_move_vehicle(
        *mount.position,
        mount.y_rot,
        mount.x_rot,
        mount.on_ground(),
    ))
}

/// `handleMoveVehicle` for a mod's mount: it goes where the server says,
/// which the packet returned confirms.
pub(super) fn correct(
    game: &mut GameState,
    position: glam::DVec3,
    y_rot: f32,
    x_rot: f32,
) -> Option<Vec<u8>> {
    let id = game.steered_modded()?;
    let mount = game.non_living_store.get_mut(id)?;
    if mount.position.distance(position) > f64::from(1.0e-5_f32) {
        mount.move_to(position.into(), LookDirection::new(y_rot, x_rot));
        mount.prev_position = mount.position;
    }
    move_packet(game)
}
