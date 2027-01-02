//! The particles mobs give off as they live, from their `aiStep`s and `tick`s,
//! which are alike in 1.20.1 and today.

use glam::DVec3;
use pomme_registry::builtin::EntityKind;

use crate::app::phases::in_game::GameState;
use crate::audio::{AudioEngine, CATEGORY_NEUTRAL, SoundRef};
use crate::entity::dimensions::EntityDimensions;
use crate::entity::light::is_on_fire;
use crate::entity::wither::{self, WitherSim};
use crate::entity::{LivingEntity, living_entity_dimensions};
use crate::particle::burning::{self, Burning};
use crate::particle::{ServerParticleKind, bubbles, next_gaussian};
use crate::physics::movement::{mth_cos, mth_sin};
use crate::player::is_spectator;
use crate::world::block::FluidKind;

/// Who breathes out bubbles (Subtle Effects).
// TODO: only while it has air left, which isn't kept for others.
fn breathe(game: &mut GameState, camera_pos: DVec3) {
    let (chunks, table) = (&game.chunk_store, game.block_registry.block_state_table());
    let others = game
        .entity_store
        .living
        .values()
        .filter(|e| bubbles::breathes(e.entity_type.to_str()) && !game.tab_list.is_spectator(e))
        .map(|e| (*e.eye_position(1.0), e.look_dir))
        .filter(|&(eye, _)| {
            let at = eye.floor().as_ivec3();
            let fluid = table
                .block_state_data(chunks.get_block_state(at.x, at.y, at.z))
                .fluid();
            let top = || crate::player::water_height(chunks, table, at.x, at.y, at.z, fluid);
            fluid.kind == FluidKind::Water && eye.y - f64::from(at.y) <= top()
        });
    let player = &game.player;
    let own = (player.eyes_in_water && player.air_supply > 0 && !is_spectator(player.game_mode))
        .then(|| (*player.eye_pos(), player.look_dir));
    for (eye, look) in others.chain(own) {
        game.particle_store
            .breathe_under_water(eye, look, camera_pos);
    }
}

/// Who burns gives off sparks, smoke and flames (Subtle Effects).
fn burn(game: &mut GameState, audio: &AudioEngine, camera_pos: DVec3) {
    if !burning::in_pack() {
        return;
    }
    let living = game.entity_store.living.values().filter_map(|e| {
        let blaze = e.entity_type == EntityKind::Blaze;
        let size = living_entity_dimensions(e);
        (blaze || is_on_fire(e.entity_type, e.on_fire_flag())).then_some(Burning {
            feet: *e.position,
            size: (size.width, size.height),
            blaze,
        })
    });
    let others = game.non_living_store.all().filter_map(|(_, e)| {
        let size = match e.recording {
            Some(_) => e.interaction_size,
            None => {
                let size = EntityDimensions::of(e.kind);
                (size.width, size.height)
            }
        };
        is_on_fire(e.kind, e.is_on_fire()).then_some(Burning {
            feet: *e.position,
            size,
            blaze: false,
        })
    });
    let player = &game.player;
    let bounds = player.bounding_box();
    let size = (bounds.max - bounds.min).as_vec3();
    let own = player.on_fire.then_some(Burning {
        feet: *player.position,
        size: (size.x, size.y),
        blaze: false,
    });
    for who in living.chain(others).chain(own) {
        game.particle_store.burn(&who, camera_pos);
        if let Some(sound) = burning::sound() {
            audio.play_world_sound(
                &SoundRef::event(&sound.name),
                CATEGORY_NEUTRAL,
                who.feet.into(),
                sound.volume,
                1.0,
                fastrand::u64(..),
            );
        }
    }
}

