//! Filling and emptying buckets and bottles, and what a cauldron, a composter
//! or a campfire takes from a hand. The game runs these on the client too: the
//! click ends there, the arm swings and the sound is the player's own. Without
//! that the click would go on to the item, and a bucket emptied into a
//! cauldron would also pour over the floor. From 1.20.1, for Forge packs.

use glam::DVec3;
use pomme_item::ItemStackData;
use pomme_registry::builtin::ItemKind;

use super::place_entity::{Fluids, PlaceWorld};
use super::{InteractionState, UseResult, play_block_sound};
use crate::audio::{AudioEngine, CATEGORY_NEUTRAL, CATEGORY_PLAYERS, SoundRef};
use crate::entity::LivingEntity;
use crate::position::BlockPos;
use crate::world::block::{BlockStateData, FluidKind};

const DONE: UseResult = UseResult::Success { swing: true };
/// `CONSUME`: done, without a swing.
const TAKEN: UseResult = UseResult::Success { swing: false };

/// Food that a campfire cooks, and the plants and baked things a composter
/// takes. Others would only go uneaten for a click, so a mod's are left out.
const RAW: [&str; 9] = [
    "beef", "porkchop", "chicken", "mutton", "rabbit", "cod", "salmon", "potato", "kelp",
];
const PLANTS: [&str; 18] = [
    "apple",
    "baked_potato",
    "beetroot",
    "bread",
    "cake",
    "carrot",
    "cocoa_beans",
    "cookie",
    "dried_kelp",
    "glow_berries",
    "kelp",
    "melon_slice",
    "nether_wart",
    "potato",
    "pumpkin_pie",
    "sugar_cane",
    "sweet_berries",
    "wheat",
];

/// Whether the block `id` takes `item` on a click, or gives something for it,
/// and the click ends with it. `get` tells its properties; `item` is empty for
/// an empty hand.
fn takes<'a>(id: &str, get: impl Fn(&str) -> Option<&'a str>, item: &str) -> Option<UseResult> {
    let level = || get("level").and_then(|level| level.parse::<u32>().ok());
    let full = || match id {
        "lava_cauldron" => true,
        _ => level() == Some(3),
    };
    let done = match id {
        "cauldron" | "water_cauldron" | "lava_cauldron" | "powder_snow_cauldron" => match item {
            "water_bucket" | "lava_bucket" | "powder_snow_bucket" => true,
            "bucket" => id != "cauldron" && full(),
            "glass_bottle" => id == "water_cauldron",
            _ => false,
        },
        "composter" => {
            let level = level()?;
            let plant = PLANTS.contains(&item)
                || item.ends_with("_seeds")
                || item.ends_with("_sapling")
                || item.ends_with("_leaves");
            level == 8 || plant
        }
        "campfire" | "soul_campfire" if RAW.contains(&item) => return Some(TAKEN),
        "sweet_berry_bush" => match get("age") {
            Some("2") => item != "bone_meal",
            age => age == Some("3"),
        },
        "cave_vines" | "cave_vines_plant" => get("berries") == Some("true"),
        "jukebox" => get("has_record") == Some("true"),
        // Its editor opens, unless it is coloured or waxed.
        _ if id.ends_with("_sign") => {
            let paints = matches!(item, "honeycomb" | "ink_sac" | "glow_ink_sac");
            return Some(if paints || item.ends_with("_dye") {
                DONE
            } else {
                TAKEN
            });
        }
        _ if id.starts_with("potted_") => true,
        _ => id.ends_with("candle") && get("lit") == Some("true") && item.is_empty(),
    };
    done.then_some(DONE)
}

/// Gives `item` to the block that was clicked, if it takes it. The sounds are
/// the server's, but for a beehive's.
pub(super) fn give(
    audio: &AudioEngine,
    pos: BlockPos,
    block: &BlockStateData,
    item: &str,
) -> Option<UseResult> {
    pomme_modpack::active()?;
    let get = |key: &str| block.properties().get(key);
    if matches!(block.id(), "beehive" | "bee_nest") && get("honey_level") == Some("5") {
        let sound = match item {
            "shears" => "block.beehive.shear",
            "glass_bottle" => "item.bottle.fill",
            _ => return None,
        };
        play_block_sound(audio, sound, pos, 1.0, 1.0);
        return Some(DONE);
    }
    takes(block.id(), get, item)
}

/// A comparator's click, by the mode it goes to.
pub(super) fn clicks(audio: &AudioEngine, pos: BlockPos, block: &BlockStateData) {
    let pitch = match block.properties().get("mode") {
        Some("compare") => 0.55,
        _ => 0.5,
    };
    play_block_sound(audio, "block.comparator.click", pos, 0.3, pitch);
}

/// The sound of milking one that was clicked, if it was for its milk.
pub(super) fn milks(
    audio: &AudioEngine,
    entity: &LivingEntity,
    held: Option<&ItemStackData>,
    eye: DVec3,
) {
    use pomme_registry::builtin::EntityKind;
    let sound = match entity.entity_type {
        EntityKind::Cow | EntityKind::Mooshroom => "entity.cow.milk",
        EntityKind::Goat => "entity.goat.milk",
        _ => return,
    };
    if held.is_some_and(|stack| stack.kind == ItemKind::Bucket) {
        let (sound, seed) = (SoundRef::event(sound), fastrand::u64(..));
        audio.play_world_sound(&sound, CATEGORY_PLAYERS, eye.into(), 1.0, 1.0, seed);
    }
}

