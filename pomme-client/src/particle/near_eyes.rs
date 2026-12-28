//! Particles fainter close to the eyes (Subtle Effects), from
//! `particles_faded_near_eyes` in `modded/compat/<mod>.json`.

use std::sync::LazyLock;

use serde::Deserialize;

/// How much nearer its full strength one gets each tick away from the eyes:
/// `SpellParticle.tick` and the mod's copy of it, 0.05 each.
const BACK: f32 = 1.0 - 0.95 * 0.95;

/// 1.15.3's `SpellParticleMixin`, with the pack's
/// `potionParticleAlphaNearPlayer`.
#[derive(Debug, Deserialize)]
pub(super) struct Rule {
    particles: Vec<String>,
    /// In blocks.
    within: f64,
    alpha: f32,
}

static RULE: LazyLock<Option<Rule>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("particles_faded_near_eyes"));

/// The rule for particles of `name`.
pub(super) fn of(name: &str) -> Option<&'static Rule> {
    RULE.as_ref()
        .filter(|rule| rule.particles.iter().any(|n| n == name))
}

impl Rule {
    /// How strong one `away` from the eyes is, which was `before` if ever
    /// close to them.
    // The camera stands in for the eyes: in third person the mod fades none.
    pub(super) fn alpha(&self, before: Option<f32>, away: f64) -> Option<f32> {
        if away <= self.within {
            return Some(self.alpha);
        }
        before.map(|alpha| alpha + (1.0 - alpha) * BACK)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swirl_is_faint_near_the_eyes_and_comes_back_away_from_them() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../../../modded/compat/subtle_effects.json"))
                .unwrap();
        let rule: Rule = serde_json::from_value(file["particles_faded_near_eyes"].clone()).unwrap();
        assert_eq!(rule.alpha(None, 1.0), Some(0.2));
        assert_eq!(rule.alpha(None, 2.0), None);
        let later = rule.alpha(Some(0.2), 2.0).unwrap();
        assert!((later - 0.278).abs() < 1.0e-4, "{later}");
    }
}
