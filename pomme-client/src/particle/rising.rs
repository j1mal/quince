//! Steam that goes straight up through water and drifts once it is out of it,
//! from `rising_particles` in `modded/compat/<mod>.json`. It lives longer than
//! the export's recordings go.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::LazyLock;

use glam::DVec3;
use serde::Deserialize;

/// `Particle.friction`'s default.
const FRICTION: f64 = 0.98f32 as f64;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rule {
    /// The fewest and most ticks it lives.
    life: [i32; 2],
    /// The ticks at the end over which it goes.
    fade: i32,
    /// How far up it goes each tick.
    speed: f64,
    /// The fastest it drifts along each axis.
    drift: f64,
    /// By how much it grows each tick.
    grows: f32,
}

static RULES: LazyLock<HashMap<String, Rule>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("rising_particles").unwrap_or_default());

/// The rule for particles of `name`.
pub(super) fn of(name: &str) -> Option<&'static Rule> {
    RULES.get(name)
}

impl Rule {
    pub(super) fn lives(&self) -> RangeInclusive<i32> {
        let [least, most] = self.life;
        least..=most.max(least)
    }

    /// The way it goes on its next tick, for one that went `before`. One
    /// `in_water` goes straight up; `drifts` is whether it has left it.
    pub(super) fn way(&self, before: DVec3, in_water: bool, drifts: &mut bool) -> DVec3 {
        let mut way = DVec3::new(before.x * FRICTION, self.speed, before.z * FRICTION);
        if !*drifts {
            let any = || match in_water {
                true => 0.0,
                false => (fastrand::f64() * 2.0 - 1.0) * self.drift,
            };
            (way.x, way.z) = (any(), any());
            *drifts = !in_water;
        }
        way
    }

    /// How strong one is with `left` ticks to live.
    pub(super) fn alpha(&self, left: i32) -> f32 {
        (left as f32 / self.fade.max(1) as f32).clamp(0.0, 1.0)
    }

    pub(super) fn grown(&self, size: f32, age: i32) -> f32 {
        size + self.grows * age as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_drifts_once_it_is_out_of_the_water() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../../../modded/compat/betterend.json")).unwrap();
        let rules: HashMap<String, Rule> =
            serde_json::from_value(file["rising_particles"].clone()).unwrap();
        let rule = &rules["betterend:geyser_particle"];
        let mut drifts = false;
        let up = rule.way(DVec3::ZERO, true, &mut drifts);
        assert_eq!((up, drifts), (DVec3::Y * 0.125, false));
        let out = rule.way(up, false, &mut drifts);
        assert!(drifts && out.x.abs() <= 0.2 && out.x != 0.0);
        // It doesn't turn again, and slows down.
        let later = rule.way(out, false, &mut drifts);
        assert_eq!((later.x, later.y), (out.x * FRICTION, 0.125));
        assert_eq!((rule.alpha(300), rule.alpha(50)), (1.0, 0.25));
    }
}
