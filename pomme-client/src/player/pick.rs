//! The pick key on a modded 1.20.1 server. Until 1.21.4 the client decided
//! itself what a click on a block or an entity gives (`Minecraft.pickBlock`);
//! what mods answer there is in the export's `picks.json`
//! (docs/modded/pack-format.md).

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_item::{ItemStack, ItemStackData};
use pomme_registry::builtin::{DataComponentKind, EntityKind};
use serde::Deserialize;

use super::interaction::HitResult;
use super::inventory::{HOTBAR_START, Inventory, MAIN_START, menu_slot_for_inventory_index};
use crate::app::phases::in_game::GameState;
use crate::world::block::PropMap;

/// The first protocol whose server picks, 1.21.4's.
const SERVER_PICKS: i32 = 769;
const HOTBAR: u8 = 9;
/// `Inventory.items`: the hotbar, then the rest.
const ITEMS: u32 = 36;

#[derive(Default, Deserialize)]
struct Picks {
    /// Those that give something other than the item of their name.
    blocks: HashMap<String, BlockPick>,
    entities: HashMap<String, Stack>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum BlockPick {
    One(Stack),
    ByState(Vec<StatePick>),
}

#[derive(Deserialize)]
struct StatePick {
    when: HashMap<String, String>,
    item: Stack,
}

/// An item's name, empty for nothing, and its tag in hexadecimal.
#[derive(Deserialize)]
#[serde(untagged)]
enum Stack {
    Item(String),
    Tagged(String, String),
}

impl Stack {
    fn read(&self) -> Option<ItemStackData> {
        match self {
            Self::Item(name) => crate::ui::creative_tabs::read_stack(name, None),
            Self::Tagged(name, tag) => crate::ui::creative_tabs::read_stack(name, Some(tag)),
        }
    }
}

static PICKS: LazyLock<Picks> = LazyLock::new(|| {
    pomme_modpack::active()
        .and_then(|pack| pack.optional_table("picks"))
        .unwrap_or_default()
});

/// Whether another block, the one on a wall, gives the torch `item` when
/// picked.
pub fn has_wall_torch(item: &str) -> bool {
    static STANDING: LazyLock<std::collections::HashSet<&str>> = LazyLock::new(|| {
        let picks = PICKS.blocks.iter();
        picks
            .filter(|(block, _)| block.contains("wall") && block.contains("torch"))
            .filter_map(|(_, pick)| match pick {
                BlockPick::One(Stack::Item(item)) => Some(item.as_str()),
                _ => None,
            })
            .collect()
    });
    STANDING.contains(item.strip_prefix("minecraft:").unwrap_or(item))
}

/// What a player asks the server for after a pick.
#[derive(Debug, PartialEq)]
pub enum Pick {
    Select(u8),
    /// The hotbar slot now selected got this stack.
    Set(u8, ItemStackData),
    /// The server brings this inventory slot to the hand.
    Fetch(u32),
}

/// What picking the target does, applied to the player's own inventory. The
/// selection is left to the caller.
pub fn pick(game: &mut GameState, selected: u8) -> Option<Pick> {
    if pomme_modpack::active().is_none() || game.block_registry.protocol() >= SERVER_PICKS {
        return None;
    }
    let creative = super::is_creative(game.player.game_mode);
    // TODO: with Ctrl held, a block entity's data goes along
    // (`addCustomNbtData`).
    let stack = match game.interaction.target? {
        HitResult::Block(hit) => {
            let at = hit.block_pos;
            let state = game.chunk_store.get_block_state(at.x, at.y, at.z);
            let block = game.block_registry.block_state_data(state);
            block_item(&PICKS, block.id(), block.properties())?
        }
        HitResult::Entity(hit) if creative => entity_item(game, hit.entity_id)?,
        HitResult::Entity(_) => return None,
    };
    into_hand(&mut game.player.inventory, stack, selected, creative)
}

fn block_item(picks: &Picks, id: &str, properties: &PropMap) -> Option<ItemStackData> {
    let short = id.strip_prefix("minecraft:").unwrap_or(id);
    match picks.blocks.get(short) {
        Some(BlockPick::One(stack)) => stack.read(),
        Some(BlockPick::ByState(rows)) => {
            let fits = |row: &&StatePick| {
                let mut when = row.when.iter();
                when.all(|(name, value)| properties.get(name) == Some(value.as_str()))
            };
            rows.iter().find(fits)?.item.read()
        }
        None => crate::ui::creative_tabs::read_stack(id, None),
    }
}

fn entity_item(game: &GameState, id: i32) -> Option<ItemStackData> {
    let name = if let Some(living) = game.entity_store.living.get(&id) {
        living.entity_type.to_str()
    } else {
        let other = game.non_living_store.get(id)?;
        // `ItemFrame.getPickResult`.
        let frame = matches!(
            other.kind,
            EntityKind::ItemFrame | EntityKind::GlowItemFrame
        );
        if let Some(item) = other.item.as_ref().filter(|_| frame) {
            return Some(item.clone());
        }
        let recording = other.recording;
        recording.map_or(other.kind.to_str(), |recording| recording.name())
    };
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    if let Some(stack) = PICKS.entities.get(short) {
        return stack.read();
    }
    // Kinds 1.20.1 doesn't have under this name, such as each wood's boat.
    crate::ui::creative_tabs::read_stack(name, None)
        .or_else(|| crate::ui::creative_tabs::read_stack(&format!("{name}_spawn_egg"), None))
}

/// `Inventory.setPickedItem` in creative, else the end of `pickBlock`.
fn into_hand(
    inventory: &mut Inventory,
    stack: ItemStackData,
    selected: u8,
    creative: bool,
) -> Option<Pick> {
    let holds = |index: &u32| {
        slot(*index)
            .and_then(|slot| inventory.slot(slot).as_present())
            .is_some_and(|held| held.is_same_item_and_components(&stack))
    };
    let found = (0..ITEMS).find(holds);
    match found {
        Some(index) if index < u32::from(HOTBAR) => return Some(Pick::Select(index as u8)),
        Some(index) if !creative => return Some(Pick::Fetch(index)),
        None if !creative => return None,
        _ => {}
    }
    let hand = suitable_slot(inventory, selected);
    let hand_slot = HOTBAR_START + usize::from(hand);
    let held = inventory.slot(hand_slot).clone();
    let picked = match found.and_then(slot) {
        // `pickSlot`: the two change places.
        Some(from) => {
            let picked = inventory.slot(from).clone();
            inventory.set_slot(from, held);
            picked
        }
        None => {
            let free = (0..ITEMS)
                .filter_map(slot)
                .find(|&slot| inventory.slot(slot).is_empty());
            if let Some(free) = free.filter(|_| held.is_present()) {
                inventory.set_slot(free, held);
            }
            ItemStack::Present(stack)
        }
    };
    inventory.set_slot(hand_slot, picked.clone());
    Some(Pick::Set(hand, picked.as_present()?.clone()))
}

fn slot(index: u32) -> Option<usize> {
    menu_slot_for_inventory_index(index).filter(|&slot| slot >= MAIN_START)
}

/// `Inventory.getSuitableHotbarSlot`: an empty one, else one that isn't
/// enchanted, else the selected one.
fn suitable_slot(inventory: &Inventory, selected: u8) -> u8 {
    let from_selected = || (0..HOTBAR).map(move |i| (selected + i) % HOTBAR);
    let at = |slot: &u8| inventory.slot(HOTBAR_START + usize::from(*slot));
    let plain = |slot: &u8| {
        let stack = at(slot).as_present();
        stack.is_none_or(|stack| !stack.has_component(DataComponentKind::Enchantments))
    };
    from_selected()
        .find(|slot| at(slot).is_empty())
        .or_else(|| from_selected().find(plain))
        .unwrap_or(selected)
}

#[cfg(test)]
mod tests {
    use pomme_registry::builtin::ItemKind;

