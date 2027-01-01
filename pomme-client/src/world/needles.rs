//! Which way the needles of compasses point and the face of clocks: where the
//! world's spawn is, how the needles swing, and which mods' compasses point
//! elsewhere (`needles` in `modded/compat/<mod>.json`).
//!
//! Item models read these wherever a stack is drawn, so they are kept here
//! once for the one player there is.

use std::collections::HashMap;
use std::f64::consts::TAU;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use glam::DVec3;
use pomme_item::ItemStackData;
use pomme_item::components::CustomData;
use pomme_protocol::codec::Reader;
use pomme_registry::builtin::ItemKind;
use serde_json::{Value, json};
use simdnbt::owned::NbtCompound;

use crate::app::phases::in_game::GameState;

const OVERWORLD: &str = "minecraft:overworld";
/// How much of its swing a needle keeps each tick.
const COMPASS_SWING: f64 = 0.8;
const CLOCK_SWING: f64 = 0.9;

/// What a mod makes of a compass or clock.
#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Needle {
    /// The tag without which it stands still.
    known: Option<String>,
    /// Where it points in a dimension, whatever its tag says.
    places: HashMap<String, [i32; 2]>,
    found: Option<Found>,
}

/// The place in its tag that a compass points at.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Found {
    /// The only dimension where it does.
    dimension: Option<String>,
    /// The number that has to be there for the place to count.
    when: (String, i32),
    x: String,
    z: String,
}

impl Found {
    fn place(&self, tag: &NbtCompound, dimension: &str) -> Option<[i32; 2]> {
        let here = self.dimension.as_ref().is_none_or(|only| only == dimension);
        (here && number(tag, &self.when.0) == Some(self.when.1))
            .then(|| Some([tag.int(&self.x)?, tag.int(&self.z)?]))?
    }
}

/// A number or a flag.
fn number(tag: &NbtCompound, name: &str) -> Option<i32> {
    tag.int(name).or_else(|| tag.byte(name).map(i32::from))
}

/// Whether the stack lacks the tag its needle needs to move.
fn stands_still(stack: &ItemStackData) -> bool {
    let known = MODS
        .get(stack.kind.to_str())
        .and_then(|needle| needle.known.as_ref());
    known.is_some_and(|known| {
        let data = stack.component::<CustomData>();
        let tag = data.as_ref().and_then(|data| data.nbt.compound());
        tag.and_then(|tag| number(&tag, known)).unwrap_or(0) == 0
    })
}

static MODS: LazyLock<HashMap<String, Needle>> = LazyLock::new(|| {
    if pomme_modpack::active().is_none() && !cfg!(test) {
        return HashMap::new();
    }
    crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| {
            let mut file: Value = serde_json::from_str(json).ok()?;
            serde_json::from_value::<HashMap<String, Needle>>(file.get_mut("needles")?.take()).ok()
        })
        .flatten()
        .collect()
});

static NEEDLES: LazyLock<Mutex<Needles>> = LazyLock::new(Mutex::default);

fn needles() -> MutexGuard<'static, Needles> {
    NEEDLES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `CompassWobble`: a needle that swings past where it should point.
#[derive(Clone, Copy, Debug, Default)]
struct Wobble {
    rotation: f64,
    speed: f64,
}

impl Wobble {
    fn turn(&mut self, target: f64, swing: f64) {
        let off = (target - self.rotation + 0.5).rem_euclid(1.0) - 0.5;
        self.speed = (self.speed + off * 0.1) * swing;
        self.rotation = (self.rotation + self.speed).rem_euclid(1.0);
    }
}

#[derive(Default)]
struct Needles {
    spawn: Option<(String, DVec3)>,
    /// The dimension type's `natural`, which newer versions don't have.
    natural: Option<bool>,
    dimension: String,
    position: DVec3,
    tick: u64,
    /// Where the player faces, as a needle swings after it.
    facing: Wobble,
    lost: Wobble,
    clock: Wobble,
}

impl Needles {
    /// Whether the day can be told and the spawn found here.
    fn is_natural(&self) -> bool {
        self.natural.unwrap_or(self.dimension == OVERWORLD)
    }

    fn step(&mut self, yaw: f32, day_time: i64, random: f64) {
        let yaw = (f64::from(yaw) / 360.0).rem_euclid(1.0);
        self.facing.turn(0.5 - (yaw - 0.25), COMPASS_SWING);
        self.lost.turn(random, COMPASS_SWING);
        let time = if self.is_natural() {
            time_of_day(day_time)
        } else {
            random
        };
        self.clock.turn(time, CLOCK_SWING);
    }

