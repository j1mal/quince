//! What blocks give off by themselves, played back from the export's
//! `idle.json`: the exporter let every block's own code run and kept some of
//! the particles and sounds it made. Vanilla's blocks are in it too.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::{DVec3, dvec3};
use pomme_block::BlockState;
use serde::Deserialize;

use super::block_registry::{Block, BlockData, BlockRegistry};
use super::particles::{LevelParticle, covers_top};
use super::{BlockStateData, PropMap};
use crate::audio::SoundCategory;
use crate::particle::{self, ParticleSound, ServerParticleKind};
use crate::position::{BlockPos, ChunkPos};
use crate::world::candle_skulls;
use crate::world::level::LevelContext;

/// One thing given off, its place from the block's corner.
#[derive(Clone, Debug)]
pub enum Given {
    Particle {
        kind: ServerParticleKind,
        at: DVec3,
        velocity: DVec3,
    },
    Sound {
        event: &'static str,
        category: u8,
        at: DVec3,
        volume: f32,
        pitch: f32,
    },
}

impl Given {
    pub fn place(&self) -> DVec3 {
        match self {
            Self::Particle { at, .. } | Self::Sound { at, .. } => *at,
        }
    }

    pub fn placed(mut self, place: DVec3) -> Self {
        match &mut self {
            Self::Particle { at, .. } | Self::Sound { at, .. } => *at = place,
        }
        self
    }
}

/// A row as the export has it: a particle's options, place and speed, or a
/// sound's name, category, place, volume and pitch.
#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub enum Row {
    Particle(String, f64, f64, f64, f64, f64, f64),
    Sound(String, String, f64, f64, f64, f32, f32),
}

impl Row {
    /// Nothing for a particle nobody can draw.
    pub fn resolve(self) -> Option<Given> {
        Some(match self {
            Self::Particle(options, x, y, z, vx, vy, vz) => Given::Particle {
                kind: particle::by_options(&options)?,
                at: dvec3(x, y, z),
                velocity: dvec3(vx, vy, vz),
            },
            Self::Sound(event, category, x, y, z, volume, pitch) => Given::Sound {
                event: Box::leak(event.into_boxed_str()),
                category: SoundCategory::by_name(&category) as u8,
                at: dvec3(x, y, z),
                volume,
                pitch,
            },
        })
    }
}

#[derive(Deserialize)]
struct RawRecording {
    chance: f32,
    ticks: Vec<Vec<Row>>,
}

/// Some of the ticks something came of, and how many of all did.
struct Recording {
    chance: f32,
    ticks: Vec<Vec<Given>>,
}

/// The recordings of the states `when` fits: of the block's own tick and its
/// block entity's, with a full block below and without.
#[derive(Deserialize)]
struct States {
    when: HashMap<String, String>,
    ground: Option<usize>,
    air: Option<usize>,
    entity_ground: Option<usize>,
    entity_air: Option<usize>,
}

impl States {
    /// Whether the block's recording on the ground has the sound.
    fn sounds(&self, name: &str) -> bool {
        let recording = self.ground.and_then(|at| IDLE.recordings.get(at));
        let given = recording.iter().flat_map(|it| it.ticks.iter().flatten());
        given
            .into_iter()
            .any(|given| matches!(given, Given::Sound { event, .. } if *event == name))
    }

    fn fits(&self, props: &PropMap) -> bool {
        self.when
            .iter()
            .all(|(name, value)| props.get(name) == Some(value.as_str()))
    }
}

#[derive(Default, Deserialize)]
struct File {
    recordings: Vec<RawRecording>,
    blocks: HashMap<String, Vec<States>>,
}

#[derive(Default)]
struct Idle {
    recordings: Vec<Recording>,
    blocks: HashMap<String, Vec<States>>,
}

