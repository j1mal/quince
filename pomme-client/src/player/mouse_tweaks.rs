//! Mouse Tweaks: items gathered, moved and placed by dragging across slots,
//! and one at a time with the wheel. Its settings are the mod's own.

use pomme_item::ItemStack;

use crate::app::phases::in_game::GameState;
use crate::pack_features::Feature;
use crate::player::click::{ClickOperation, PickupClick, QuickCraftKind, QuickMoveClick};
use crate::player::menu_click::{ContainerKind, same_item};
use crate::ui::container::{ContainerInput, DragState};

/// The most a turn of the wheel moves.
const MOST: i32 = 64;

#[derive(Default)]
pub struct MouseTweaks {
    menu: i32,
    /// The slot the pointer was last over in this press.
    over: Option<u16>,
    /// The left button went down with nothing carried.
    left: bool,
    /// The right button went down with something carried.
    right: bool,
    /// A right drag's first slot had its item.
    first_done: bool,
    /// Turns of the wheel too small to count yet.
    wheel: f32,
}

/// An open menu as the clicks find it.
pub struct Menu<'a> {
    pub id: i32,
    pub kind: ContainerKind<'a>,
    pub slots: &'a [ItemStack],
    pub carried: &'a ItemStack,
}

impl Menu<'_> {
    fn stack(&self, slot: u16) -> &ItemStack {
        self.slots
            .get(usize::from(slot))
            .unwrap_or(&ItemStack::Empty)
    }

    /// The most slot `slot` holds of what is in `like`.
    fn most(&self, slot: u16, like: &ItemStack) -> i32 {
        like.as_present()
            .map_or(0, |item| self.kind.max_stack_size(usize::from(slot), item))
    }

    fn takes(&self, slot: u16, stack: &ItemStack) -> bool {
        stack
            .as_present()
            .is_none_or(|item| self.kind.may_place(usize::from(slot), item))
    }
}

/// The clicks of this frame in the open menu. `turn` is the wheel's, none
/// where the screen uses it itself.
pub fn clicks(
    game: &mut GameState,
    input: &ContainerInput,
    hovered: Option<u16>,
    turn: f32,
) -> Vec<ClickOperation> {
    if !Feature::MouseTweaks.is_on() {
        return Vec::new();
    }
    let mut tweaks = std::mem::take(&mut game.mouse_tweaks);
    let mut drag = game.inv_drag.take();
    let open = game.open_container.as_ref();
    let menu = Menu {
        id: open.map_or(0, |c| c.id),
        kind: open.map_or(ContainerKind::Player, |c| c.click_kind(&game.recipe_book)),
        slots: game.menu_slots(),
        carried: &game.cursor_item,
    };
    let mut clicks = tweaks.drag(&menu, input, hovered, &mut drag);
    let uses_wheel = match menu.kind {
        ContainerKind::Stonecutter(_) | ContainerKind::Merchant => true,
        ContainerKind::Recorded(screen) => screen.uses_wheel(),
        _ => false,
    };
    if !uses_wheel {
        clicks.extend(tweaks.wheel(&menu, hovered, turn));
    }
    game.mouse_tweaks = tweaks;
    game.inv_drag = drag;
    clicks
}

/// Alike, or one of them nothing.
fn compatible(a: &ItemStack, b: &ItemStack) -> bool {
    !a.is_present() || !b.is_present() || same_item(a, b)
}

fn left(slot: u16) -> ClickOperation {
    ClickOperation::Pickup(PickupClick::Left { slot: Some(slot) })
}

fn right(slot: u16) -> ClickOperation {
    ClickOperation::Pickup(PickupClick::Right { slot: Some(slot) })
}

