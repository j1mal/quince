//! What an axe, a shovel, a honeycomb, bone meal or a lighter does to the
//! block it is used on. The game runs this on the client too: it swings the
//! arm and makes the sound and the sparks itself, which the server only sends
//! to the others. Forge packs only: later versions tell it by components.

use super::place_entity::PlaceWorld;
use super::{BlockHitResult, InteractionState, UseResult, play_block_sound};
use crate::audio::AudioEngine;
use crate::position::BlockPos;
use crate::world::block::model::Direction;
use crate::world::block::{BlockStateData, BlockStateTable};

/// `LevelEvent`s for waxing, taking wax off and scraping.
const WAX_ON: u32 = 3003;
const WAX_OFF: u32 = 3004;
const SCRAPE: u32 = 3005;

/// What using an item on a block does to it here.
#[derive(Clone, Debug, PartialEq)]
struct Done {
    /// The block it becomes, if that is known at once.
    becomes: Option<String>,
    sound: &'static str,
    /// What it shows, by the number of its `LevelEvent`.
    event: Option<u32>,
}

/// `mod:name` in its two parts, the first with its colon.
fn parts(id: &str) -> (&str, &str) {
    id.split_at(id.find(':').map_or(0, |at| at + 1))
}

/// Less rusty copper, by the name of the block.
fn scraped(name: &str) -> Option<String> {
    for (worse, better) in [("oxidized_", "weathered_"), ("weathered_", "exposed_")] {
        if let Some(rest) = name.strip_prefix(worse) {
            return Some(format!("{better}{rest}"));
        }
    }
    let rest = name.strip_prefix("exposed_")?;
    // The plain one is called a block.
    Some(if rest == "copper" {
        "copper_block".to_owned()
    } else {
        rest.to_owned()
    })
}

/// What `item` does to the block `id` clicked on `face`; `is_block` tells
/// whether there is one of that name, `free` whether nothing is above.
fn done(
    item: &str,
    id: &str,
    face: Direction,
    free: bool,
    is_block: impl Fn(&str) -> bool,
) -> Option<Done> {
    let (space, name) = parts(id);
    let block = |name: String| Some(format!("{space}{name}")).filter(|name| is_block(name));
    let turns = |becomes, sound, event| Done {
        becomes: Some(becomes),
        sound,
        event,
    };
    if item.ends_with("_axe") {
        if let Some(stripped) = block(format!("stripped_{name}")) {
            return Some(turns(stripped, "item.axe.strip", None));
        }
        if let Some(bare) = name.strip_prefix("waxed_") {
            let bare = block(bare.to_owned())?;
            return Some(turns(bare, "item.axe.wax_off", Some(WAX_OFF)));
        }
        // Only copper rusts.
        let better = scraped(name).filter(|_| name.contains("copper"))?;
        return Some(turns(block(better)?, "item.axe.scrape", Some(SCRAPE)));
    }
    if item == "honeycomb" {
        let waxed = block(format!("waxed_{name}"))?;
        return Some(turns(waxed, "", Some(WAX_ON)));
    }
    let digs = matches!(
        id,
        "grass_block" | "dirt" | "podzol" | "coarse_dirt" | "mycelium" | "rooted_dirt"
    );
    if item.ends_with("_shovel") && digs && free && face != Direction::Down {
        let path = "dirt_path".to_owned();
        return Some(turns(path, "item.shovel.flatten", None));
    }
    None
}

/// Whether bone meal helps the block, as far as its name and age say.
fn grows(block: &BlockStateData) -> bool {
    let young = |most: u32| {
        let age = block
            .properties()
            .get("age")
            .and_then(|age| age.parse().ok());
        age.is_some_and(|age: u32| age < most)
    };
    match block.id() {
        "grass_block" | "moss_block" | "grass" | "short_grass" | "fern" => true,
        "sunflower" | "lilac" | "rose_bush" | "peony" => true,
        "wheat" | "carrots" | "potatoes" | "melon_stem" | "pumpkin_stem" => young(7),
        "beetroots" | "sweet_berry_bush" => young(3),
        "cocoa" => young(2),
        id => id.ends_with("_sapling"),
    }
}

/// Whether fire can be lit on the side `face` of the block at `pos`: in the
/// air, on top of a whole block. Beside what burns it can too, but what burns
/// isn't known here.
fn burns_on(world: &PlaceWorld, pos: BlockPos, face: Direction) -> bool {
    let at = pos.relative(face);
    let below = world.block_data(at.relative(Direction::Down));
    world.block_data(at).is_air() && below.outline_boxes().is_none() && !below.is_air()
}

