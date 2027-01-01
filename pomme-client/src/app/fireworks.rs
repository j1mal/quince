//! Firework rockets: the sparks they fly with, and their end.

use glam::{DVec3, dvec3};
use pomme_item::components::CustomData;
use pomme_registry::builtin::{EntityKind, ItemKind};

use crate::app::phases::in_game::GameState;
use crate::entity::non_living::NonLivingEntity;
use crate::particle::{ServerParticleKind, next_gaussian};

/// Where a rocket is: one that pulls a glider, at their hand.
fn place(game: &GameState, rocket: &NonLivingEntity) -> DVec3 {
    let Some(id) = rocket.attached_to else {
        return *rocket.position;
    };
    let player = &game.player;
    // TODO: which hand another player holds it in.
    let (at, y_rot, hand) = if id == player.entity_id {
        let off = player.inventory.offhand().as_present();
        let side = if off.is_some_and(|stack| stack.kind == ItemKind::FireworkRocket) {
            -80.0
        } else {
            80.0
        };
        (*player.position, player.look_dir.y_rot_deg(), side)
    } else if let Some(other) = game.entity_store.living.get(&id) {
        (*other.position, other.look_dir.y_rot_deg(), 80.0)
    } else {
        return *rocket.position;
    };
    let (sin, cos) = f64::from(y_rot + hand).to_radians().sin_cos();
    at + dvec3(-sin, 0.0, cos) * 0.5
}

/// The sparks behind each rocket.
pub fn tick(game: &mut GameState, camera: DVec3) {
    let rockets = game.non_living_store.entities();
    let rockets = rockets.filter(|(_, rocket)| rocket.kind == EntityKind::FireworkRocket);
    let sparks: Vec<_> = rockets
        .map(|(_, rocket)| {
            let up = -rocket.velocity.y * 0.5;
            let vel = dvec3(next_gaussian() * 0.05, up, next_gaussian() * 0.05);
            (place(game, rocket), vel)
        })
        .collect();
    for (pos, vel) in sparks {
        let kind = ServerParticleKind::Firework;
        (game.particle_store).add_server_particle(kind, false, pos, vel, camera);
    }
}

/// `FireworkRocketEntity.handleEntityEvent`'s event 17.
pub fn burst(game: &mut GameState, id: i32) {
    let rocket = game.non_living_store.get(id);
    let Some(rocket) = rocket.filter(|rocket| rocket.kind == EntityKind::FireworkRocket) else {
        return;
    };
    let (pos, vel) = (place(game, rocket), rocket.velocity);
    let data = rocket
        .item
        .as_ref()
        .and_then(|item| item.component::<CustomData>());
    let tag = data.as_ref().and_then(|data| data.nbt.compound());
    game.particle_store.burst_firework(pos, vel, tag.as_ref());
}
