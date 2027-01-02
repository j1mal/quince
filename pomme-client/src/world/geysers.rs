//! Subtle Effects' geysers: now and then flames or smoke shoot out of a block
//! of the Nether's ground. Which blocks do follows from their places alone.
//! The rules are `geysers` in `modded/compat/<mod>.json`.

use std::sync::LazyLock;

use glam::{DVec3, dvec3};
use serde::Deserialize;

use super::block::model::Direction;
use super::block::particles::LevelParticle;
use super::block::{BlockStateData, FluidKind, position_seed};
use super::level::{LevelContext, sample_animation_blocks};
use crate::audio::SoundCategory;
use crate::particle::{self, ParticleSound, ServerParticleKind};
use crate::position::BlockPos;
use crate::util::JavaRandom;

/// How many blow at once at most.
const MOST: usize = 256;
/// A chunk this far off or unloaded, its geysers are forgotten.
const FAR: f64 = 128.0;

/// `GeyserType`, with the pack's settings.
// TODO: the mouth it draws on the ground, which needs a flat particle.
#[derive(Deserialize)]
struct Kind {
    /// Its number in the block's seed.
    number: i64,
    dimension: String,
    blocks: Vec<String>,
    /// The share of all such blocks.
    chance: f64,
    /// The blocks over it that must be free.
    height: i32,
    /// For how many ticks it blows and rests, up to 200 less.
    active: i32,
    inactive: i32,
    sound: Sound,
    gives: Vec<Jet>,
}

#[derive(Deserialize)]
struct Sound {
    name: String,
    /// In ticks.
    every: i32,
    volume: f32,
}

#[derive(Deserialize)]
struct Jet {
    /// Any of these.
    particles: Vec<String>,
    /// In place of them in the biome `0`.
    #[serde(default)]
    instead: Option<(String, String)>,
    count: u32,
    /// The slowest and fastest it goes up.
    up: [f64; 2],
}

static KINDS: LazyLock<Vec<Kind>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("geysers").unwrap_or_default());

struct Geyser {
    kind: &'static Kind,
    pos: BlockPos,
    age: i32,
    /// When it stops, and when it may blow again.
    stops: i32,
    again: i32,
}

/// Those that blow or rest.
#[derive(Default)]
pub struct Geysers(Vec<Geyser>);

/// `RandomSource.nextDouble`.
fn next_double(random: &mut JavaRandom) -> f64 {
    let (high, low) = (random.next_bits(26), random.next_bits(27));
    ((i64::from(high) << 27) + i64::from(low)) as f64 / (1u64 << 53) as f64
}

impl Kind {
    /// Whether the block at `pos` is one of those that may have one.
    fn may_be_at(&self, pos: BlockPos) -> bool {
        let seed = position_seed(pos.x, pos.y, pos.z).wrapping_mul(self.number);
        next_double(&mut JavaRandom::new(seed)) < self.chance
    }

    /// `GeyserTicker.checkLocation`.
    fn fits(&self, pos: BlockPos, level: &LevelContext<'_>) -> bool {
        let block = level.block_data(pos);
        let ground = self.blocks.iter().any(|name| name == block.id());
        let free = |up| {
            let over = level.block_data(BlockPos::new(pos.x, pos.y.saturating_add(up), pos.z));
            is_free(over)
        };
        ground
            && block.is_full_face_sturdy(Direction::Up) == Some(true)
            && (1..=self.height).all(free)
    }

    fn blow(&self, pos: BlockPos, biome: &str) -> Vec<LevelParticle> {
        // `MathUtil.nextNonAbsDouble`.
        let side = || fastrand::f64() * 0.2 - 0.1;
        let away = || (0.01 + fastrand::f64() * 0.04) * if fastrand::bool() { 1.0 } else { -1.0 };
        let one = |jet: &Jet| {
            let instead = jet.instead.as_ref().filter(|(place, _)| place == biome);
            let name = match instead {
                Some((_, name)) => name,
                None => fastrand::choice(&jet.particles)?,
            };
            let [slow, fast] = jet.up;
            Some(LevelParticle {
                kind: kind_of(name)?,
                pos: pos.corner() + dvec3(0.5 + side(), 1.0625, 0.5 + side()),
                velocity: dvec3(away(), slow + fastrand::f64() * (fast - slow), away()),
            })
        };
        let all = self.gives.iter();
        all.flat_map(|jet| (0..jet.count).filter_map(move |_| one(jet)))
            .collect()
    }
}

