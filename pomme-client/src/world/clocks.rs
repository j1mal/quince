//! The hands of a clock block (`ClockBlockTileRenderer`): Supplementaries'.
//! The block's model is the clock without them. `clocks` in
//! `modded/compat/<mod>.json` says which blocks they are.

use std::sync::LazyLock;

use glam::{Mat4, Vec3, vec3};
use pomme_registry::builtin::BlockEntityKind;
use serde::Deserialize;

use super::bell::{Face, cube};
use super::block::BlockStateData;
use super::shown_items::y_rot;

pub const VIEW_DISTANCE: f64 = 64.0;
/// The size of the hands' texture.
const SHEET: [f32; 2] = [16.0, 16.0];
const DAY: i64 = 24000;

#[derive(Deserialize)]
struct Clocks {
    blocks: Vec<String>,
    texture: String,
}

static CLOCKS: LazyLock<Vec<Clocks>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        clocks: Option<Clocks>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return Vec::new();
    }
    crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok()?.clocks)
        .collect()
});

/// Every texture hands may show, for them to load.
pub fn textures() -> impl Iterator<Item = &'static str> {
    CLOCKS.iter().map(|clocks| clocks.texture.as_str())
}

/// The entity of the block `name`, if it is a clock: the server sends no data
/// for one that is placed.
pub fn entity_of(name: &str) -> Option<BlockEntityKind> {
    of(name).and_then(|_| name.parse().ok())
}

fn of(block: &str) -> Option<&'static Clocks> {
    let named = |clocks: &&Clocks| clocks.blocks.iter().any(|name| name == block);
    CLOCKS.iter().find(named)
}

/// What the hands show.
#[derive(Clone, Copy)]
pub enum Time {
    /// The time of day.
    Day(i64),
    /// None, as in the Nether, where they spin about; this is the game's time.
    Lost(i64, f32),
}

impl Time {
    /// In `dimension`, at a time of day and of the game. The mod asks whether
    /// the dimension is `natural`.
    pub fn of(dimension: &str, day: i64, (game, partial): (i64, f32)) -> Self {
        match dimension {
            "minecraft:the_nether" | "minecraft:the_end" => Self::Lost(game, partial),
            _ => Self::Day(day),
        }
    }
}

/// The texture and the faces of the hands on `block`, from its corner.
pub fn hands(block: &BlockStateData, time: Time) -> Option<(&'static str, Vec<Face>)> {
    let clocks = of(block.id())?;
    let property = |name| block.properties().get(name);
    let (hour, minute) = angles(time);
    let front = 180.0 - y_rot(property("facing"));
    let back = (property("two_faced") == Some("true")).then_some(front + 180.0);
    let faces = [Some(front), back].into_iter().flatten().flat_map(|side| {
        let hand = move |turn: f32, u, long, depth: f32| {
            let pose = Mat4::from_translation(Vec3::splat(0.5))
                * Mat4::from_rotation_y(side.to_radians())
                * Mat4::from_scale(vec3(-1.0, -1.0, 1.0))
                * Mat4::from_rotation_z(turn.to_radians())
                * Mat4::from_translation(vec3(0.0, 0.0, -depth))
                * Mat4::from_scale(Vec3::splat(1.0 / 16.0));
            let faces = cube(SHEET, [u, 0.0], vec3(-0.5, 0.0, 0.0), [1.0, long, 0.0]);
            faces.into_iter().map(move |face| Face {
                corners: face.corners.map(|(at, uv)| (pose.transform_point3(at), uv)),
                normal: pose.transform_vector3(face.normal),
            })
        };
        hand(hour, 0.0, 5.0, 23.0 / 48.0).chain(hand(minute, 2.0, 6.0, 22.0 / 48.0))
    });
    Some((&clocks.texture, faces.collect()))
}

/// How far the hour's and the minute's hand are turned, in degrees from down.
fn angles(time: Time) -> (f32, f32) {
    match time {
        // `ClockBlockTile.updateTargetTime`; the mod's take a few ticks to get
        // there.
        Time::Day(time) => {
            let time = time.rem_euclid(DAY);
            let hour = (time / 1000 * 30 % 360) as f32;
            let minute = (time % 1000 / 20) as f32 * 7.2 + 180.0;
            (hour, minute % 360.0)
        }
        // The mod shakes them by chance; this only looks alike.
        Time::Lost(time, partial) => {
            let time = time.rem_euclid(DAY) as f32 + partial;
            let sway =
                |fast: f32, slow: f32| 360.0 * (time / fast).sin() + 200.0 * (time / slow).cos();
            (sway(37.0, 11.0), sway(29.0, 13.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hands_show_the_time_of_day() {
        // The day begins at six: the hour's hand is down, the minute's up.
        assert_eq!(angles(Time::Day(0)), (0.0, 180.0));
        assert_eq!(angles(Time::Day(6019)), (180.0, 180.0));
        assert_eq!(angles(Time::Day(-17500)), (180.0, 0.0));
    }

    #[test]
    fn another_block_has_no_hands() {
        let table = super::super::block::BlockStateTable::native();
        let stone = table.block_state_data(table.find_state("stone", &[]));
        assert!(hands(stone, Time::Day(0)).is_none());
    }
}
