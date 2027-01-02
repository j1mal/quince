//! Highlighter: a mark on the slots items were picked up into, until one has
//! looked at them: pointed at the slot, held it, or closed the inventory.

use std::sync::LazyLock;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{SystemTime, UNIX_EPOCH};

use pomme_item::defaults::ItemKindExt;
use pomme_item::{ItemStack, ItemStackData};

use super::common::WHITE;
use super::recorded_screen;
use crate::pack_features::Feature;
use crate::player::inventory::{HOTBAR_START, Inventory, MAIN_START};
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId};

pub const TEXTURE: &str = "highlighter:textures/gui/newitemmarks.png";

/// The marked slots of the player, by their place in the inventory menu.
static MARKED: AtomicU64 = AtomicU64::new(0);
static WAS_OPEN: AtomicBool = AtomicBool::new(false);

/// Marks where `stack`, just picked up, goes.
pub fn picked_up(inventory: &Inventory, selected: u8, stack: &ItemStackData) {
    if Feature::ItemMarks.is_on()
        && let Some(slot) = goes_to(inventory, usize::from(selected), stack)
    {
        MARKED.fetch_or(1 << slot, Relaxed);
    }
}

/// `Inventory.getSlotWithRemainingSpace`, else `getFreeSlot`. The offhand's
/// slot isn't marked.
fn goes_to(inventory: &Inventory, selected: usize, stack: &ItemStackData) -> Option<usize> {
    let has_room = |slot: &usize| {
        inventory.slot(*slot).as_present().is_some_and(|there| {
            there.is_same_item_and_components(stack) && there.count < there.kind.max_stack_size()
        })
    };
    let hotbar = HOTBAR_START..HOTBAR_START + 9;
    let places = || hotbar.clone().chain(MAIN_START..HOTBAR_START);
    std::iter::once(HOTBAR_START + selected)
        .filter(has_room)
        .chain(places().filter(has_room))
        .next()
        .or_else(|| places().find(|&slot| matches!(inventory.slot(slot), ItemStack::Empty)))
}

/// Once a frame: what is held is seen, and everything is once the inventory
/// closes.
pub fn look(inventory_open: bool, selected: u8) {
    if WAS_OPEN.swap(inventory_open, Relaxed) && !inventory_open {
        clear();
    }
    unmark(HOTBAR_START + usize::from(selected));
}

pub fn clear() {
    MARKED.store(0, Relaxed);
}

fn unmark(slot: usize) {
    MARKED.fetch_and(!(1 << slot), Relaxed);
}

/// The mark over the item at (x, y), if the player's `slot` has one.
pub fn push(elements: &mut Vec<MenuElement>, slot: usize, x: f32, y: f32, gs: f32) {
    static SPRITE: LazyLock<Option<SpriteId>> = LazyLock::new(|| recorded_screen::texture(TEXTURE));
    if MARKED.load(Relaxed) & (1 << slot) == 0 {
        return;
    }
    let Some(sprite) = *SPRITE else { return };
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    let up = bounce(time.map_or(0, |time| time.as_millis()));
    elements.push(MenuElement::SubImage {
        x,
        y: y - up * gs,
        w: 8.0 * gs,
        h: 8.0 * gs,
        sprite,
        // The gold one of the two, in its first picture.
        src_rect: [0.0, 0.0, 0.5, 0.5],
        tint: WHITE,
    });
}

/// As [`push`], in a screen: what is pointed at, or gone, is no longer new.
pub fn push_in_screen(
    elements: &mut Vec<MenuElement>,
    slot: usize,
    stack: &ItemStack,
    hovered: bool,
    at: [f32; 2],
    gs: f32,
) {
    if hovered || matches!(stack, ItemStack::Empty) {
        unmark(slot);
    }
    push(elements, slot, at[0], at[1], gs);
}

/// How far up the mark is: one pixel and back every two seconds, slow at both
/// ends.
fn bounce(millis: u128) -> f32 {
    let t = ((millis % 2000) as f32 / 1000.0 - 1.0).abs();
    if t < 0.5 {
        2.0 * t * t
    } else {
        1.0 - 2.0 * (1.0 - t) * (1.0 - t)
    }
}

#[cfg(test)]
mod tests {
    use pomme_registry::builtin::ItemKind;

    use super::*;

    #[test]
    fn a_picked_up_item_joins_its_stack_or_takes_the_first_free_slot() {
        let item = |kind, count| ItemStackData::new(kind, count);
        let mut inventory = Inventory::new();
        let apple = item(ItemKind::Apple, 3);
        assert_eq!(goes_to(&inventory, 4, &apple), Some(36));
        inventory.set_slot(36, ItemStack::Present(item(ItemKind::Stone, 1)));
        assert_eq!(goes_to(&inventory, 4, &apple), Some(37));
        // Main slots come after the hotbar, the held stack before both.
        inventory.set_slot(20, ItemStack::Present(apple.clone()));
        assert_eq!(goes_to(&inventory, 4, &apple), Some(20));
        inventory.set_slot(38, ItemStack::Present(apple.clone()));
        assert_eq!(goes_to(&inventory, 4, &apple), Some(38));
        inventory.set_slot(40, ItemStack::Present(apple.clone()));
        assert_eq!(goes_to(&inventory, 4, &apple), Some(40));
        for slot in 9..45 {
            inventory.set_slot(slot, ItemStack::Present(item(ItemKind::Stone, 64)));
        }
        assert_eq!(goes_to(&inventory, 4, &apple), None);
    }

    #[test]
    fn the_mark_goes_up_a_pixel_and_back() {
        assert_eq!([0, 500, 1000, 1500].map(bounce), [1.0, 0.5, 0.0, 0.5]);
    }
}