impl MouseTweaks {
    /// A frame's drags and presses over `hovered`, with the clicks they make.
    /// `drag` is the menu's own, which a right one here replaces.
    pub fn drag(
        &mut self,
        menu: &Menu,
        input: &ContainerInput,
        hovered: Option<u16>,
        drag: &mut Option<DragState>,
    ) -> Vec<ClickOperation> {
        let mut clicks = Vec::new();
        if self.menu != menu.id {
            *self = Self {
                menu: menu.id,
                ..Self::default()
            };
        }
        if input.left_pressed || input.right_pressed {
            self.over = hovered;
            let carrying = menu.carried.is_present();
            self.left = input.left_pressed && !carrying;
            self.right = !input.left_pressed && carrying;
            self.first_done = false;
            return clicks;
        }
        self.left &= input.left_held;
        self.right &= input.right_held;
        if !(self.left || self.right) || hovered == self.over {
            return clicks;
        }
        let before = std::mem::replace(&mut self.over, hovered);
        if self.right {
            let mut carried = menu.carried.count();
            if !std::mem::replace(&mut self.first_done, true) {
                if matches!(drag, Some((QuickCraftKind::Right, _))) {
                    *drag = None;
                }
                place_one(menu, before, &mut carried, &mut clicks);
            }
            place_one(menu, hovered, &mut carried, &mut clicks);
        } else if let Some(slot) = hovered {
            gather(menu, slot, input.shift, &mut clicks);
        }
        clicks
    }

    /// The clicks of turning the wheel by `turn` over `hovered`, down moving
    /// items away from it.
    pub fn wheel(&mut self, menu: &Menu, hovered: Option<u16>, turn: f32) -> Vec<ClickOperation> {
        let Some(slot) = hovered.filter(|_| turn.is_finite() && turn != 0.0) else {
            return Vec::new();
        };
        if self.wheel != 0.0 && (self.wheel > 0.0) != (turn > 0.0) {
            self.wheel = 0.0;
        }
        self.wheel += turn;
        let whole = self.wheel.trunc();
        self.wheel -= whole;
        let amount = (whole.abs() as i32).min(MOST);
        if amount == 0 || !menu.stack(slot).is_present() {
            return Vec::new();
        }
        if menu.kind.is_taken_whole(usize::from(slot)) {
            take_result(menu, slot, amount, whole < 0.0)
        } else if menu.carried.is_present() && same_item(menu.stack(slot), menu.carried) {
            Vec::new()
        } else if whole < 0.0 {
            push(menu, slot, amount)
        } else {
            pull(menu, slot, amount)
        }
    }
}

/// `Main.rmbTweakMaybeClickSlot`.
fn place_one(menu: &Menu, slot: Option<u16>, carried: &mut i32, clicks: &mut Vec<ClickOperation>) {
    let Some(slot) = slot.filter(|_| *carried > 0) else {
        return;
    };
    let there = menu.stack(slot);
    if menu.kind.is_taken_whole(usize::from(slot))
        || menu
            .carried
            .as_present()
            .is_some_and(crate::ui::bundle::is_bundle)
        || !compatible(there, menu.carried)
        || there.is_present() && there.count() == menu.most(slot, there)
    {
        return;
    }
    *carried -= 1;
    clicks.push(right(slot));
}

/// A left drag onto `slot`: with Shift its stack goes across, else it joins
/// what is carried.
fn gather(menu: &Menu, slot: u16, shift: bool, clicks: &mut Vec<ClickOperation>) {
    let there = menu.stack(slot);
    if !there.is_present() || !compatible(there, menu.carried) {
        return;
    }
    if shift {
        clicks.push(ClickOperation::QuickMove(QuickMoveClick::Left { slot }));
    } else if menu.carried.is_present()
        && menu.carried.count() + there.count() <= menu.most(slot, menu.carried)
    {
        clicks.push(left(slot));
        if !menu.kind.is_taken_whole(usize::from(slot)) {
            clicks.push(left(slot));
        }
    }
}

