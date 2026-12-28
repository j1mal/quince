//! The particles mobs give off as they live, from their `aiStep`s and `tick`s,
//! which are alike in 1.20.1 and today.

use glam::DVec3;
use pomme_registry::builtin::EntityKind;

use crate::app::phases::in_game::GameState;
use crate::entity::{LivingEntity, living_entity_dimensions};
use crate::particle::ServerParticleKind;
use crate::physics::movement::{mth_cos, mth_sin};

/// Runs after the living entities tick.
pub(super) fn tick(game: &mut GameState, camera_pos: DVec3) {
    for (&id, e) in &game.entity_store.living {
        let mut give = |kind: Option<ServerParticleKind>, at: DVec3, speed: DVec3| {
            if let Some(kind) = kind {
                game.particle_store
                    .add_server_particle(kind, false, at, speed, camera_pos);
            }
        };
        give(
            e.swirls.give(e.is_invisible),
            somewhere_in(e, 0.5),
            DVec3::ZERO,
        );
        match e.entity_type {
            EntityKind::Blaze => {
                for _ in 0..2 {
                    let kind = Some(ServerParticleKind::LargeSmoke);
                    give(kind, somewhere_in(e, 0.5), DVec3::ZERO);
                }
            }
            EntityKind::Enderman | EntityKind::Endermite => {
                let lower = if e.entity_type == EntityKind::Enderman {
                    0.25
                } else {
                    0.0
                };
                for _ in 0..2 {
                    let speed = DVec3::new(either_way(), -fastrand::f64(), either_way());
                    let at = somewhere_in(e, 0.5) - DVec3::Y * lower;
                    give(ServerParticleKind::named("minecraft:portal"), at, speed);
                }
            }
            EntityKind::GlowSquid => {
                let kind = ServerParticleKind::named("minecraft:glow");
                give(kind, somewhere_in(e, 0.6), DVec3::ZERO);
            }
            EntityKind::Phantom => {
                let time = super::phantom::flap_time(id, e.age_in_ticks as f32);
                let kind = ServerParticleKind::named("minecraft:mycelium");
                let [out, up] = phantom_wing(e, super::phantom::wing(time));
                let middle = DVec3::from(e.position) + up;
                give(kind, middle + out, DVec3::ZERO);
                give(kind, middle - out, DVec3::ZERO);
            }
            EntityKind::Bee if e.bee.has_nectar() && fastrand::f32() < 0.05 => {
                let half_up = f64::from(living_entity_dimensions(e).height) * 0.5;
                for _ in 0..fastrand::u8(1..=2) {
                    let off = DVec3::new(either_way() * 0.3, half_up, either_way() * 0.3);
                    let kind = ServerParticleKind::named("minecraft:falling_nectar");
                    give(kind, DVec3::from(e.position) + off, DVec3::ZERO);
                }
            }
            _ => {}
        }
    }
    let player = &game.player;
    if let Some(kind) = player.swirls.give(player.invisible) {
        let bounds = player.bounding_box();
        let part = DVec3::new(fastrand::f64(), fastrand::f64(), fastrand::f64());
        let at = bounds.min + (bounds.max - bounds.min) * part;
        game.particle_store
            .add_server_particle(kind, false, at, DVec3::ZERO, camera_pos);
    }
}

/// From -1 to 1.
fn either_way() -> f64 {
    fastrand::f64() * 2.0 - 1.0
}

/// `Entity.getRandomX`, `getRandomY` and `getRandomZ`.
fn somewhere_in(e: &LivingEntity, scale: f64) -> DVec3 {
    let size = living_entity_dimensions(e);
    let across = f64::from(size.width) * scale;
    DVec3::from(e.position)
        + DVec3::new(
            either_way() * across,
            f64::from(size.height) * fastrand::f64(),
            either_way() * across,
        )
}

/// How far a phantom's wing tips are out from it and up, its wings at `beat`.
fn phantom_wing(e: &LivingEntity, beat: f32) -> [DVec3; 2] {
    let size = f32::from(e.phantom_size);
    let turned = e.look_dir.y_rot_deg().to_radians();
    let reach = 1.3 + 0.21 * size;
    let up = (0.3 + beat * 0.45) * (size * 0.2 + 1.0);
    [
        DVec3::new(
            f64::from(mth_cos(turned) * reach),
            0.0,
            f64::from(mth_sin(turned) * reach),
        ),
        DVec3::Y * f64::from(up),
    ]
}
