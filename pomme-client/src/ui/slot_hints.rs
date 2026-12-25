//! What a mod says at the end of a tooltip that a right click on the slot
//! does (Quark's `ExpandedItemInteractionsModule`): put armour on, or open a
//! shulker box.

use std::sync::LazyLock;

use pomme_item::components::{CustomData, EquipmentSlot, Equippable};
use pomme_item::{ItemStack, ItemStackData};
use pomme_registry::builtin::ItemKind;
use serde::Deserialize;

use super::{common, pack_tooltips};
use crate::player::inventory::Inventory;
use crate::renderer::pipelines::menu_overlay::TooltipLine;

/// The translation keys of the lines.
#[derive(Deserialize)]
struct Hints {
    equip: String,
    open_box: String,
}

static HINTS: LazyLock<Option<Hints>> = LazyLock::new(|| pack_tooltips::section("slot_hints"));

/// The slots of the player's own menu that show the armour, and where its
/// inventory starts.
const ARMOR: std::ops::Range<usize> = 5..9;
const RESULT: usize = 0;

/// The line for `stack`, hovered at `slot` with an empty cursor. `own_menu`
/// is whether the open menu is the player's.
pub fn hint(
    stack: &ItemStackData,
    slot: usize,
    own_menu: bool,
    inventory: &Inventory,
) -> Option<TooltipLine> {
    let hints = HINTS.as_ref()?;
    let key = if stack.count > 1 {
        return None;
    } else if equips(stack, slot, own_menu, inventory) {
        &hints.equip
    } else if own_menu && slot >= ARMOR.end && is_undrawn_box(stack) {
        &hints.open_box
    } else {
        return None;
    };
    let text = crate::lang::translate(key)?.to_owned();
    Some(TooltipLine::new(text, common::rgb(0xFF_FF55)))
}

/// A shulker box whose contents aren't in the tooltip as a picture, which
/// takes the lines written before it out (`ShulkerBoxTooltips.makeTooltip`).
fn is_undrawn_box(stack: &ItemStackData) -> bool {
    let data = stack.component::<CustomData>();
    let tag = data.as_ref().and_then(|data| data.nbt.compound());
    let stored = tag.as_ref().and_then(|tag| tag.compound("BlockEntityTag"));
    let drawn = stored.is_some_and(|stored| stored.contains("id") && !stored.contains("LootTable"));
    stack.kind.to_str().ends_with("shulker_box") && !drawn
}

/// `armorOverride`, simulated.
// TODO: whether another menu's slot takes the armour worn now.
fn equips(stack: &ItemStackData, slot: usize, own_menu: bool, inventory: &Inventory) -> bool {
    let place = match armor_slot(stack) {
        Some(EquipmentSlot::Head) => 0,
        Some(EquipmentSlot::Chest) => 1,
        Some(EquipmentSlot::Legs) => 2,
        Some(EquipmentSlot::Feet) => 3,
        _ => return false,
    };
    if own_menu && ARMOR.contains(&slot) {
        return false;
    }
    match inventory.armor_slots().get(place) {
        Some(ItemStack::Present(worn)) => !(own_menu && slot == RESULT) && !is_bound(worn),
        _ => true,
    }
}

/// `EnchantmentHelper.hasBindingCurse`.
fn is_bound(worn: &ItemStackData) -> bool {
    let data = worn.component::<CustomData>();
    let tag = data.as_ref().and_then(|data| data.nbt.compound());
    let levels = tag
        .as_ref()
        .and_then(|tag| tag.list("Enchantments")?.compounds());
    levels.unwrap_or_default().iter().any(|level| {
        let id = level.string("id");
        id.is_some_and(|id| id.to_str().trim_start_matches("minecraft:") == "binding_curse")
    })
}

/// Where an `ArmorItem` or `ElytraItem` goes; other things to wear are
/// neither, and have no armour of their own.
fn armor_slot(stack: &ItemStackData) -> Option<EquipmentSlot> {
    let slot = stack.component::<Equippable>()?.slot;
    let armor = stack.kind == ItemKind::Elytra || pack_tooltips::has_armor(stack.kind.to_str());
    armor.then_some(slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_things_to_wear_are_put_on() {
        let inventory = Inventory::new();
        let wings = ItemStackData::new(ItemKind::Elytra, 1);
        assert!(equips(&wings, 20, true, &inventory));
        // Worn already.
        assert!(!equips(&wings, 6, true, &inventory));
        let stone = ItemStackData::new(ItemKind::Stone, 1);
        assert!(!equips(&stone, 20, true, &inventory));
    }

    #[test]
    fn worn_armor_changes_places() {
        let mut inventory = Inventory::new();
        inventory.set_slot(6, ItemStack::new(ItemKind::IronChestplate, 1));
        let wings = ItemStackData::new(ItemKind::Elytra, 1);
        assert!(equips(&wings, 20, true, &inventory));
        assert!(!equips(&wings, RESULT, true, &inventory));
    }
}