static IDLE: LazyLock<Idle> = LazyLock::new(|| {
    let file: File = pomme_modpack::active()
        .and_then(|pack| pack.optional_table("idle"))
        .unwrap_or_default();
    let resolve = |raw: RawRecording| Recording {
        chance: raw.chance,
        ticks: raw
            .ticks
            .into_iter()
            .map(|tick| tick.into_iter().filter_map(Row::resolve).collect())
            .collect(),
    };
    Idle {
        recordings: file.recordings.into_iter().map(resolve).collect(),
        blocks: file.blocks,
    }
});

fn states(block: &BlockStateData) -> Option<&'static States> {
    // `fluid_ticks` does these, going by what is around them.
    if matches!(block.id(), "water" | "lava") {
        return None;
    }
    let rows = IDLE.blocks.get(block.id())?;
    rows.iter().find(|row| row.fits(&block.properties))
}

/// Adds what recording `number` gives off on one tick to the level's.
fn play(number: usize, pos: BlockPos, level: &mut LevelContext<'_>, random: &mut fastrand::Rng) {
    let Some(recording) = IDLE.recordings.get(number) else {
        return;
    };
    if random.f32() >= recording.chance {
        return;
    }
    let corner = dvec3(pos.x.into(), pos.y.into(), pos.z.into());
    let state = level.get_block_state(pos);
    for given in random.choice(&recording.ticks).into_iter().flatten() {
        match given {
            Given::Particle { kind, at, velocity } => level.particles.push(LevelParticle {
                kind: particle::block_colors::of_block(*kind, state),
                pos: corner + *at,
                velocity: *velocity,
            }),
            Given::Sound {
                event,
                category,
                at,
                volume,
                pitch,
            } => level.sounds.push(ParticleSound {
                event,
                category: *category,
                pos: corner + *at,
                volume: *volume,
                pitch: *pitch,
            }),
        }
    }
}

fn on_ground(pos: BlockPos, level: &LevelContext<'_>) -> bool {
    let below = level.block_data(BlockPos::new(pos.x, pos.y - 1, pos.z));
    !below.is_air() && covers_top(below)
}

/// The block `name` if the export has seen it give something off.
pub(super) fn animated(name: &str, block_data: BlockData) -> Option<Box<dyn Block>> {
    if candle_skulls::is_candle_skull(name) {
        return Some(Box::new(CandleSkullBlock { block_data }));
    }
    IDLE.blocks
        .contains_key(name)
        .then(|| Box::new(IdleBlock { block_data }) as Box<dyn Block>)
}

/// `AbstractCandleSkullBlock`: a candle's own, on the skull.
struct CandleSkullBlock {
    block_data: BlockData,
}

impl Block for CandleSkullBlock {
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
        let block = level.block_data(pos);
        let blocks = level.block_state_table();
        let Some(candle) = candle_skulls::plain_candle(blocks, block) else {
            return;
        };
        let Some(recording) = states(blocks.block_state_data(candle)).and_then(|s| s.ground) else {
            return;
        };
        let (particles, sounds) = (level.particles.len(), level.sounds.len());
        play(recording, pos, level, random);
        let corner = dvec3(pos.x.into(), pos.y.into(), pos.z.into());
        let place = candle_skulls::flames(block).as_dmat4();
        let moved = |at: DVec3| corner + place.transform_point3(at - corner);
        for particle in &mut level.particles[particles..] {
            particle.pos = moved(particle.pos);
        }
        for sound in &mut level.sounds[sounds..] {
            sound.pos = moved(sound.pos);
        }
    }
}

struct IdleBlock {
    block_data: BlockData,
}

impl Block for IdleBlock {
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
        let block = level.block_data(pos);
        let states = states(block);
        let recorded = |sound: &str| states.is_some_and(|states| states.sounds(sound));
        super::rare_sounds::play(block.id(), pos, recorded, level, random);
        let Some(states) = states else {
            return;
        };
        let recording = if states.ground == states.air || on_ground(pos, level) {
            states.ground
        } else {
            states.air
        };
        if let Some(recording) = recording {
            play(recording, pos, level, random);
        }
    }
}

