//! What only the player hears: diving in and out with the sounds of the deep
//! between, and what the server just tells the one it happened to: an arrow
//! that hit another player, a pufferfish's sting, an elder guardian's curse.
//! From 1.20.1's `LocalPlayer`, `UnderwaterAmbientSoundHandler` and
//! `ClientPacketListener.handleGameEvent`.

use glam::DVec3;

use crate::app::phases::in_game::GameState;
use crate::audio::{
    Attenuation, AudioEngine, CATEGORY_AMBIENT, CATEGORY_HOSTILE, CATEGORY_NEUTRAL,
    CATEGORY_PLAYERS, PlayingSound, SoundRef,
};
use crate::particle::ServerParticleKind;

/// `ClientboundGameEventPacket.Type` ids.
pub const ARROW_HIT_PLAYER: u8 = 6;
pub const PUFFER_FISH_STING: u8 = 9;
pub const GUARDIAN_ELDER_EFFECT: u8 = 10;

/// `UnderwaterAmbientSoundInstance.FADE_DURATION`.
const FADE_TICKS: i32 = 40;

/// Whether the player is under water, and the sound that goes on meanwhile
/// with how far it has faded in.
#[derive(Default)]
pub struct Dive {
    under: bool,
    deep: Option<(PlayingSound, i32)>,
}

/// The now and then sounds of the deep, by what `chance` came up.
fn addition(chance: f32) -> Option<&'static str> {
    match chance {
        c if c < 1.0e-4 => Some("ambient.underwater.loop.additions.ultra_rare"),
        c if c < 0.001 => Some("ambient.underwater.loop.additions.rare"),
        c if c < 0.01 => Some("ambient.underwater.loop.additions"),
        _ => None,
    }
}

/// How far a loop has faded after another tick; `None` once it is gone.
fn faded(fade: i32, under: bool) -> Option<i32> {
    let fade = (if under { fade + 1 } else { fade - 2 }).min(FADE_TICKS);
    (fade >= 0).then_some(fade)
}

pub fn tick(audio: &AudioEngine, game: &mut GameState) {
    let (under, eyes) = (game.player.eyes_in_water, game.player.eye_pos());
    let dive = &mut game.modded_level.dive;
    let play = |event: &str| {
        let (sound, seed) = (SoundRef::event(event), fastrand::u64(..));
        audio.play_world_sound(&sound, CATEGORY_AMBIENT, eyes, 1.0, 1.0, seed);
    };
    if under != dive.under {
        dive.under = under;
        play(if under {
            "ambient.underwater.enter"
        } else {
            "ambient.underwater.exit"
        });
    }
    if under && dive.deep.is_none() {
        let sound = SoundRef::event("ambient.underwater.loop");
        // A silent one is refused a source.
        let quiet = 1.0 / FADE_TICKS as f32;
        let none = Attenuation::None;
        let deep = audio.play_looping_sound(&sound, CATEGORY_AMBIENT, eyes, quiet, 1.0, none);
        dive.deep = deep.map(|deep| (deep, 0));
    }
    if let Some((sound, fade)) = dive.deep.take() {
        match faded(fade, under) {
            Some(fade) => {
                audio.update_sound(&sound, eyes, fade as f32 / FADE_TICKS as f32, 1.0);
                dive.deep = Some((sound, fade));
            }
            None => audio.stop(sound.id),
        }
    }
    if let Some(event) = addition(fastrand::f32()).filter(|_| under) {
        play(event);
    }
}

/// Plays and shows what the server told the player alone.
pub fn told(audio: &AudioEngine, game: &mut GameState, event: u8, param: f32, camera: DVec3) {
    let feet = game.player.position;
    let (sound, category, pos, volume, pitch) = match event {
        ARROW_HIT_PLAYER => (
            "entity.arrow.hit_player",
            CATEGORY_PLAYERS,
            game.player.eye_pos(),
            0.18,
            0.45,
        ),
        PUFFER_FISH_STING => ("entity.puffer_fish.sting", CATEGORY_NEUTRAL, feet, 1.0, 1.0),
        GUARDIAN_ELDER_EFFECT => {
            if let Some(ghost) = ServerParticleKind::named("minecraft:elder_guardian") {
                let store = &mut game.particle_store;
                store.add_server_particle(ghost, false, feet.into(), DVec3::ZERO, camera);
            }
            if param.round() != 1.0 {
                return;
            }
            (
                "entity.elder_guardian.curse",
                CATEGORY_HOSTILE,
                feet,
                1.0,
                1.0,
            )
        }
        _ => return,
    };
    let seed = fastrand::u64(..);
    audio.play_world_sound(&SoundRef::event(sound), category, pos, volume, pitch, seed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deep_fades_out_twice_as_fast() {
        assert_eq!(faded(0, true), Some(1));
        assert_eq!(faded(40, true), Some(40));
        assert_eq!(faded(40, false), Some(38));
        assert_eq!(faded(1, false), None);
    }

    #[test]
    fn the_rarest_sound_comes_first() {
        assert!(addition(0.0).is_some_and(|event| event.ends_with("ultra_rare")));
        assert!(addition(0.005).is_some_and(|event| event.ends_with("additions")));
        assert_eq!(addition(0.5), None);
    }
}
