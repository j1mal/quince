//! Sounds blocks make by themselves too seldom for the export's `idle.json`,
//! which keeps only some ticks of each: `rare_sounds` in
//! `modded/compat/<mod>.json`, from each block's `animateTick`.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::{DVec3, dvec3};
use serde::Deserialize;

use super::PropMap;
use super::particles::LevelParticle;
use crate::audio::CATEGORY_BLOCKS;
use crate::particle::{self, ParticleSound};
use crate::position::BlockPos;
use crate::world::level::LevelContext;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rare {
    sound: String,
    /// One tick in so many.
    chance: u32,
    /// The least, and how much chance adds.
    volume: [f32; 2],
    pitch: [f32; 2],
    #[serde(default)]
    when: HashMap<String, String>,
    #[serde(default)]
    unless: HashMap<String, String>,
    /// Only under air.
    #[serde(default)]
    open_above: bool,
    /// Comes with it, somewhere on top of the block.
    particle: Option<String>,
}

static RARE: LazyLock<HashMap<String, Vec<Rare>>> = LazyLock::new(|| {
    let sections = crate::ui::pack_tooltips::sections::<HashMap<String, Vec<Rare>>>("rare_sounds");
    sections.flatten().collect()
});

impl Rare {
    fn fits(&self, properties: &PropMap) -> bool {
        let has = |(name, value): (&String, &String)| properties.get(name) == Some(value);
        self.when.iter().all(has) && !self.unless.iter().any(has)
    }
}

/// Plays what the block `name` at `pos` makes this tick, but for what its
/// recording already has.
pub(super) fn play(
    name: &str,
    pos: BlockPos,
    recorded: impl Fn(&str) -> bool,
    level: &mut LevelContext<'_>,
    random: &mut fastrand::Rng,
) {
    for rare in RARE.get(name).into_iter().flatten() {
        if random.u32(..rare.chance.max(1)) != 0
            || !rare.fits(level.block_data(pos).properties())
            || recorded(&rare.sound)
        {
            continue;
        }
        let above = BlockPos::new(pos.x, pos.y + 1, pos.z);
        if rare.open_above && !level.block_data(above).is_air() {
            continue;
        }
        let corner = dvec3(pos.x.into(), pos.y.into(), pos.z.into());
        let mut at = corner + 0.5;
        if let Some(options) = &rare.particle {
            at = corner + dvec3(random.f64(), 1.0, random.f64());
            level
                .particles
                .extend(particle::by_options(options).map(|kind| LevelParticle {
                    kind,
                    pos: at,
                    velocity: DVec3::ZERO,
                }));
        }
        level.sounds.push(ParticleSound {
            event: &rare.sound,
            category: CATEGORY_BLOCKS,
            pos: at,
            volume: rare.volume[0] + random.f32() * rare.volume[1],
            pitch: rare.pitch[0] + random.f32() * rare.pitch[1],
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_is_for_some_states() {
        let of = |json: &str| serde_json::from_str::<Rare>(json).unwrap();
        let up =
            of(r#"{"sound":"a","chance":1,"volume":[1,0],"pitch":[1,0],"when":{"drag":"false"}}"#);
        let charged =
            of(r#"{"sound":"a","chance":1,"volume":[1,0],"pitch":[1,0],"unless":{"charges":"0"}}"#);
        let props = |name, value| PropMap::from_pairs(vec![(name, value)]);
        assert!(up.fits(&props("drag", "false")) && !up.fits(&props("drag", "true")));
        assert!(charged.fits(&props("charges", "2")) && !charged.fits(&props("charges", "0")));
    }
}