/// How far around the player block entities are looked for, in chunks. The
/// game runs those of every loaded chunk.
const FAR: i32 = 16;
/// The chunks around the player that are looked through more often.
const NEAR: i32 = 2;
/// How many of the chunks up to `FAR` are looked through each tick, besides
/// one of the near.
const CHUNKS: usize = 11;
/// The most block entities that run.
const MOST: usize = 4096;

/// The blocks around the player whose block entity gives something off. They
/// are found by their state, a few chunks a tick, as the server doesn't send
/// every block entity.
#[derive(Default)]
pub struct Entities {
    /// Whether a state's block entity does, by the state's id; `None` until
    /// asked.
    known: Vec<Option<bool>>,
    found: Vec<(BlockPos, BlockState)>,
    /// Which of the near and of all chunks is next.
    next: [usize; 2],
}

impl Entities {
    pub fn tick(
        &mut self,
        registry: &BlockRegistry,
        around: DVec3,
        level: &mut LevelContext<'_>,
        random: &mut fastrand::Rng,
    ) {
        if IDLE.blocks.is_empty() {
            return;
        }
        let center = ChunkPos::containing(BlockPos::containing(around));
        self.found.retain(|(pos, _)| {
            let at = ChunkPos::containing(*pos);
            at.x.abs_diff(center.x).max(at.z.abs_diff(center.z)) <= FAR as u32
        });
        self.look(registry, center, level, 0, NEAR);
        for _ in 0..CHUNKS {
            self.look(registry, center, level, 1, FAR);
        }
        self.found.retain(|&(pos, state)| {
            let there = level.get_block_state(pos) == state;
            if there && let Some(states) = states(level.block_data(pos)) {
                let recording = if on_ground(pos, level) {
                    states.entity_ground
                } else {
                    states.entity_air
                };
                if let Some(recording) = recording {
                    play(recording, pos, level, random);
                }
            }
            there
        });
    }

    /// Looks through the next chunk of those up to `reach` from `center`.
    fn look(
        &mut self,
        registry: &BlockRegistry,
        center: ChunkPos,
        level: &LevelContext<'_>,
        round: usize,
        reach: i32,
    ) {
        let side = 2 * reach as usize + 1;
        let next = (self.next[round] + 1) % (side * side);
        self.next[round] = next;
        let [x, z] = [next % side, next / side].map(|i| i as i32 - reach);
        let at = ChunkPos::new(center.x + x, center.z + z);
        self.found
            .retain(|(pos, _)| ChunkPos::containing(*pos) != at);
        let giving = level.blocks_in(at, |state| self.gives(registry, state));
        let room = MOST.saturating_sub(self.found.len());
        self.found.extend(giving.into_iter().take(room));
    }

    fn gives(&mut self, registry: &BlockRegistry, state: BlockState) -> bool {
        let id = u32::from(state) as usize;
        if self.known.len() <= id {
            self.known.resize(id + 1, None);
        }
        *self.known[id].get_or_insert_with(|| {
            states(registry.block_state_data(state))
                .is_some_and(|s| s.entity_ground.is_some() || s.entity_air.is_some())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_particles_or_sounds() {
        let rows: Vec<Row> = serde_json::from_str(
            r#"[["minecraft:flame",0.5,0.7,0.5,0,0,0],
                ["minecraft:block.furnace.fire_crackle","block",0.5,0,0.5,1,1.2]]"#,
        )
        .unwrap();
        let given: Vec<Given> = rows.into_iter().filter_map(Row::resolve).collect();
        assert!(matches!(
            given[0],
            Given::Particle {
                kind: ServerParticleKind::Flame,
                ..
            }
        ));
        assert!(matches!(given[1], Given::Sound { pitch: 1.2, .. }));
    }

    #[test]
    fn states_fit_by_the_properties_that_matter() {
        let lit: States =
            serde_json::from_str(r#"{"when": {"lit": "true"}, "ground": 1, "air": 1}"#).unwrap();
        let props = |lit| PropMap::from_pairs(vec![("lit", lit), ("facing", "north")]);
        assert!(lit.fits(&props("true")));
        assert!(!lit.fits(&props("false")));
        assert_eq!(lit.entity_air, None);
    }
}
