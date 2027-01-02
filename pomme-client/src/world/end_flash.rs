//! The flashes in the End's sky, which Vanilla Backport brings to 1.20.1: one
//! in each half minute of the world's time, at a place, a moment and for a
//! while that go by that half minute alone.

use glam::{Mat4, Vec3};

use crate::app::phases::in_game::GameState;
use crate::audio::{Attenuation, AudioEngine, PlayingSound, SoundRef};
use crate::entity::components::Position;
use crate::pack_features::Feature;
use crate::renderer::pipelines::sky::SkyState;
use crate::util::JavaRandom;
use crate::world::environment::Skybox;

/// A flash for every so many ticks.
const EVERY: u64 = 600;
/// The sound comes this long after the light.
const SOUND_AFTER: u64 = 30;
const WEATHER: u8 = 3;

struct Flash {
    /// Ticks into its half minute.
    start: u64,
    lasts: u64,
    /// Where one looks to see it, in degrees.
    pitch: f32,
    yaw: f32,
}

impl Flash {
    fn of(time: u64) -> Self {
        let mut random = JavaRandom::new((time / EVERY) as i64);
        random.next_float();
        let start = random.next_int(201);
        let most = (EVERY as i32 - start).min(380);
        let lasts = 100 + random.next_int(most - 100 + 1);
        Self {
            start: start as u64,
            lasts: lasts as u64,
            pitch: random.next_float() * 70.0 - 60.0,
            yaw: random.next_float() * 360.0 - 180.0,
        }
    }

    /// How strong it is at `time`.
    fn strength(&self, time: u64) -> f32 {
        let since = (time % EVERY).checked_sub(self.start);
        match since.filter(|since| *since <= self.lasts) {
            Some(since) => (since as f32 * std::f32::consts::PI / self.lasts as f32)
                .sin()
                .max(0.0),
            None => 0.0,
        }
    }
}

/// How strong the flash is between the tick before `time` and `time`.
fn strength(time: u64, partial_tick: f32) -> f32 {
    let at = |time| Flash::of(time).strength(time);
    let (before, now) = (at(time.saturating_sub(1)), at(time));
    before + (now - before) * partial_tick
}

fn shown(game: &GameState) -> bool {
    game.environment.skybox == Skybox::End && Feature::EndFlashes.is_on()
}

/// How strongly it colours the light.
pub fn light(game: &GameState, partial_tick: f32) -> f32 {
    if !shown(game) || game.hide_lightning_flashes {
        return 0.0;
    }
    let strength = strength(game.sky_state.game_time, partial_tick);
    match game.boss_bars.iter().any(|bar| bar.flags.create_world_fog) {
        true => strength / 3.0,
        false => strength,
    }
}

/// How strong its picture in the sky is.
pub fn in_sky(game: &GameState, partial_tick: f32) -> f32 {
    match game.boss_bars.iter().any(|bar| bar.flags.create_world_fog) {
        true => 0.0,
        false => light(game, partial_tick),
    }
}

/// How its picture is turned from right overhead.
pub fn pose(sky: &SkyState) -> Mat4 {
    let flash = Flash::of(sky.game_time);
    Mat4::from_rotation_y((180.0 - flash.yaw).to_radians())
        * Mat4::from_rotation_x((-90.0 - flash.pitch).to_radians())
}

/// The sound of the last flash.
#[derive(Default)]
pub struct FlashSound {
    /// The half minute it was for.
    of: Option<u64>,
    playing: Option<PlayingSound>,
}

/// Once a tick. `ear` is the camera.
pub fn tick(audio: &AudioEngine, game: &mut GameState, ear: Position) {
    if !shown(game) {
        game.modded_level.end_flash = FlashSound::default();
        return;
    }
    let time = game.sky_state.game_time;
    let flash = Flash::of(time);
    let (pitch, yaw) = (flash.pitch.to_radians(), flash.yaw.to_radians());
    // `Vec3.directionFromRotation`.
    let way = Vec3::new(
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ) * 10.0;
    let at = Position::new(
        ear.x + f64::from(way.x),
        ear.y + f64::from(way.y),
        ear.z + f64::from(way.z),
    );
    let sound = &mut game.modded_level.end_flash;
    // Its first tick has no strength yet.
    let due = flash.start + 1 + SOUND_AFTER;
    if sound.of == Some(time / EVERY) {
        if let Some(playing) = &sound.playing {
            audio.update_sound(playing, at, 1.0, 1.0);
        }
    } else if (due..due + 20).contains(&(time % EVERY)) {
        let event = SoundRef::event("minecraft:weather.end_flash");
        sound.of = Some(time / EVERY);
        sound.playing = audio.play_streamed(&event, WEATHER, at, 1.0, Attenuation::None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flash_swells_and_fades_within_its_half_minute() {
        for period in 0..200 {
            let start = period * EVERY;
            let flash = Flash::of(start);
            assert!(flash.start <= 200 && (100..=380).contains(&flash.lasts));
            assert!(flash.start + flash.lasts <= EVERY);
            assert!((-60.0..10.0).contains(&flash.pitch));
            assert!((-180.0..180.0).contains(&flash.yaw));
            let at = |ticks| flash.strength(start + ticks);
            assert_eq!(at(flash.start), 0.0);
            assert!(at(flash.start + 1) > 0.0);
            assert!(at(flash.start + flash.lasts / 2) > 0.99);
            assert!(at(flash.start + flash.lasts) < 1e-3);
        }
    }

    #[test]
    fn the_picture_is_where_the_sound_comes_from() {
        let sky = SkyState {
            game_time: 123_456,
            ..SkyState::default_day()
        };
        let flash = Flash::of(sky.game_time);
        let (pitch, yaw) = (flash.pitch.to_radians(), flash.yaw.to_radians());
        let way = Vec3::new(
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        );
        let middle = pose(&sky).transform_point3(Vec3::Y);
        assert!(middle.abs_diff_eq(way, 1e-4), "{middle} {way}");
    }
}