/// The sound of emptying a bucket, and which fluid comes out.
fn pours(item: &str) -> Option<(&'static str, FluidKind)> {
    Some(match item {
        "water_bucket" => ("item.bucket.empty", FluidKind::Water),
        "lava_bucket" => ("item.bucket.empty_lava", FluidKind::Lava),
        "axolotl_bucket" => ("item.bucket.empty_axolotl", FluidKind::Water),
        "tadpole_bucket" => ("item.bucket.empty_tadpole", FluidKind::Water),
        "cod_bucket" | "salmon_bucket" | "pufferfish_bucket" | "tropical_fish_bucket" => {
            ("item.bucket.empty_fish", FluidKind::Water)
        }
        _ => return None,
    })
}

/// `use` of a bucket or a bottle; `None` for anything else, and for what only
/// the server knows.
pub(super) fn use_item(
    state: &InteractionState,
    world: &PlaceWorld,
    audio: &AudioEngine,
    item: &str,
    (eye, look): (DVec3, DVec3),
) -> Option<UseResult> {
    pomme_modpack::active()?;
    let own = |event: &str, category| {
        let (sound, seed) = (SoundRef::event(event), fastrand::u64(..));
        audio.play_world_sound(&sound, category, eye.into(), 1.0, 1.0, seed);
    };
    if item == "bucket" || item == "glass_bottle" {
        let hit = state.looked_at(world, eye, look, Fluids::SourceOnly)?;
        let block = world.block_data(hit.block_pos);
        let fluid = block.fluid();
        let source = fluid.amount == 8 && !fluid.falling;
        if item == "glass_bottle" {
            if !source || fluid.kind != FluidKind::Water {
                return None;
            }
            own("item.bottle.fill", CATEGORY_NEUTRAL);
            return Some(DONE);
        }
        let sound = match fluid.kind {
            _ if block.id() == "powder_snow" => "item.bucket.fill_powder_snow",
            FluidKind::Empty => return None,
            _ if !source => return None,
            FluidKind::Lava => "item.bucket.fill_lava",
            FluidKind::Water | FluidKind::Modded(_) => "item.bucket.fill",
        };
        own(sound, CATEGORY_PLAYERS);
        return Some(DONE);
    }
    let (sound, fluid) = pours(item)?;
    let hit = state.looked_at(world, eye, look, Fluids::None)?;
    let holds = world
        .block_data(hit.block_pos)
        .properties()
        .get("waterlogged");
    let inside = holds.is_some() && fluid == FluidKind::Water;
    let pos = if inside {
        hit.block_pos
    } else {
        hit.block_pos.relative(hit.face)
    };
    let there = world.block_data(pos);
    if !inside && !there.is_air() && there.fluid().kind == FluidKind::Empty {
        // Whether the fluid washes it away isn't known.
        return None;
    }
    // Water is gone at once where it is that hot; the server has that hiss
    // played for the others only.
    if state.too_hot && fluid == FluidKind::Water {
        let pitch = 2.6 + (fastrand::f32() - fastrand::f32()) * 0.8;
        play_block_sound(audio, "block.fire.extinguish", pos, 0.5, pitch);
    } else {
        play_block_sound(audio, sound, pos, 1.0, 1.0);
    }
    Some(DONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(id: &str, level: &'static str, item: &str) -> bool {
        takes(id, |key| (key == "level").then_some(level), item).is_some()
    }

    #[test]
    fn a_cauldron_takes_and_gives_its_fluid() {
        assert!(given("cauldron", "", "water_bucket"));
        assert!(!given("cauldron", "", "bucket"));
        assert!(given("lava_cauldron", "", "bucket"));
        assert!(given("water_cauldron", "3", "bucket"));
        assert!(!given("water_cauldron", "2", "bucket"));
        assert!(given("water_cauldron", "1", "glass_bottle"));
        assert!(!given("stone", "3", "water_bucket"));
    }

    #[test]
    fn what_is_ripe_is_picked() {
        let bush = |age, item| takes("sweet_berry_bush", |_| Some(age), item).is_some();
        assert!(bush("3", "bone_meal") && bush("2", "bread") && bush("2", ""));
        assert!(!bush("2", "bone_meal") && !bush("1", "bread"));
        assert!(takes("oak_sign", |_| None, "bread") == Some(TAKEN));
        assert!(takes("oak_sign", |_| None, "red_dye") == Some(DONE));
        assert!(takes("candle", |_| Some("true"), "bread").is_none());
    }

    #[test]
    fn a_full_composter_is_emptied_by_any_hand() {
        assert!(given("composter", "0", "bread"));
        assert!(!given("composter", "0", "cooked_beef"));
        assert!(given("composter", "8", "cooked_beef"));
        assert!(given("campfire", "", "beef"));
    }
}