/// `block`'s state `into`, with what they have in common.
fn same_way(
    table: BlockStateTable,
    block: &BlockStateData,
    into: &str,
) -> Option<pomme_block::BlockState> {
    let mut state = table.state_with(into, &[])?;
    for key in ["axis", "facing", "half", "shape", "type", "waterlogged"] {
        if let Some(value) = block.properties().get(key) {
            state = table.with_property(state, key, value)?;
        }
    }
    Some(state)
}

/// Uses `item` on the block that was hit.
pub(super) fn use_on(
    state: &mut InteractionState,
    world: &PlaceWorld,
    audio: &AudioEngine,
    hit: BlockHitResult,
    item: &str,
    (player_pos, dirty): (glam::DVec3, &mut Vec<BlockPos>),
) -> Option<UseResult> {
    pomme_modpack::active()?;
    let pos = hit.block_pos;
    let block = world.block_data(pos);
    let success = Some(UseResult::Success { swing: true });
    if item == "bone_meal" {
        return if grows(block) { success } else { None };
    }
    if item == "flint_and_steel" || item == "fire_charge" {
        let get = |key| block.properties().get(key);
        let out = get("lit") == Some("false") && get("waterlogged") != Some("true");
        let id = block.id();
        let lights = out && (id.contains("campfire") || id.contains("candle"));
        if id == "tnt" {
            return success;
        }
        if !lights && !burns_on(world, pos, hit.face) {
            return None;
        }
        // A fire charge's sound comes from the server.
        if item == "flint_and_steel" {
            let pitch = fastrand::f32() * 0.4 + 0.8;
            let at = if lights { pos } else { pos.relative(hit.face) };
            play_block_sound(audio, "item.flintandsteel.use", at, 1.0, pitch);
        }
        return success;
    }
    let free = world.block_data(pos.relative(Direction::Up)).is_air();
    let is_block = |name: &str| world.table.state_with(name, &[]).is_some();
    let done = done(item, block.id(), hit.face, free, is_block)?;
    play_block_sound(audio, done.sound, pos, 1.0, 1.0);
    (state.world_events).extend(done.event.map(|event| (event, pos, 0)));
    let into = done.becomes.as_deref();
    if let Some(into) = into.and_then(|into| same_way(world.table, block, into)) {
        state.predict_replace(world.table, pos, into, world.chunks, player_pos, dirty);
    }
    success
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCKS: [&str; 7] = [
        "stripped_oak_log",
        "quark:stripped_azalea_log",
        "copper_block",
        "exposed_copper",
        "waxed_cut_copper",
        "cut_copper",
        "twigs:exposed_copper_pillar",
    ];

    fn on(item: &str, id: &str) -> Option<(Option<String>, Option<u32>)> {
        let is_block = |name: &str| BLOCKS.contains(&name);
        done(item, id, Direction::Up, true, is_block).map(|done| (done.becomes, done.event))
    }

    #[test]
    fn an_axe_strips_and_scrapes() {
        let to = |name: &str, event| Some((Some(name.to_owned()), event));
        assert_eq!(on("iron_axe", "oak_log"), to("stripped_oak_log", None));
        assert_eq!(
            on("a:big_axe", "quark:azalea_log"),
            to("quark:stripped_azalea_log", None)
        );
        assert_eq!(
            on("iron_axe", "exposed_copper"),
            to("copper_block", Some(SCRAPE))
        );
        assert_eq!(
            on("iron_axe", "twigs:weathered_copper_pillar"),
            to("twigs:exposed_copper_pillar", Some(SCRAPE))
        );
        assert_eq!(
            on("iron_axe", "waxed_cut_copper"),
            to("cut_copper", Some(WAX_OFF))
        );
        assert_eq!(on("iron_axe", "stripped_oak_log"), None);
        assert_eq!(on("iron_pickaxe", "oak_log"), None);
        assert_eq!(on("honeycomb", "stone"), None);
        assert_eq!(
            on("honeycomb", "cut_copper"),
            to("waxed_cut_copper", Some(WAX_ON))
        );
    }

    #[test]
    fn a_shovel_needs_air_above() {
        let dig = |face, free| done("iron_shovel", "dirt", face, free, |_| true).is_some();
        assert!(dig(Direction::North, true));
        assert!(!dig(Direction::Down, true));
        assert!(!dig(Direction::Up, false));
    }
}
