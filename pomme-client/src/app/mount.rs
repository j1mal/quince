//! The mount the local player steers: what its tick needs of the game.

use pomme_protocol::serverbound::GamePacket;

use super::input::{Action, InputState};
use super::phases::in_game::GameState;
use crate::entity::components::LookDirection;
use crate::entity::flying_mount::Flight;
use crate::entity::modded_mount::{self, Keys};
use crate::entity::mount::{Rider, tick_steered};
use crate::mob_effect::ActiveMobEffects;
use crate::net::connection::ConnectionHandle;
use crate::physics::collision::CollisionWorld;
use crate::renderer::Renderer;
use crate::renderer::camera::CameraMode;
use crate::ui::text::TextSpan;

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

/// The effects of the mob with that id, if it is one the player can steer.
pub(super) fn effects(game: &mut GameState, id: i32) -> Option<&mut ActiveMobEffects> {
    if let Some(mob) = game.entity_store.living.get_mut(&id) {
        return Some(&mut mob.mount.effects);
    }
    modded_mount::effects(game.non_living_store.get_mut(id)?)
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
    /// The flying mount ridden and how the game was seen before.
    flier: Option<(i32, CameraMode)>,
    /// The ticks until the rider reads about its keys.
    hint: u32,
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
        descend: input.performing_action(Action::FlyDown),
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

/// The flying mount the player steers.
fn flight(game: &GameState) -> Option<(i32, &'static Flight)> {
    let id = game.steered_modded()?;
    let mount = game.non_living_store.get(id)?.mount.as_ref()?;
    Some((id, mount.flight()?))
}

/// How far back the third-person camera is, and how far up: a flying mount is
/// seen from further off.
pub(super) fn third_person(game: &GameState) -> (f32, f32) {
    let distance = game.third_person_distance();
    flight(game).map_or((distance, 0.0), |(_, flight)| {
        (distance + flight.camera_back, flight.camera_up)
    })
}

/// What a flying mount's mod does to the view: its rider looks where it does
/// on mounting, sees it from behind until they get off, and soon reads which
/// keys take it up and down.
pub(super) fn tick_view(game: &mut GameState, input: &InputState, renderer: &mut Renderer) {
    /// `MountControlsMessenger`'s delay.
    const HINT: u32 = 60;
    let flight = flight(game);
    let before = game.mount_told.flier;
    if before.map(|(id, _)| id) != flight.map(|(id, _)| id) {
        let mode = before.map_or(renderer.camera_mode(), |(_, mode)| mode);
        game.mount_told.flier = flight.map(|(id, _)| (id, mode));
        game.mount_told.hint = if flight.is_some() { HINT } else { 0 };
        if let Some((id, _)) = flight {
            renderer.set_camera_mode(CameraMode::ThirdPersonBack);
            if let Some(mount) = game.non_living_store.get(id) {
                let look = LookDirection::new(mount.y_rot, mount.x_rot);
                game.player.look_dir = look;
                game.player.prev_look_dir = look;
                renderer.set_camera_look_dir(look);
            }
        } else {
            renderer.set_camera_mode(mode);
        }
    }
    let Some((_, flight)) = flight else {
        return;
    };
    let hint = &mut game.mount_told.hint;
    if *hint == 0 {
        return;
    }
    *hint -= 1;
    if *hint == 0 {
        let name = |action| input.key_bindings.key_name(action);
        let text = crate::lang::translate(&flight.hint)
            .unwrap_or("%1$s / %2$s")
            .replace("%1$s", &name(Action::Jump))
            .replace("%2$s", &name(Action::FlyDown))
            .replacen("%s", &name(Action::Jump), 1)
            .replacen("%s", &name(Action::FlyDown), 1);
        game.action_bar = Some((vec![TextSpan::new(text, [1.0; 4])], game.tick_count));
    }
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
