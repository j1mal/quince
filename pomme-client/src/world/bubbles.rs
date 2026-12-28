//! A bubble block (`BubbleBlockTileRenderer`): Supplementaries'. Its corners
//! wobble and its colours run around it. `bubbles` in
//! `modded/compat/<mod>.json` says which blocks they are.

use std::sync::{LazyLock, RwLock};

use glam::{Vec3, vec3};
use pomme_registry::builtin::BlockEntityKind;
use serde::Deserialize;

use super::cauldrons;
use crate::position::BlockPos;
use crate::resources::managers::ResourceManager;

pub const VIEW_DISTANCE: f64 = 64.0;
/// The ticks after which one has the size it had.
const PERIOD: i64 = 100;
/// The ticks in which a new one gets as large as it will.
const GROWING: i64 = 40;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bubbles {
    blocks: Vec<String>,
    texture: String,
    /// A strip of the colours it goes through.
    colors: String,
    /// The mod's own settings, as it comes.
    wobble: f32,
    grow_speed: f32,
}

static BUBBLES: LazyLock<Option<Bubbles>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        bubbles: Option<Bubbles>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return None;
    }
    let read = |json| serde_json::from_str::<File>(json).ok()?.bubbles;
    crate::compat::FILES.iter().find_map(|(_, json)| read(json))
});

static COLORS: RwLock<Vec<[u8; 3]>> = RwLock::new(Vec::new());

/// Reads the colours from the mod's strip.
pub fn read_colors(resources: &dyn ResourceManager) {
    let strip = BUBBLES.as_ref().map(|bubbles| bubbles.colors.as_str());
    let colors = strip.and_then(|strip| super::globes::read_strip(resources, strip));
    if let Ok(mut all) = COLORS.write() {
        *all = colors.unwrap_or_default();
    }
}

/// The image of a bubble, for the blocks atlas.
pub fn atlas_sprites<'a>() -> impl Iterator<Item = &'a str> {
    let named = |bubbles: &'static Bubbles| -> &'a str { cauldrons::atlas_name(&bubbles.texture) };
    BUBBLES.iter().map(named)
}

/// The entity of the block `name`, if it is a bubble: the server sends no data
/// for one that is placed.
pub fn entity_of(name: &str) -> Option<BlockEntityKind> {
    let bubbles = BUBBLES.as_ref()?;
    let known = bubbles.blocks.iter().any(|block| block == name);
    known.then(|| name.parse().ok()).flatten()
}

/// One side: its corners in the block, on the image and their colours.
pub type Side = [(Vec3, [f32; 2], [u8; 3]); 4];

/// The image and the sides of the bubble `block`, if it is one, `ticks` after
/// it came.
pub fn bubble(
    block: &str,
    pos: BlockPos,
    (time, partial): (i64, f32),
    ticks: i64,
) -> Option<(&'static str, [Side; 6])> {
    let bubbles = BUBBLES.as_ref()?;
    if !bubbles.blocks.iter().any(|name| name == block) {
        return None;
    }
    let of_place = i64::from(pos.x) * 7 + i64::from(pos.y) * 9 + i64::from(pos.z) * 13;
    let age = (time.wrapping_add(of_place).rem_euclid(PERIOD) as f32 + partial) / PERIOD as f32;
    let colors = COLORS.read().ok()?;
    let scale = grown(bubbles.grow_speed, ticks, partial);
    let wobble = bubbles.wobble / 10.0;
    // Each corner, the part of the colours it is ahead by and that of its
    // wobble.
    let corners = [
        (vec3(-1.0, 1.0, 1.0), 0.35, 0.75),
        (vec3(1.0, 1.0, 1.0), 0.55, 0.5),
        (vec3(1.0, 1.0, -1.0), 0.15, 0.25),
        (vec3(-1.0, 1.0, -1.0), 0.0, 0.0),
        (vec3(-1.0, -1.0, -1.0), 0.45, 0.5),
        (vec3(1.0, -1.0, -1.0), 0.85, 0.75),
        (vec3(1.0, -1.0, 1.0), 1.0, 0.0),
        (vec3(-1.0, -1.0, 1.0), 0.65, 0.25),
    ]
    .map(|(corner, ahead, phase)| {
        let out = 0.5 - wobble + wobble * (std::f32::consts::TAU * (age + phase)).cos();
        let at = Vec3::splat(0.5) + corner * out * scale;
        (at, color(&colors, age + ahead))
    });
    let sides = [
        [0, 1, 2, 3],
        [4, 5, 6, 7],
        [5, 4, 3, 2],
        [4, 7, 0, 3],
        [7, 6, 1, 0],
        [6, 5, 2, 1],
    ];
    let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let sides = sides.map(|side: [usize; 4]| {
        std::array::from_fn(|at| {
            let (corner, color) = corners[side[at]];
            (corner, uvs[at], color)
        })
    });
    Some((cauldrons::atlas_name(&bubbles.texture), sides))
}

/// `BubbleBlockTile`'s size, which starts at a tenth.
fn grown(speed: f32, ticks: i64, partial: f32) -> f32 {
    if !(0..GROWING).contains(&ticks) {
        return 1.0;
    }
    let (mut before, mut size) = (0.1, 0.1);
    for _ in 0..ticks {
        before = size;
        size = (size + 0.001 + (1.0 - size) * speed).min(1.0);
    }
    before + (size - before) * partial
}

/// `ColorHelper.getBubbleColor`.
fn color(colors: &[[u8; 3]], age: f32) -> [u8; 3] {
    if colors.is_empty() {
        return [255; 3];
    }
    let at = age.rem_euclid(1.0) * colors.len() as f32;
    let index = at as usize % colors.len();
    let next = colors[(index + 1) % colors.len()];
    let between = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * at.fract()) as u8;
    std::array::from_fn(|part| between(colors[index][part], next[part]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bubble_stays_in_its_block_and_grows() {
        let at = |ticks| {
            let (_, sides) = bubble(
                "supplementaries:bubble_block",
                BlockPos::new(-3, 9, 4),
                (i64::MAX, 0.5),
                ticks,
            )
            .unwrap();
            sides
                .into_iter()
                .flatten()
                .map(|(at, ..)| at.max_element())
                .fold(0.0, f32::max)
        };
        assert!(at(0) < at(3) && at(3) < at(100));
        assert!((0.95..=1.0).contains(&at(100)));
        assert!(bubble("minecraft:stone", BlockPos::new(0, 0, 0), (0, 0.0), 0).is_none());
    }

    #[test]
    fn colours_run_into_each_other() {
        let strip = [[0, 0, 0], [100, 200, 50]];
        assert_eq!(color(&strip, 0.25), [50, 100, 25]);
        assert_eq!(color(&strip, 1.0), [0, 0, 0]);
        assert_eq!(color(&[], 0.3), [255; 3]);
    }
}
