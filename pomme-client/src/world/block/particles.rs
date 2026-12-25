//! Mods' blocks that give off particles by themselves, as
//! `modded/compat` describes them.

use glam::{DVec3, dvec3};
use pomme_block::BlockState;

use super::BlockStateData;
use super::block_registry::{Block, BlockData};
use crate::particle::{self, Emission, ServerParticleKind};
use crate::physics::block_shape::{CollisionContext, collision_shape};
use crate::position::BlockPos;
use crate::world::level::LevelContext;

/// A particle a block spawns, for the level to add.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelParticle {
    pub kind: ServerParticleKind,
    pub pos: DVec3,
    pub velocity: DVec3,
}

/// The block `name` if it animates by itself.
pub(super) fn animated(name: &str, block_data: BlockData) -> Option<Box<dyn Block>> {
    if let Some(recorded) = super::idle::animated(name, block_data) {
        return Some(recorded);
    }
    let emissions = resolve(&particle::of_block(name)?.animate);
    (!emissions.is_empty()).then(|| {
        Box::new(EmittingBlock {
            block_data,
            emissions,
        }) as Box<dyn Block>
    })
}

struct EmittingBlock {
    block_data: BlockData,
    emissions: Vec<(ServerParticleKind, &'static Emission)>,
}

/// The emissions of particles this version has.
fn resolve(emissions: &'static [Emission]) -> Vec<(ServerParticleKind, &'static Emission)> {
    let kind = |emission: &'static Emission| particle::by_name(&emission.particle);
    let emissions = emissions.iter();
    emissions.filter_map(|e| Some((kind(e)?, e))).collect()
}

impl Block for EmittingBlock {
    fn block_data(&self) -> &BlockData {
        &self.block_data
    }

    fn animate_tick(
        &self,
        _state: BlockState,
        pos: BlockPos,
        level: &mut LevelContext<'_>,
        random: &mut fastrand::Rng,
    ) {
        for (kind, emission) in &self.emissions {
            if random.u32(..emission.chance.max(1)) != 0 {
                continue;
            }
            if emission.open_above && !level.block_data(offset(pos, 1)).is_air() {
                continue;
            }
            if emission.below && covers_top(level.block_data(offset(pos, -1))) {
                continue;
            }
            level.particles.extend(emit(*kind, emission, pos, random));
        }
    }
}

fn offset(pos: BlockPos, dy: i32) -> BlockPos {
    BlockPos::new(pos.x, pos.y + dy, pos.z)
}

/// The particles of one `emission` from the block at `pos`.
fn emit(
    kind: ServerParticleKind,
    emission: &Emission,
    pos: BlockPos,
    random: &mut fastrand::Rng,
) -> Vec<LevelParticle> {
    let corner = dvec3(pos.x.into(), pos.y.into(), pos.z.into());
    let mut one = || {
        let at = if emission.below {
            dvec3(random.f64(), -0.05, random.f64())
        } else {
            let mut off = || random.f64() - random.f64();
            DVec3::from(emission.center) + dvec3(off(), off(), off()) * DVec3::from(emission.spread)
        };
        LevelParticle {
            kind,
            pos: corner + at,
            velocity: emission.velocity.into(),
        }
    };
    (0..emission.count).map(|_| one()).collect()
}

/// What the block `name` gives off when a survival player starts breaking it
/// at `pos` (`Block.attack`).
pub fn on_attack(name: &str, pos: BlockPos) -> Vec<LevelParticle> {
    particle::of_block(name).map_or_else(Vec::new, |block| all(&block.attack, pos))
}

/// What the block `name` gives off when the player walks into it
/// (`Block.entityInside`).
pub fn on_touch(name: &str, pos: BlockPos) -> Vec<LevelParticle> {
    particle::of_block(name).map_or_else(Vec::new, |block| all(&block.touch, pos))
}

fn all(emissions: &'static [Emission], pos: BlockPos) -> Vec<LevelParticle> {
    let mut random = fastrand::Rng::new();
    let resolved = resolve(emissions).into_iter();
    resolved
        .flat_map(|(kind, emission)| emit(kind, emission, pos, &mut random))
        .collect()
}

/// `Block.isFaceFull(collisionShape, UP)`.
pub(super) fn covers_top(block: &BlockStateData) -> bool {
    let Some(boxes) = collision_shape(block, 0, &CollisionContext::EMPTY) else {
        return true;
    };
    // The face is a grid of the sixteenths every vanilla shape is on.
    let covered = |x: f32, z: f32| {
        boxes.iter().any(|b| {
            let [min_x, _, min_z, max_x, max_y, max_z] = b.map(|v| v as f32);
            max_y >= 1.0 && (min_x..max_x).contains(&x) && (min_z..max_z).contains(&z)
        })
    };
    let centres = || (0..16).map(|i| (i as f32 + 0.5) / 16.0);
    centres().all(|x| centres().all(|z| covered(x, z)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::BlockStateTable;

    fn block(name: &str) -> &'static BlockStateData {
        let table = BlockStateTable::native();
        let state = table.first_state_of(name).unwrap();
        table.block_state_data(state)
    }

    #[test]
    fn only_a_full_top_stops_what_falls_from_above() {
        assert!(covers_top(block("stone")) && covers_top(block("oak_leaves")));
        assert!(!covers_top(block("torch")) && !covers_top(block("oak_fence")));
        assert!(!covers_top(
            BlockStateTable::native().block_state_data(BlockState::AIR)
        ));
    }

    fn emission(json: &str) -> Emission {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn particles_start_around_the_centre_or_under_the_block() {
        let mut random = fastrand::Rng::with_seed(7);
        let pos = BlockPos::new(-3, 64, 10);
        let around = emission(
            r#"{"particle":"smoke","count":50,"center":[0.5,0.25,0.5],"spread":[0.125,0,0.125]}"#,
        );
        let spawned = emit(ServerParticleKind::Smoke, &around, pos, &mut random);
        assert_eq!(spawned.len(), 50);
        for p in &spawned {
            assert_eq!(p.pos.y, 64.25);
            assert!((p.pos.x + 2.5).abs() < 0.125 && (p.pos.z - 10.5).abs() < 0.125);
        }
        let below = emission(r#"{"particle":"smoke","below":true}"#);
        let [p] = emit(ServerParticleKind::Smoke, &below, pos, &mut random)[..] else {
            panic!();
        };
        assert_eq!(p.pos.y, 63.95);
        assert!((-3.0..-2.0).contains(&p.pos.x) && (10.0..11.0).contains(&p.pos.z));
    }
}
