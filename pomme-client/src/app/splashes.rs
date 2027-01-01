//! The drops and bubbles of whatever falls into water, from 1.20.1's
//! `Entity.doWaterSplashEffect`. The sound is the server's, but for the
//! player's own.

use std::collections::HashMap;

use glam::DVec3;

use crate::app::phases::in_game::GameState;
use crate::entity::{is_boat, living_entity_dimensions};
use crate::particle::ServerParticleKind;
use crate::physics::aabb::Aabb;

/// A dropped item's box, half its width and its height.
const ITEM: (f64, f64) = (0.125, 0.25);

/// Who was in water a tick ago, by id.
pub type Wet = HashMap<i32, bool>;

struct Bather {
    id: i32,
    feet: DVec3,
    width: f64,
    velocity: DVec3,
    wet: bool,
}

/// How many drops, and as many bubbles, one so wide makes.
fn drops(width: f64) -> usize {
    // No entity of the game is wider than the dragon's 16 blocks.
    (1.0 + width.clamp(0.0, 16.0) * 20.0).ceil() as usize
}

pub fn tick(game: &mut GameState, camera_pos: DVec3) {
    let states = game.block_registry.block_state_table();
    let (chunks, tags) = (&game.chunk_store, game.block_registry.tags());
    let touches =
        |bounds: &Aabb| crate::player::water_contact(chunks, states, tags, bounds).height > 0.0;
    let player = &game.player;
    let mut bathers = vec![Bather {
        id: player.entity_id,
        feet: player.position.into(),
        width: {
            let bounds = player.bounding_box();
            bounds.max.x - bounds.min.x
        },
        velocity: *player.velocity,
        wet: player.in_water && !crate::player::is_spectator(player.game_mode),
    }];
    for (&id, e) in &game.entity_store.living {
        let size = living_entity_dimensions(e);
        let feet = DVec3::from(e.position);
        bathers.push(Bather {
            id,
            feet,
            width: f64::from(size.width),
            velocity: e.velocity,
            wet: touches(&size.make_bounding_box(feet)),
        });
    }
    for (id, e) in game.non_living_store.all() {
        let bounds = e.dimensions_box(*e.position);
        bathers.push(Bather {
            id,
            feet: *e.position,
            width: bounds.max.x - bounds.min.x,
            velocity: e.velocity,
            wet: e.in_water(),
        });
    }
    for (id, feet, velocity) in game.item_entity_store.moving() {
        let (half, height) = ITEM;
        let bounds = Aabb {
            min: feet - DVec3::new(half, 0.0, half),
            max: feet + DVec3::new(half, height, half),
        };
        bathers.push(Bather {
            id,
            feet,
            width: half * 2.0,
            velocity,
            wet: touches(&bounds),
        });
    }

    let riders = game.every_rider_vehicle();
    let mut wet = Wet::with_capacity(bathers.len());
    for bather in bathers {
        // One in a boat stays dry.
        let in_boat = riders
            .get(&bather.id)
            .and_then(|vehicle| game.entity_store.living.get(vehicle))
            .is_some_and(|vehicle| is_boat(vehicle.entity_type));
        let now = bather.wet && !in_boat;
        // One that wasn't there a tick ago came in the water.
        if now && game.modded_level.wet.get(&bather.id) == Some(&false) {
            splash(game, &bather, camera_pos);
        }
        wet.insert(bather.id, now);
    }
    game.modded_level.wet = wet;
}

fn splash(game: &mut GameState, bather: &Bather, camera_pos: DVec3) {
    let surface = bather.feet.y.floor() + 1.0;
    let mut give = |kind: ServerParticleKind, velocity: DVec3| {
        let off = || (fastrand::f64() * 2.0 - 1.0) * bather.width;
        let at = DVec3::new(bather.feet.x + off(), surface, bather.feet.z + off());
        game.particle_store
            .add_server_particle(kind, false, at, velocity, camera_pos);
    };
    for _ in 0..drops(bather.width) {
        let sinking = DVec3::Y * (fastrand::f64() * 0.2);
        give(ServerParticleKind::Bubble, bather.velocity - sinking);
    }
    let Some(drop) = ServerParticleKind::named("minecraft:splash") else {
        return;
    };
    for _ in 0..drops(bather.width) {
        give(drop, bather.velocity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wider_one_makes_more_drops() {
        assert_eq!(drops(0.25), 6);
        assert_eq!(drops(0.6), 13);
        assert_eq!(drops(f64::INFINITY), 321);
        assert_eq!(drops(-1.0), 1);
    }
}