/// Runs after the living entities tick.
pub(super) fn tick(game: &mut GameState, audio: &AudioEngine, camera_pos: DVec3) {
    breathe(game, camera_pos);
    burn(game, audio, camera_pos);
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
            EntityKind::Evoker | EntityKind::Illusioner => {
                if let Some(color) = spell_color(e.spell_id) {
                    for hand in casting_hands(e.body_y_rot_deg, e.age_in_ticks) {
                        let at = DVec3::from(e.position) + hand;
                        give(swirl(color), at, DVec3::ZERO);
                    }
                }
            }
            EntityKind::Wither => {
                let feet = DVec3::from(e.position);
                let side = |i| WitherSim::side_head_position(feet, e.body_y_rot_deg, i);
                let powered = wither::is_powered(e.health, e.max_health);
                for head in [feet + DVec3::Y * 3.0, side(0), side(1)] {
                    give(
                        Some(ServerParticleKind::Smoke),
                        head + near(0.3),
                        DVec3::ZERO,
                    );
                    if powered && fastrand::u8(..4) == 0 {
                        give(swirl([0.7, 0.7, 0.5]), head + near(0.3), DVec3::ZERO);
                    }
                }
                if e.wither.invulnerable_ticks > 0 {
                    for _ in 0..3 {
                        let mut at = feet + near(1.0);
                        at.y = feet.y + f64::from(fastrand::f32() * 3.3);
                        give(swirl([0.7, 0.7, 0.9]), at, DVec3::ZERO);
                    }
                }
            }
            _ => {}
        }
    }
    for (_, e) in game.non_living_store.all() {
        let (count, kind) = match e.kind {
            EntityKind::Arrow if e.arrow_color != -1 => {
                let count = match e.in_ground {
                    true => u32::from(e.tick_count.is_multiple_of(5)),
                    false => 2,
                };
                let color = crate::renderer::chunk::mesher::int_to_rgb(e.arrow_color);
                (count, swirl(color))
            }
            EntityKind::SpectralArrow if !e.in_ground => {
                (1, ServerParticleKind::named("minecraft:instant_effect"))
            }
            _ => continue,
        };
        let Some(kind) = kind else { continue };
        let bounds = e.dimensions_box(*e.position);
        for _ in 0..count {
            let at = if e.kind == EntityKind::Arrow {
                let part = DVec3::new(fastrand::f64(), fastrand::f64(), fastrand::f64());
                bounds.min + (bounds.max - bounds.min) * part
            } else {
                *e.position
            };
            game.particle_store
                .add_server_particle(kind, false, at, DVec3::ZERO, camera_pos);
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

fn swirl(color: [f32; 3]) -> Option<ServerParticleKind> {
    ServerParticleKind::swirl("minecraft:entity_effect", color)
}

/// `SpellcasterIllager.IllagerSpell.spellColor`; `None` when none is cast.
fn spell_color(spell: u8) -> Option<[f32; 3]> {
    Some(match spell {
        1 => [0.7, 0.7, 0.8],
        2 => [0.4, 0.3, 0.35],
        3 => [0.7, 0.5, 0.2],
        4 => [0.3, 0.3, 0.8],
        5 => [0.1, 0.1, 0.2],
        _ => return None,
    })
}

/// How far a spellcaster's raised hands are from its feet.
fn casting_hands(body_y_rot_deg: f32, age: u32) -> [DVec3; 2] {
    let turned = body_y_rot_deg.to_radians() + mth_cos(age as f32 * 0.6662) * 0.25;
    let out = DVec3::new(f64::from(mth_cos(turned)), 0.0, f64::from(mth_sin(turned))) * 0.6;
    [out, -out].map(|out| out + DVec3::Y * 1.8)
}

/// Some way off, as far as `spread` most of the time.
fn near(spread: f64) -> DVec3 {
    DVec3::new(next_gaussian(), next_gaussian(), next_gaussian()) * spread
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_known_spell_has_a_colour() {
        assert_eq!(spell_color(0), None);
        assert_eq!(spell_color(2), Some([0.4, 0.3, 0.35]));
        assert_eq!(spell_color(200), None);
    }

    #[test]
    fn the_hands_are_on_either_side() {
        let [one, other] = casting_hands(90.0, 7);
        assert!((one + other - DVec3::Y * 3.6).length() < 1.0e-6);
        assert!((one.distance(other) - 1.2).abs() < 1.0e-3);
    }
}