    /// `getRotationTowardsCompassTarget`, or the spin of a compass with none.
    fn toward(&self, target: Option<DVec3>) -> f32 {
        let target = target.filter(|to| to.distance_squared(self.position) >= 1.0e-5);
        let rotation = match target {
            Some(to) => {
                let off = to - self.position;
                off.z.atan2(off.x) / TAU + self.facing.rotation
            }
            None => self.lost.rotation,
        };
        rotation.rem_euclid(1.0) as f32
    }

    /// The spawn, if this dimension has one. A 1.20.1 server tells no
    /// dimension with it: there it is that of any natural one.
    fn spawn(&self) -> Option<DVec3> {
        let (dimension, at) = self.spawn.as_ref()?;
        let here = self.natural.unwrap_or(*dimension == self.dimension);
        here.then_some(*at)
    }
}

/// `DimensionType.timeOfDay`.
fn time_of_day(day_time: i64) -> f64 {
    let day = (day_time as f64 / 24000.0 - 0.25).rem_euclid(1.0);
    let bent = 0.5 - (day * std::f64::consts::PI).cos() / 2.0;
    (day * 2.0 + bent) / 3.0
}

/// A `set_default_spawn_position`'s place.
pub fn hear_spawn(payload: &[u8]) -> Option<()> {
    let mut reader = Reader::new(payload);
    let dimension = reader.utf(32767).ok()?.to_owned();
    let (x, y, z) = reader.block_pos().ok()?;
    needles().spawn = Some((dimension, centre(x, y, z)));
    Some(())
}

/// The dimension type's `natural`, on entering a dimension.
pub fn enter(natural: Option<bool>) {
    needles().natural = natural;
}

fn centre(x: i32, y: i32, z: i32) -> DVec3 {
    glam::ivec3(x, y, z).as_dvec3() + 0.5
}

/// Swings the needles, once a tick.
pub fn tick(game: &GameState) {
    let mut needles = needles();
    if needles.tick == game.sky_state.game_time {
        return;
    }
    needles.tick = game.sky_state.game_time;
    if needles.dimension != game.dimension {
        needles.dimension.clone_from(&game.dimension);
    }
    needles.position = game.player.position.into();
    let yaw = game.player.look_dir.y_rot_deg();
    needles.step(yaw, game.sky_state.day_time as i64, rand::random());
}

/// What a compass points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The world's spawn, a 1.20.1 lodestone, or what a mod's compass found.
    Own,
    /// Nothing known: the spinning of a compass that has lost its way.
    // TODO: `recovery`, the place of the last death, and the `lodestone` of
    // versions with `lodestone_tracker`.
    Lost,
}

/// The `compass` property of `stack` in the player's hands or menus, in turns.
pub fn compass(stack: &ItemStackData, target: Target) -> f32 {
    if stands_still(stack) {
        return 0.0;
    }
    let needles = needles();
    match target {
        Target::Lost => needles.toward(None),
        Target::Own => {
            let own = own_target(stack, &needles.dimension);
            needles.toward(own.unwrap_or_else(|| needles.spawn()))
        }
    }
}

/// The `time` property of `stack`, in turns.
pub fn clock(stack: &ItemStackData) -> f32 {
    if stands_still(stack) {
        return 0.0;
    }
    needles().clock.rotation as f32
}

/// The stack's own place: none without one, and a lost place if it is in
/// another dimension.
fn own_target(stack: &ItemStackData, dimension: &str) -> Option<Option<DVec3>> {
    let data = stack.component::<CustomData>();
    let tag = data.as_ref().and_then(|data| data.nbt.compound());
    if stack.kind == ItemKind::Compass
        && let Some(lodestone) = tag.as_ref().and_then(|tag| lodestone(tag, dimension))
    {
        return Some(lodestone);
    }
    let needle = MODS.get(stack.kind.to_str())?;
    let found = || needle.found.as_ref()?.place(tag.as_ref()?, dimension);
    let [x, z] = needle.places.get(dimension).copied().or_else(found)?;
    Some(Some(glam::dvec3(f64::from(x), 0.0, f64::from(z))))
}

/// A 1.20.1 lodestone compass' place.
fn lodestone(tag: &NbtCompound, dimension: &str) -> Option<Option<DVec3>> {
    // `CompassItem.getLodestonePosition`.
    let held = tag.string("LodestoneDimension").map(|name| name.to_str());
    let pos = tag.compound("LodestonePos");
    if held.is_none() && pos.is_none() {
        return None;
    }
    let tracked = tag.byte("LodestoneTracked").is_some_and(|b| b != 0);
    Some(
        pos.filter(|_| tracked && held.as_deref() == Some(dimension))
            .and_then(|pos| Some(centre(pos.int("X")?, pos.int("Y")?, pos.int("Z")?))),
    )
}

