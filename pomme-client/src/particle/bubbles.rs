//! Bubbles that pop, and those before the mouth of who is under water (Subtle
//! Effects), from `bubbles` in `modded/compat/<mod>.json`.

use std::sync::LazyLock;

use glam::DVec3;
use serde::Deserialize;

use super::{Kind, Particle, ParticleStore, ServerParticleKind, beyond_particle_range};
use crate::entity::components::LookDirection;

/// 1.15.3's `DrowningTicker` and `BubbleParticleMixin`, with the pack's
/// settings.
// TODO: the pop's sound, and bubbles of other kinds, which don't pop.
#[derive(Debug, Deserialize)]
struct Rule {
    /// What one leaves when it goes.
    pop: String,
    /// How many ticks of 30 have a breath.
    breaths: u32,
    /// How many times longer than others a breath's last.
    lasts: i32,
    /// Who breathes them out besides players.
    mobs: Vec<String>,
}

static RULE: LazyLock<Option<Rule>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("bubbles"));

/// Whether mobs of the kind `name` give off bubbles under water.
pub fn breathes(name: &str) -> bool {
    RULE.as_ref().is_some_and(|rule| {
        let plain = name.strip_prefix("minecraft:").unwrap_or(name);
        plain == "player" || rule.mobs.iter().any(|mob| mob == plain)
    })
}

/// `ParticleSpawnUtil.spawnEntityFaceParticle`: a little before and below
/// `eye`, whichever way it looks.
fn mouth(eye: DVec3, look: LookDirection) -> DVec3 {
    let (sin_y, cos_y) = f64::from(look.y_rot_deg()).to_radians().sin_cos();
    let (sin_x, cos_x) = f64::from(look.x_rot_deg()).to_radians().sin_cos();
    let up = DVec3::new(-sin_y * sin_x, cos_x, cos_y * sin_x);
    eye + look.as_vec().as_dvec3() * 0.6 - up * 0.1
}

impl ParticleStore {
    /// A tick of someone whose eyes are under water.
    pub fn breathe_under_water(&mut self, eye: DVec3, look: LookDirection, camera_pos: DVec3) {
        let Some(rule) = RULE.as_ref() else { return };
        let at = mouth(eye, look);
        if fastrand::u32(..30) >= rule.breaths || beyond_particle_range(camera_pos, at) {
            return;
        }
        let mut bubble = Particle::bubble(at, DVec3::ZERO, &self.sprites.bubble);
        bubble.lifetime *= rule.lasts;
        self.push(bubble);
    }

    /// Where the bubbles that went this tick were, and how fast.
    pub(super) fn pop(&mut self, gone: Vec<(DVec3, DVec3)>, camera_pos: DVec3) {
        let pop = RULE
            .as_ref()
            .and_then(|rule| ServerParticleKind::named(&rule.pop));
        let Some(pop) = pop else { return };
        for (at, speed) in gone {
            self.add_server_particle(pop, false, at, speed, camera_pos);
        }
    }
}

impl Particle {
    pub(super) fn gone_bubble(&self, alive: bool) -> Option<(DVec3, DVec3)> {
        (!alive && matches!(self.kind, Kind::Bubble)).then_some((self.pos, self.vel))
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
        let rule: Rule = serde_json::from_value(file["bubbles"].clone()).unwrap();
        assert_eq!((rule.breaths, rule.lasts), (3, 3));
        assert!(rule.mobs.iter().any(|mob| mob == "villager"));
    }

    #[test]
    fn the_mouth_is_before_and_under_the_eyes() {
        let close = |look: LookDirection, to: DVec3| {
            let at = mouth(DVec3::ZERO, look);
            assert!((at - to).length() < 1e-5, "{at}");
        };
        close(LookDirection::new(0.0, 0.0), DVec3::new(0.0, -0.1, 0.6));
        // Straight down: the chin is toward the back.
        close(LookDirection::new(0.0, 90.0), DVec3::new(0.0, -0.6, -0.1));
    }
}