/// Where `amount` from `from` goes on the other side and how many each slot
/// has room for: those with some first.
fn push_slots(menu: &Menu, from: u16, amount: i32) -> (Vec<(u16, i32)>, i32) {
    let stack = menu.stack(from);
    let side = menu.kind.is_players(usize::from(from));
    let (mut some, mut none) = (Vec::new(), Vec::new());
    for slot in 0..menu.slots.len().min(usize::from(u16::MAX)) as u16 {
        if menu.kind.is_players(usize::from(slot)) == side
            || menu.kind.is_taken_whole(usize::from(slot))
        {
            continue;
        }
        let there = menu.stack(slot);
        if !there.is_present() {
            if menu.takes(slot, stack) {
                none.push((slot, menu.most(slot, stack)));
            }
        } else if same_item(stack, there) && there.count() < menu.most(slot, there) {
            some.push((slot, menu.most(slot, there) - there.count()));
        }
    }
    let mut rest = amount;
    some.append(&mut none);
    some.retain(|(_, room)| {
        let wanted = rest > 0;
        if wanted {
            rest -= rest.min(*room);
        }
        wanted
    });
    (some, rest)
}

fn take_result(menu: &Menu, slot: u16, amount: i32, away: bool) -> Vec<ClickOperation> {
    let result = menu.stack(slot);
    if !compatible(result, menu.carried) {
        return Vec::new();
    }
    if menu.carried.is_present() {
        return (0..amount).map(|_| left(slot)).collect();
    }
    let mut clicks = Vec::new();
    // One at a time: what it makes next comes from the server.
    if away && let (places, 0) = push_slots(menu, slot, result.count()) {
        clicks.push(left(slot));
        let last = places.len().saturating_sub(1);
        for (i, (place, room)) in places.into_iter().enumerate() {
            if i == last {
                clicks.push(left(place));
            } else {
                clicks.extend((0..room).map(|_| right(place)));
            }
        }
    }
    clicks
}

fn push(menu: &Menu, slot: u16, amount: i32) -> Vec<ClickOperation> {
    if !menu.takes(slot, menu.carried) {
        return Vec::new();
    }
    let mut amount = amount.min(menu.stack(slot).count());
    let (places, _) = push_slots(menu, slot, amount);
    if places.is_empty() {
        return Vec::new();
    }
    let mut clicks = vec![left(slot)];
    for (place, room) in places {
        let moved = room.min(amount);
        amount -= moved;
        clicks.extend((0..moved).map(|_| right(place)));
    }
    clicks.push(left(slot));
    clicks
}

fn pull(menu: &Menu, slot: u16, amount: i32) -> Vec<ClickOperation> {
    let stack = menu.stack(slot);
    let side = menu.kind.is_players(usize::from(slot));
    let mut room = menu.most(slot, stack) - stack.count();
    let mut amount = amount.min(room);
    let mut clicks = Vec::new();
    for from in (0..menu.slots.len().min(usize::from(u16::MAX)) as u16).rev() {
        if amount <= 0 {
            break;
        }
        let there = menu.stack(from);
        if menu.kind.is_players(usize::from(from)) == side
            || !there.is_present()
            || !same_item(stack, there)
        {
            continue;
        }
        let count = there.count();
        if menu.kind.is_taken_whole(usize::from(from)) {
            if room < count || !menu.takes(slot, menu.carried) {
                break;
            }
            room -= count;
            amount = (amount - 1).min(room);
            clicks.extend([left(slot), left(from), left(slot)]);
            continue;
        }
        if !menu.takes(from, menu.carried) {
            break;
        }
        let moved = amount.min(count);
        room -= moved;
        amount -= moved;
        clicks.push(left(from));
        if moved == count {
            clicks.push(left(slot));
        } else {
            clicks.extend((0..moved).map(|_| right(slot)));
        }
        clicks.push(left(from));
    }
    clicks
}

#[cfg(test)]
mod tests {
    use pomme_registry::builtin::ItemKind;

    use super::*;

    const CHEST: ContainerKind = ContainerKind::Chest { rows: 3 };

