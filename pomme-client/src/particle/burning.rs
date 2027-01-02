//! What goes up from who burns besides the flames around them (Subtle
//! Effects), from `burning` in `modded/compat/<mod>.json`.

use std::sync::LazyLock;

use glam::DVec3;
use serde::Deserialize;

use super::{ParticleStore, ServerParticleKind};

/// 1.15.3's `EntityFireTicker` with the pack's settings.
#[derive(Debug, Deserialize)]
struct Rule {
    /// Who is wider or higher than this gives off nothing.
    up_to: f32,
    smoke: String,
    flame: String,
    /// Smaller ones give off a flame every other tick.
    flame_half_as_often_under: f32,
    spark: String,
    sparks: u32,
    spark_speed: [f64; 3],
    /// Of a blaze, which gives off sparks and flames all the time.
    blaze_colors: Vec<u32>,
    sound: Sound,
}

#[derive(Debug, Deserialize)]
pub struct Sound {
    pub name: String,
    one_in: u32,
    pub volume: f32,
}

static RULE: LazyLock<Option<Rule>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("burning"));

/// Who burns.
pub struct Burning {
    pub feet: DVec3,
    /// How wide and how high.
    pub size: (f32, f32),
    pub blaze: bool,
}

pub fn in_pack() -> bool {
    RULE.is_some()
}

/// The sound one who burns makes this tick.
pub fn sound() -> Option<&'static Sound> {
    let sound = &RULE.as_ref()?.sound;
    (fastrand::u32(..sound.one_in.max(1)) == 0).then_some(sound)
}

fn either_way(most: f64) -> f64 {
    (fastrand::f64() * 2.0 - 1.0) * most
}

impl Burning {
    /// Somewhere in twice its width, as `Entity.getRandomX(1)` has it.
    fn around(&self) -> DVec3 {
        let (width, height) = (f64::from(self.size.0), f64::from(self.size.1));
        let up = fastrand::f64() * height;
        self.feet + DVec3::new(either_way(width), up, either_way(width))
    }
}

impl ParticleStore {
    /// A tick of one who burns.
    pub fn burn(&mut self, who: &Burning, camera_pos: DVec3) {
        let Some(rule) = RULE.as_ref() else { return };
        let (width, height) = who.size;
        if width > rule.up_to || height > rule.up_to {
            return;
        }
        let mut give = |kind: Option<ServerParticleKind>, speed: DVec3| {
            if let Some(kind) = kind {
                self.add_server_particle(kind, false, who.around(), speed, camera_pos);
            }
        };
        if !who.blaze {
            give(ServerParticleKind::named(&rule.smoke), DVec3::ZERO);
        }
        for _ in 0..rule.sparks.min(16) {
            let color = (who.blaze)
                .then(|| fastrand::choice(&rule.blaze_colors))
                .flatten();
            let spark = match color {
                Some(color) => {
                    let [_, r, g, b] = color.to_be_bytes().map(|part| f32::from(part) / 255.0);
                    ServerParticleKind::swirl(&rule.spark, [r, g, b])
                }
                None => ServerParticleKind::named(&rule.spark),
            };
            give(spark, DVec3::from(rule.spark_speed.map(either_way)));
        }
        let small = width.max(height) < rule.flame_half_as_often_under;
        if !small || fastrand::bool() {
            give(ServerParticleKind::named(&rule.flame), DVec3::ZERO);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_reads() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../../../modded/compat/subtle_effects.json"))
                .unwrap();
        let rule: Rule = serde_json::from_value(file["burning"].clone()).unwrap();
        assert_eq!((rule.up_to, rule.sparks, rule.sound.one_in), (4.0, 2, 90));
        assert_eq!(rule.blaze_colors.len(), 4);
    }

    #[test]
    fn it_goes_up_from_around_who_burns() {
        let who = Burning {
            feet: DVec3::new(5.0, 64.0, 5.0),
            size: (0.6, 1.8),
            blaze: false,
        };
        for _ in 0..100 {
            let off = who.around() - who.feet;
            assert!(off.x.abs() <= 0.61 && off.z.abs() <= 0.61);
            assert!((0.0..1.81).contains(&off.y));
        }
    }
}
