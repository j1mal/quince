//! What a 1.20.1 biome has drifting in its air: ash, spores, fireflies. Its
//! `effects` say which particle and how often (`AmbientParticleSettings`), and
//! Subtle Effects adds some, as `air_particles` in `modded/compat/<mod>.json`.

use std::sync::LazyLock;

use glam::{DVec3, dvec3};
use serde::Deserialize;
use simdnbt::owned::NbtCompound;

use super::block::particles::LevelParticle;
use super::block::{BlockStateTable, FluidKind};
use super::chunk::{ChunkStore, HeightmapKind};
use super::level::sample_animation_blocks;
use crate::particle::{self, ServerParticleKind};
use crate::physics::block_shape::is_collision_shape_full_block;
use crate::position::BlockPos;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Air {
    kind: ServerParticleKind,
    /// Of every block of air looked at.
    probability: f32,
    /// Only in dry weather and light, up to so many blocks over the ground.
    highest: Option<i32>,
}

/// `BiomeEffectsManager.Options`, with the pack's settings.
#[derive(Deserialize)]
struct Added {
    particle: String,
    biomes: Vec<String>,
    probability: f32,
    highest: i32,
}

static ADDED: LazyLock<Vec<Added>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("air_particles").unwrap_or_default());

/// Every biome's by its id.
#[derive(Default)]
pub struct BiomeAir {
    biomes: Vec<Vec<Air>>,
    /// The highest probability of anything in any of them.
    most: f32,
}

/// The particle's name and its probability.
fn settings(biome: &NbtCompound) -> Option<(String, f32)> {
    let particle = biome.compound("effects")?.compound("particle")?;
    let options = particle.compound("options")?;
    // One with options of its own would look wrong without them.
    if options.iter().count() > 1 {
        return None;
    }
    let name = options.string("type")?.to_string();
    Some((name, particle.float("probability")?))
}

impl BiomeAir {
    /// From each biome's name and description.
    pub fn read<'a>(biomes: impl Iterator<Item = (String, &'a NbtCompound)>) -> Self {
        if pomme_modpack::active().is_none() {
            return Self::default();
        }
        let air = |name: &str, probability, highest| {
            Some(Air {
                kind: particle::by_options(name)?,
                probability,
                highest,
            })
        };
        let all = |(name, biome): (String, &NbtCompound)| {
            let own = settings(biome).and_then(|(kind, often)| air(&kind, often, None));
            let added = ADDED.iter().filter(|added| added.biomes.contains(&name));
            let added = added.filter_map(|a| air(&a.particle, a.probability, Some(a.highest)));
            own.into_iter().chain(added).collect()
        };
        Self::of(biomes.map(all).collect())
    }

    fn of(biomes: Vec<Vec<Air>>) -> Self {
        let any = |airs: &Vec<Air>| airs.iter().map(|air| air.probability).sum();
        let most = biomes.iter().map(any).fold(0.0, f32::max);
        Self { biomes, most }
    }

    /// The share of `ClientLevel.doAnimateTick` that is the biome's.
    pub fn tick(
        &self,
        chunks: &ChunkStore,
        blocks: BlockStateTable,
        player: DVec3,
        raining: bool,
        random: &mut fastrand::Rng,
    ) -> Vec<LevelParticle> {
        let mut given = Vec::new();
        if self.most <= 0.0 {
            return given;
        }
        let mut places = random.fork();
        sample_animation_blocks(
            player,
            |radius| places.i32(0..radius),
            |pos| {
                let mut chance = random.f32();
                // Most of them are over with this, before any look at the
                // world.
                if chance > self.most {
                    return;
                }
                let biome = chunks.biome_id(pos.x, pos.y, pos.z);
                // One of them at most, as they are all seldom.
                let airs = self.biomes.get(biome as usize).into_iter().flatten();
                let Some(air) = airs.into_iter().find(|air| {
                    chance -= air.probability;
                    chance <= 0.0
                }) else {
                    return;
                };
                let state = chunks.get_block_state(pos.x, pos.y, pos.z);
                let block = blocks.block_state_data(state);
                if is_collision_shape_full_block(block) {
                    return;
                }
                if let Some(highest) = air.highest
                    && (block.fluid().kind != FluidKind::Empty
                        || !is_open(chunks, pos, biome, raining, highest))
                {
                    return;
                }
                given.push(LevelParticle {
                    kind: air.kind,
                    pos: pos.corner() + dvec3(random.f64(), random.f64(), random.f64()),
                    velocity: DVec3::ZERO,
                });
            },
        );
        given
    }
}

/// Where `BiomeEffectsManager.tick` lets one be: in dry weather up to `highest`
/// over the ground or in the light below it, and anywhere in a cave's biome.
fn is_open(chunks: &ChunkStore, pos: BlockPos, biome: u32, raining: bool, highest: i32) -> bool {
    let ground = chunks.heightmap_y(HeightmapKind::MotionBlocking, pos.x, pos.z);
    if pos.y >= ground {
        return !raining && pos.y <= ground.saturating_add(highest);
    }
    chunks.biome_id(pos.x, ground, pos.z) != biome
        || !raining && chunks.get_sky_light(pos.x, pos.y, pos.z) >= 7
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    fn compound(rows: Vec<(&str, NbtTag)>) -> NbtCompound {
        let mut compound = NbtCompound::new();
        for (key, value) in rows {
            compound.insert(key, value);
        }
        compound
    }

    fn biome(options: NbtCompound) -> NbtCompound {
        let particle = compound(vec![
            ("options", NbtTag::Compound(options)),
            ("probability", NbtTag::Float(0.25)),
        ]);
        let effects = compound(vec![("particle", NbtTag::Compound(particle))]);
        compound(vec![("effects", NbtTag::Compound(effects))])
    }

    #[test]
    fn a_biome_says_what_is_in_its_air() {
        let ash = || ("type", NbtTag::String("minecraft:ash".into()));
        let read = settings(&biome(compound(vec![ash()])));
        assert_eq!(read, Some(("minecraft:ash".to_owned(), 0.25)));
        let more = compound(vec![ash(), ("scale", NbtTag::Float(1.0))]);
        assert_eq!(settings(&biome(more)), None);
        assert_eq!(settings(&NbtCompound::new()), None);
    }

    #[test]
    fn as_many_drift_as_the_biome_says() {
        let air = |probability| {
            BiomeAir::of(vec![vec![Air {
                kind: ServerParticleKind::Smoke,
                probability,
                highest: None,
            }]])
        };
        let chunks = ChunkStore::new(2);
        let count = |air: BiomeAir| {
            let mut random = fastrand::Rng::with_seed(1);
            let table = BlockStateTable::native();
            let at = DVec3::Y * 80.0;
            air.tick(&chunks, table, at, false, &mut random).len()
        };
        assert_eq!(count(air(0.0)), 0);
        assert_eq!(count(air(1.0)), 667 * 2);
        let some = count(air(0.1));
        assert!((90..180).contains(&some), "{some}");
    }
}