    fn slots(filled: &[(usize, ItemKind, i32)]) -> Vec<ItemStack> {
        let mut slots = vec![ItemStack::Empty; 63];
        for &(slot, kind, count) in filled {
            slots[slot] = ItemStack::new(kind, count);
        }
        slots
    }

    fn menu<'a>(slots: &'a [ItemStack], carried: &'a ItemStack) -> Menu<'a> {
        Menu {
            id: 1,
            kind: CHEST,
            slots,
            carried,
        }
    }

    /// The slot of each click, a right one's negative.
    fn told(clicks: &[ClickOperation]) -> Vec<i32> {
        let slot = |slot: &Option<u16>| slot.map_or(999, i32::from);
        clicks
            .iter()
            .map(|click| match click {
                ClickOperation::Pickup(PickupClick::Left { slot: s }) => slot(s),
                ClickOperation::Pickup(PickupClick::Right { slot: s }) => -slot(s),
                _ => 1000,
            })
            .collect()
    }

    #[test]
    fn the_wheel_moves_one_across_and_back() {
        let slots = slots(&[(3, ItemKind::Dirt, 5), (40, ItemKind::Dirt, 63)]);
        let menu = menu(&slots, &ItemStack::Empty);
        let mut tweaks = MouseTweaks::default();
        assert_eq!(told(&tweaks.wheel(&menu, Some(3), -1.0)), [3, -40, 3]);
        // Two don't fit in the started stack: one goes to the first empty.
        assert_eq!(told(&tweaks.wheel(&menu, Some(3), -2.0)), [3, -40, -27, 3]);
        assert_eq!(told(&tweaks.wheel(&menu, Some(3), 1.0)), [40, -3, 40]);
        assert!(tweaks.wheel(&menu, Some(9), 1.0).is_empty());
        assert!(tweaks.wheel(&menu, Some(3), 0.4).is_empty());
        assert!(tweaks.wheel(&menu, Some(3), f32::NAN).is_empty());
    }

    #[test]
    fn a_right_drag_leaves_one_in_each_slot() {
        let slots = slots(&[(2, ItemKind::Stone, 1)]);
        let carried = ItemStack::new(ItemKind::Dirt, 3);
        let menu = menu(&slots, &carried);
        let mut tweaks = MouseTweaks::default();
        let mut drag = Some((QuickCraftKind::Right, Vec::new()));
        let mut input = ContainerInput {
            right_pressed: true,
            right_held: true,
            ..ContainerInput::default()
        };
        assert!(tweaks.drag(&menu, &input, Some(0), &mut drag).is_empty());
        input.right_pressed = false;
        assert!(tweaks.drag(&menu, &input, Some(0), &mut drag).is_empty());
        assert!(drag.is_some());
        assert_eq!(
            told(&tweaks.drag(&menu, &input, Some(1), &mut drag)),
            [0, -1]
        );
        assert!(drag.is_none());
        assert!(tweaks.drag(&menu, &input, Some(2), &mut drag).is_empty());
        assert_eq!(told(&tweaks.drag(&menu, &input, Some(3), &mut drag)), [-3]);
    }

    #[test]
    fn a_left_drag_gathers_what_is_alike() {
        let slots = slots(&[(1, ItemKind::Dirt, 5), (2, ItemKind::Stone, 5)]);
        let carried = ItemStack::new(ItemKind::Dirt, 3);
        let mut tweaks = MouseTweaks::default();
        let mut input = ContainerInput {
            left_pressed: true,
            left_held: true,
            ..ContainerInput::default()
        };
        tweaks.drag(&menu(&slots, &ItemStack::Empty), &input, Some(0), &mut None);
        input.left_pressed = false;
        let menu = menu(&slots, &carried);
        assert_eq!(
            told(&tweaks.drag(&menu, &input, Some(1), &mut None)),
            [1, 1]
        );
        assert!(tweaks.drag(&menu, &input, Some(2), &mut None).is_empty());
        input.shift = true;
        assert_eq!(
            told(&tweaks.drag(&menu, &input, Some(1), &mut None)),
            [1000]
        );
    }
}