/// Turns the `angle` overrides of a mod's own compass into a 26.3 definition.
/// `read` gives a model's own JSON.
pub fn add(definition: &mut Value, item: &str, read: impl FnOnce(&str) -> Option<Value>) {
    if !MODS.contains_key(item) {
        return;
    }
    let plain = &definition["model"];
    let Some(model) = plain["model"].as_str().and_then(read) else {
        return;
    };
    let entries: Vec<_> = model["overrides"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let predicate = entry["predicate"].as_object()?;
            let angle = predicate
                .get("angle")
                .or(predicate.get("minecraft:angle"))?;
            let mut drawn = plain.clone();
            drawn["model"] = entry["model"].clone();
            Some(json!({"threshold": angle, "model": drawn}))
        })
        .collect();
    if !entries.is_empty() {
        let range = json!({
            "type": "minecraft:range_dispatch",
            "property": "minecraft:compass",
            "target": "spawn",
            "entries": entries,
            "fallback": plain,
        });
        definition["model"] = range;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled(yaw: f32) -> Needles {
        let mut needles = Needles {
            spawn: Some((OVERWORLD.to_owned(), DVec3::new(0.0, 64.0, 100.0))),
            dimension: OVERWORLD.to_owned(),
            ..Needles::default()
        };
        for _ in 0..200 {
            needles.step(yaw, 6000, 0.3);
        }
        needles
    }

    /// Facing its target, a compass shows model 16, half a turn past the
    /// first threshold; the target to the left is a quarter less.
    #[test]
    fn a_compass_points_at_the_spawn() {
        let near = |a: f32, b: f32| ((a - b + 0.5).rem_euclid(1.0) - 0.5).abs() < 0.01;
        // Yaw 0 looks along +z.
        assert!(near(settled(0.0).toward(settled(0.0).spawn()), 0.0));
        assert!(near(settled(90.0).toward(settled(0.0).spawn()), 0.75));
        assert!(near(settled(180.0).toward(settled(0.0).spawn()), 0.5));
    }

    #[test]
    fn it_spins_where_there_is_no_spawn() {
        let mut needles = settled(0.0);
        needles.dimension = "minecraft:the_nether".to_owned();
        assert!(needles.spawn().is_none());
        needles.natural = Some(true);
        assert!(needles.spawn().is_some());
        needles.dimension = OVERWORLD.to_owned();
        needles.natural = Some(false);
        assert!(needles.spawn().is_none());
    }

    /// Quark's go home through the Nether portal, once they know it.
    #[test]
    fn a_mods_tag_says_where() {
        let needle = &MODS["minecraft:compass"];
        assert_eq!(needle.places["minecraft:the_end"], [0, 0]);
        let found = needle.found.as_ref().unwrap();
        let mut tag = NbtCompound::new();
        tag.insert("quark:nether_x", 3);
        tag.insert("quark:nether_z", -4);
        assert_eq!(found.place(&tag, "minecraft:the_nether"), None);
        tag.insert("quark:compass_position_set", 1i8);
        assert_eq!(found.place(&tag, "minecraft:the_nether"), Some([3, -4]));
        assert_eq!(found.place(&tag, OVERWORLD), None);
        assert!(MODS["naturescompass:naturescompass"].found.is_some());
    }

    #[test]
    fn a_clock_tells_noon_and_midnight() {
        assert!(time_of_day(6000).abs() < 1.0e-9);
        assert!((time_of_day(18000) - 0.5).abs() < 1.0e-9);
        assert!((settled(0.0).clock.rotation + 0.5).rem_euclid(1.0) - 0.5 < 0.01);
    }

    #[test]
    fn a_mods_overrides_become_a_range() {
        let item = "naturescompass:naturescompass";
        let mut definition = json!({"model": {"type": "minecraft:model", "model": "a:item/b"}});
        add(&mut definition, item, |_| {
            Some(json!({"overrides": [
                {"predicate": {"angle": 0.0}, "model": "a:item/b_16"},
                {"predicate": {"pull": 0.5}, "model": "a:item/b_17"},
            ]}))
        });
        let range = &definition["model"];
        assert_eq!(range["entries"].as_array().unwrap().len(), 1);
        assert_eq!(range["entries"][0]["model"]["model"], "a:item/b_16");
        assert_eq!(range["fallback"]["model"], "a:item/b");
    }
}