    use super::*;

    fn stack(kind: ItemKind) -> ItemStackData {
        ItemStackData::new(kind, 1)
    }

    fn with(slots: &[(usize, ItemKind)]) -> Inventory {
        let mut inventory = Inventory::new();
        for &(slot, kind) in slots {
            inventory.set_slot(slot, stack(kind).into());
        }
        inventory
    }

    #[test]
    fn a_pick_in_survival_only_brings_what_is_carried() {
        let mut inventory = with(&[(38, ItemKind::Stone), (9, ItemKind::Dirt)]);
        let mut pick = |kind| into_hand(&mut inventory, stack(kind), 0, false);
        assert_eq!(pick(ItemKind::Stone), Some(Pick::Select(2)));
        assert_eq!(pick(ItemKind::Dirt), Some(Pick::Fetch(9)));
        assert_eq!(pick(ItemKind::Sand), None);
    }

    #[test]
    fn a_pick_in_creative_takes_an_empty_slot_or_moves_what_is_held() {
        let mut inventory = with(&[(36, ItemKind::Stone)]);
        let sand = stack(ItemKind::Sand);
        let picked = into_hand(&mut inventory, sand.clone(), 0, true);
        assert_eq!(picked, Some(Pick::Set(1, sand)));

        let full: Vec<_> = (36..45).map(|slot| (slot, ItemKind::Stone)).collect();
        let mut inventory = with(&full);
        let dirt = stack(ItemKind::Dirt);
        let picked = into_hand(&mut inventory, dirt.clone(), 4, true);
        assert_eq!(picked, Some(Pick::Set(4, dirt)));
        assert_eq!(inventory.slot(9).kind(), ItemKind::Stone);
        assert_eq!(inventory.slot(40).kind(), ItemKind::Dirt);
    }

    #[test]
    fn a_block_gives_what_the_export_says() {
        let picks: Picks = serde_json::from_str(
            r#"{"blocks": {
                "wheat": "wheat_seeds",
                "water": "",
                "mod:crop": [
                    {"when": {"half": "lower"}, "item": "stick"},
                    {"when": {"half": "upper"}, "item": ""}
                ]
            }, "entities": {}}"#,
        )
        .unwrap();
        let plain = PropMap::from_pairs(Vec::new());
        let lower = PropMap::from_pairs(vec![("half", "lower")]);
        let kind =
            |id, properties: &PropMap| block_item(&picks, id, properties).map(|stack| stack.kind);
        assert_eq!(kind("wheat", &plain), Some(ItemKind::WheatSeeds));
        assert_eq!(kind("water", &plain), None);
        assert_eq!(kind("stone", &plain), Some(ItemKind::Stone));
        assert_eq!(kind("mod:crop", &plain), None);
        assert_eq!(kind("mod:crop", &lower), Some(ItemKind::Stick));
    }
}
