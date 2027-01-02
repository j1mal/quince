//! Conceptual equivalent to Vanilla ClientLevel/Level.  Provides access to
//! resources other game systems need, without exposing internals of GameState
//! generally.
use glam::DVec3;
use pomme_block::BlockState;

use super::block::block_registry::BlockRegistry;
use super::block::particles::LevelParticle;
use super::block::{BlockStateData, BlockStateTable};
use super::chunk::{ChunkStore, SectionBlocks};
use crate::particle::ParticleSound;
use crate::position::{BlockPos, ChunkPos};

/// World services for a block callback; never retains a chunk snapshot.
pub struct LevelContext<'a> {
    chunks: &'a ChunkStore,
    block_state_table: BlockStateTable,
    /// Spawned by the callbacks, in order.
    pub particles: Vec<LevelParticle>,
    pub sounds: Vec<ParticleSound>,
}

impl<'a> LevelContext<'a> {
    pub(crate) fn new(chunks: &'a ChunkStore, block_state_table: BlockStateTable) -> Self {
        Self {
            chunks,
            block_state_table,
            particles: Vec::new(),
            sounds: Vec::new(),
        }
    }

    pub fn block_data(&self, pos: BlockPos) -> &'static BlockStateData {
        self.block_state_table
            .block_state_data(self.get_block_state(pos))
    }

    pub(super) fn block_state_table(&self) -> BlockStateTable {
        self.block_state_table
    }

    /// Missing chunks and positions outside the dimension height read as air.
    pub fn get_block_state(&self, pos: BlockPos) -> BlockState {
        self.chunks.get_block_state(pos.x, pos.y, pos.z)
    }

    /// The blocks in the chunk `at` with a state `wanted` asks for.
    pub(super) fn blocks_in(
        &self,
        at: ChunkPos,
        mut wanted: impl FnMut(BlockState) -> bool,
    ) -> Vec<(BlockPos, BlockState)> {
        let Some(chunk) = self.chunks.borrow_chunk(&at) else {
            return Vec::new();
        };
        let chunk = chunk.read();
        let mut found = Vec::new();
        for (section, bottom) in chunk
            .sections
            .iter()
            .zip((self.chunks.min_y()..).step_by(16))
        {
            let states = &section.states;
            if !states.maybe_has(|id| BlockState::try_from(id).is_ok_and(&mut wanted)) {
                continue;
            }
            for i in 0..16 * 16 * 16 {
                let [x, y, z] = [i & 15, i >> 8, i >> 4 & 15];
                let state = section.get_block_state(x as u32, y as u32, z as u32);
                if wanted(state) {
                    let pos = BlockPos::new(at.x * 16 + x, bottom + y, at.z * 16 + z);
                    found.push((pos, state));
                }
            }
        }
        found
    }
}

/// Owns persistent coordinate-sampling randomness for world animation.
/// Block rules, session protocol bindings and chunks remain externally owned.
pub struct LevelRuntime {
    // Preserve vanilla's distribution and draw order, not its seeded sequence.
    animation_rng: fastrand::Rng,
}

impl LevelRuntime {
    pub(crate) fn new() -> Self {
        Self {
            animation_rng: fastrand::Rng::new(),
        }
    }

    /// Vanilla `ClientLevel.animateTick`, called once per simulation tick.
    /// Returns the particles it spawned and the sounds it made.
    // TODO: vanilla gates this on `!pause && isLevelRunningNormally()`, as it
    // does the particle tick.
    pub(crate) fn animate_tick(
        &mut self,
        block_registry: &BlockRegistry,
        chunks: &ChunkStore,
        player_pos: DVec3,
    ) -> (Vec<LevelParticle>, Vec<ParticleSound>) {
        let mut level = LevelContext::new(chunks, block_registry.block_state_table());
        animate_tick_with_draw(
            block_registry,
            player_pos,
            |radius| self.animation_rng.i32(0..radius),
            &mut level,
            fastrand::Rng::new(),
        );
        (level.particles, level.sounds)
    }
}

/// Own the effect stream for this pass; all sampled callbacks borrow it.
// TODO: the creative marker particle of `doAnimateTick`. A biome's particles
// are in `air_particles`.
fn animate_tick_with_draw(
    block_registry: &BlockRegistry,
    player_pos: DVec3,
    next: impl FnMut(i32) -> i32,
    level: &mut LevelContext<'_>,
    mut random: fastrand::Rng,
) {
    sample_animation_blocks(player_pos, next, |pos| {
        block_registry.animate_tick(pos, level, &mut random);
        let tags = block_registry.tags();
        super::fluid_ticks::tick(pos, level, tags, &mut random);
        super::block::enchanting_table::tick(pos, level, tags, &mut random);
    });
}

/// Each bounded draw is in `0..radius`; preserve vanilla's radius and XYZ
/// order.
pub(super) fn sample_animation_blocks(
    player_pos: DVec3,
    mut next: impl FnMut(i32) -> i32,
    mut sample: impl FnMut(BlockPos),
) {
    let center = BlockPos::new(
        player_pos.x.floor() as i32,
        player_pos.y.floor() as i32,
        player_pos.z.floor() as i32,
    );
    for _ in 0..667 {
        for radius in [16, 32] {
            let x = center.x + next(radius) - next(radius);
            let y = center.y + next(radius) - next(radius);
            let z = center.z + next(radius) - next(radius);
            sample(BlockPos::new(x, y, z));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_follow_vanilla_draw_order() {
        let mut radii = Vec::new();
        let mut samples = Vec::new();
        sample_animation_blocks(
            DVec3::new(10.5, 64.0, -3.5),
            |radius| {
                radii.push(radius);
                radii.len() as i32 % radius
            },
            |pos| samples.push(pos),
        );
        assert_eq!(samples.len(), 667 * 2);
        // Each sample draws x, y, then z, two draws apiece, at radius 16 then
        // 32.
        assert_eq!(radii.len(), samples.len() * 6);
        for (i, sample) in radii.chunks(6).enumerate() {
            let radius = if i % 2 == 0 { 16 } else { 32 };
            assert!(
                sample.iter().all(|&r| r == radius),
                "sample {i}: {sample:?}"
            );
        }
        assert_eq!(
            samples[0],
            BlockPos::new(10 + 1 - 2, 64 + 3 - 4, -4 + 5 - 6)
        );
    }
}