fn kind_of(name: &str) -> Option<ServerParticleKind> {
    particle::by_options(name)
}

/// `GeyserTicker.canGeyserPassThrough`.
fn is_free(block: &BlockStateData) -> bool {
    block.is_full_face_sturdy(Direction::Down) != Some(true)
        && !block.id().ends_with("fire")
        && block.fluid().kind == FluidKind::Empty
}

/// `GeyserTicker.getTickDelay`.
fn delay(ticks: i32) -> i32 {
    if ticks >= 300 {
        fastrand::i32(ticks - 200..=ticks)
    } else {
        ticks
    }
}

impl Geysers {
    pub fn tick(
        &mut self,
        level: &mut LevelContext<'_>,
        dimension: &str,
        player: DVec3,
        biome_at: impl Fn(BlockPos) -> String,
    ) {
        let kinds = || KINDS.iter().filter(|kind| kind.dimension == dimension);
        if kinds().next().is_none() {
            self.0.clear();
            return;
        }
        sample_animation_blocks(
            player,
            |radius| fastrand::i32(0..radius),
            |pos| {
                for kind in kinds() {
                    let known = |g: &Geyser| g.pos == pos && std::ptr::eq(g.kind, kind);
                    if self.0.len() < MOST
                        && kind.may_be_at(pos)
                        && !self.0.iter().any(known)
                        && kind.fits(pos, level)
                    {
                        let stops = delay(kind.active);
                        self.0.push(Geyser {
                            kind,
                            pos,
                            age: 0,
                            stops,
                            again: stops + delay(kind.inactive),
                        });
                    }
                }
            },
        );
        self.0.retain_mut(|geyser| {
            let Geyser { kind, pos, .. } = *geyser;
            geyser.age += 1;
            if geyser.age >= geyser.stops {
                return geyser.age < geyser.again && pos.center().distance(player) < FAR;
            }
            if !kind.fits(pos, level) {
                geyser.stops = geyser.age;
                return true;
            }
            level.particles.extend(kind.blow(pos, &biome_at(pos)));
            if geyser.age % kind.sound.every.max(1) == 0 {
                level.sounds.push(ParticleSound {
                    event: &kind.sound.name,
                    category: SoundCategory::by_name("block") as u8,
                    pos: pos.center(),
                    volume: kind.sound.volume,
                    pitch: 0.3 + fastrand::f32() * 0.7,
                });
            }
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds() -> Vec<Kind> {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../../../modded/compat/subtle_effects.json"))
                .unwrap();
        serde_json::from_value(file["geysers"].clone()).unwrap()
    }

    #[test]
    fn a_few_blocks_have_a_geyser_and_always_the_same() {
        for kind in kinds() {
            let places = || (0..200_000).map(|i| BlockPos::new(i % 997, 40 + i % 61, i / 7));
            let found: Vec<_> = places().filter(|&pos| kind.may_be_at(pos)).collect();
            assert!((50..200).contains(&found.len()), "{}", found.len());
            assert!(found.iter().all(|&pos| kind.may_be_at(pos)));
        }
    }

    #[test]
    fn nextdouble_is_javas() {
        // `new java.util.Random(seed).nextDouble()` on the JVM.
        for (seed, java) in [
            (42, 0.727_563_680_032_868_1),
            (-987_654_321, 0.693_881_118_539_670_3),
        ] {
            assert!((next_double(&mut JavaRandom::new(seed)) - java).abs() < 1.0e-15);
        }
    }

    #[test]
    fn soul_sand_valleys_blow_soul_flames() {
        let flame = &kinds()[0].gives[0];
        let (place, name) = flame.instead.as_ref().unwrap();
        assert_eq!(place, "minecraft:soul_sand_valley");
        assert_eq!(name, "minecraft:soul_fire_flame");
    }
}
