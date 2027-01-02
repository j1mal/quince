//! What a fluid does in `ClientLevel.doAnimateTick` beside its block: water's
//! murmur and motes, the drops under a wet or hot ceiling, and the sparks over
//! lava that `lava_sparks` in `modded/compat/<mod>.json` has.

use std::sync::LazyLock;

use glam::{DVec3, dvec3};
use serde::Deserialize;

use super::block::model::Direction;
use super::block::particles::LevelParticle;
use super::block::{BlockStateData, BlockTags, FluidKind};
use super::level::LevelContext;
use crate::audio::SoundCategory;
use crate::particle::{self, ParticleSound};
use crate::physics::block_shape::{CollisionContext, collision_shape};
use crate::position::BlockPos;
use crate::renderer::chunk::block_lighter::is_solid_render;

/// Subtle Effects' sparks over lava.
#[derive(Deserialize)]
struct Sparks {
    /// Any of these.
    particles: Vec<String>,
    /// How many over lava in the middle of more, and how many at its edge.
    inside: u32,
    edge: u32,
}

static SPARKS: LazyLock<Option<Sparks>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("lava_sparks"));

const SIDES: [(Direction, i32, i32); 4] = [
    (Direction::North, 0, -1),
    (Direction::South, 0, 1),
    (Direction::West, -1, 0),
    (Direction::East, 1, 0),
];

fn at(pos: BlockPos, x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos::new(
        pos.x.saturating_add(x),
        pos.y.saturating_add(y),
        pos.z.saturating_add(z),
    )
}

fn give(level: &mut LevelContext<'_>, name: &str, pos: DVec3, velocity: DVec3) {
    let kind = particle::by_options(name);
    level.particles.extend(kind.map(|kind| LevelParticle {
        kind,
        pos,
        velocity,
    }));
}

pub(super) fn tick(
    pos: BlockPos,
    level: &mut LevelContext<'_>,
    tags: &BlockTags,
    random: &mut fastrand::Rng,
) {
    let block = level.block_data(pos);
    let fluid = block.fluid();
    let drop = match fluid.kind {
        // `Fluid.getDripParticle`: nothing unless the mod has its own.
        FluidKind::Empty | FluidKind::Modded(_) => return,
        FluidKind::Water => {
            murmur(pos, fluid.falling, fluid.amount < 8, level, random);
            "minecraft:dripping_water"
        }
        FluidKind::Lava => {
            if let Some(sparks) = &*SPARKS {
                glow(sparks, pos, level, random);
            }
            "minecraft:dripping_lava"
        }
    };
    if random.u32(..10) == 0
        && let Some(y) = drop_height(pos, block, level, tags)
    {
        let place = pos.corner() + dvec3(random.f64(), y, random.f64());
        give(level, drop, place, DVec3::ZERO);
    }
}

/// `WaterFluid.animateTick`.
fn murmur(
    pos: BlockPos,
    falling: bool,
    flowing: bool,
    level: &mut LevelContext<'_>,
    random: &mut fastrand::Rng,
) {
    if flowing && !falling {
        if random.u32(..64) == 0 {
            level.sounds.push(ParticleSound {
                event: "minecraft:block.water.ambient",
                category: SoundCategory::by_name("block") as u8,
                pos: pos.center(),
                volume: random.f32() * 0.25 + 0.75,
                pitch: random.f32() + 0.5,
            });
        }
    } else if random.u32(..10) == 0 {
        let place = pos.corner() + dvec3(random.f64(), random.f64(), random.f64());
        give(level, "minecraft:underwater", place, DVec3::ZERO);
    }
}

/// `ClientLevel.trySpawnDripParticles`: how far over `pos` a drop hangs under
/// the block there, if one can.
fn drop_height(
    pos: BlockPos,
    block: &BlockStateData,
    level: &LevelContext<'_>,
    tags: &BlockTags,
) -> Option<f64> {
    let below = level.block_data(at(pos, 0, -1, 0));
    if below.fluid().kind != FluidKind::Empty {
        return None;
    }
    let (bottom, top) = heights(below);
    if top < 1.0 {
        let sturdy = block.is_full_face_sturdy(Direction::Down) == Some(true);
        return sturdy.then_some(-0.05);
    }
    if tags.contains("minecraft:impermeable", below.id()) {
        return None;
    }
    if bottom > 0.0 {
        return Some(-1.0 + bottom - 0.05);
    }
    let under = level.block_data(at(pos, 0, -2, 0));
    (heights(under).1 < 1.0 && under.fluid().kind == FluidKind::Empty).then_some(-1.05)
}

/// The lowest and highest of a block's collision shape, as `VoxelShape.min`
/// and `max` have them for an empty one.
fn heights(block: &BlockStateData) -> (f64, f64) {
    match collision_shape(block, 0, &CollisionContext::EMPTY) {
        None => (0.0, 1.0),
        Some(boxes) => boxes
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), b| {
                (low.min(b[1]), high.max(b[4]))
            }),
    }
}

/// Subtle Effects' `LavaFluidMixin`.
fn glow(sparks: &Sparks, pos: BlockPos, level: &mut LevelContext<'_>, random: &mut fastrand::Rng) {
    let Some(options) = random.choice(&sparks.particles) else {
        return;
    };
    let mut off = |reach: f64| (random.f64() * 2.0 - 1.0) * reach;
    let mut drift = || dvec3(off(0.1), off(0.07), off(0.1));
    let covered = |level: &LevelContext<'_>, pos| {
        let block = level.block_data(pos);
        is_solid_render(block) || block.fluid().kind != FluidKind::Empty
    };
    if level.block_data(pos).fluid().falling {
        for (_, x, z) in SIDES {
            if covered(level, at(pos, x, 0, z)) {
                continue;
            }
            // `spawnParticlesOnSide`, a sixteenth inside the face.
            let along = |step: i32| match step {
                0 => fastrand::f64(),
                step => 0.5 + (0.5 - 0.0625) * f64::from(step),
            };
            let place = pos.corner() + dvec3(along(x), fastrand::f64(), along(z));
            give(level, options, place, drift());
        }
        return;
    }
    let lava = |pos| {
        let block = level.block_data(pos);
        block.fluid().kind == FluidKind::Lava && !is_solid_render(block)
    };
    if lava(pos) && covered(level, at(pos, 0, 1, 0)) {
        return;
    }
    let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z)));
    let is_edge = |(x, z): (i32, i32)| !lava(at(pos, x, 0, z)) || covered(level, at(pos, x, 1, z));
    let count = if around.clone().any(is_edge) {
        sparks.edge
    } else {
        sparks.inside
    };
    for _ in 0..count {
        let side = || 0.5 + fastrand::f64() * 0.5 * if fastrand::bool() { 1.0 } else { -1.0 };
        let up = 0.75 + fastrand::f64() * f64::from(fastrand::i32(0..3));
        let velocity = drift();
        let place = pos.corner() + dvec3(side(), up, side());
        give(
            level,
            options,
            place,
            dvec3(velocity.x, velocity.y.abs(), velocity.z),
        );
    }
}
