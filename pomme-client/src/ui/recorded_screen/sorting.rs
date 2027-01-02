//! ClientSort's buttons beside the inventory and chests: sort, fill stacks and
//! move all. The server's side of the mod does the work; `sort_buttons` in the
//! mod's data file says how to ask. As its buttons do in the pack, they leave
//! the hotbar alone and sort as the creative inventory's search does.
// TODO: its other orders (with Shift, Ctrl and Alt held), its keys and horses.

use std::sync::LazyLock;

use pomme_item::defaults::ItemKindExt;
use pomme_item::{ItemStack, ItemStackData};
use pomme_protocol::serverbound::GamePacket;
use pomme_protocol::wire::{write_utf, write_varint};

use super::{Image, place_of};
use crate::player::inventory::MAIN_START;
use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::resources::ResourceId;
use crate::ui::container::{ContainerInput, Panel};
use crate::ui::{creative_tabs, pack_tooltips};

/// The player's slots above the hotbar.
const MAIN_SLOTS: usize = 27;
/// A merge's own name, which the server repeats in its answer.
const MERGE_NAME: &str = "quince";

#[derive(serde::Deserialize)]
struct Buttons {
    channel: String,
    messages: Messages,
    texture: String,
    size: [f32; 2],
    /// How wide and high a button is.
    button: f32,
    /// From the window's right edge.
    from_edge: f32,
    /// From one button to the one below it.
    step: f32,
    /// The mods' menus whose own slots it knows for a chest's.
    chests: Vec<String>,
}

#[derive(serde::Deserialize)]
struct Messages {
    collect: u8,
    sort: u8,
    fill: u8,
    transfer: u8,
}

static BUTTONS: LazyLock<Option<Buttons>> =
    LazyLock::new(|| pack_tooltips::section("sort_buttons"));

/// The image drawn here, for the screens' own list of them.
pub fn texture() -> Option<ResourceId> {
    let (namespace, path) = BUTTONS.as_ref()?.texture.split_once(':')?;
    ResourceId::from_parts(namespace, path).ok()
}

/// The open menu, as far as sorting goes.
pub struct Menu<'a> {
    pub id: i32,
    pub slots: &'a [ItemStack],
    pub chest: Chest,
    /// The first of the player's own slots above the hotbar, and their height.
    pub main: (usize, f32),
}

/// What a menu has besides the player's own slots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chest {
    /// Something that isn't sorted.
    Other,
    /// Nothing the mod sees: it offers all it can with the player's own.
    Unseen,
    /// How many slots it has, which come first, and how high up the window
    /// its first row is.
    Slots(usize, f32),
    /// That, of a hopper: it is only emptied and filled.
    Hopper(usize, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Sort,
    Fill,
    Transfer,
}

impl Does {
    /// The column of its picture; those that move things point up or down.
    fn column(self, up: bool) -> f32 {
        match self {
            Self::Sort => 0.0,
            Self::Fill => 1.0 + f32::from(u8::from(up)),
            Self::Transfer => 5.0 + f32::from(u8::from(up)),
        }
    }
}

/// Draws them on the window `panel`. What a press sends; it is gone from
/// `input`.
pub fn buttons(
    elements: &mut Vec<MenuElement>,
    panel: &Panel,
    cursor: (f32, f32),
    input: &mut ContainerInput,
    menu: &Menu,
) -> Vec<GamePacket> {
    let Some((buttons, texture)) = BUTTONS
        .as_ref()
        .and_then(|buttons| Some((buttons, place_of(&buttons.texture)?)))
    else {
        return Vec::new();
    };
    let (first, main_y) = menu.main;
    let main = first..first + MAIN_SLOTS;
    let all = [Does::Sort, Does::Fill, Does::Transfer];
    let mut sides = Vec::new();
    match menu.chest {
        Chest::Slots(slots, y) => {
            sides.push((0..slots, main.clone(), y, false, &all[..]));
            sides.push((main, 0..slots, main_y, true, &all[..]));
        }
        Chest::Hopper(slots, y) => {
            sides.push((0..slots, main.clone(), y, false, &all[2..]));
            sides.push((main, 0..slots, main_y, true, &[Does::Sort, Does::Transfer]));
        }
        Chest::Unseen => sides.push((main, 0..0, main_y, true, &all[..])),
        Chest::Other => sides.push((main, 0..0, main_y, true, &all[..1])),
    }
    let mut packets = Vec::new();
    let size = buttons.button;
    let x = panel.w / panel.scale + buttons.from_edge;
    for (from, to, y, up, does) in sides {
        for (row, does) in does.iter().enumerate() {
            let rect = [x, y + row as f32 * buttons.step, size, size];
            let over = panel.holds(cursor, rect);
            let (u, v) = (does.column(up) * size, f32::from(u8::from(over)) * size);
            let [w, h] = buttons.size;
            let uv = [u / w, v / h, (u + size) / w, (v + size) / h];
            Image { texture, rect, uv }.push(elements, panel);
            if !over {
                continue;
            }
            if input.left_pressed {
                packets = buttons.ask(*does, menu, from.clone(), to.clone());
            }
            *input = super::links::quiet(input);
        }
    }
    packets
}

impl super::View<'_> {
    /// The one for the player's own slots, which every menu with them has.
    pub(super) fn sort_button(&mut self, state: &mut super::State, slots: &[ItemStack]) {
        let first = self.screen.slot_of_inventory(MAIN_START);
        let recorded = state.shown(self.screen).slots.as_slice();
        let main = first.and_then(|first| Some((first, recorded.get(first..first + MAIN_SLOTS)?)));
        let Some((first, main)) = main else {
            return;
        };
        let mut input = *self.input;
        input.left_pressed &= !self.used;
        let named = |menu| super::of_menu(menu).is_some_and(|screen| screen == self.screen);
        let known = BUTTONS.as_ref().map(|buttons| &buttons.chests);
        let chest = match recorded[0].inventory {
            Some(_) => Chest::Unseen,
            None if known.is_some_and(|known| known.iter().any(|menu| named(menu))) => {
                let top = recorded[..first].iter().map(|slot| slot.y);
                Chest::Slots(first, top.fold(f32::MAX, f32::min))
            }
            None => Chest::Other,
        };
        let menu = Menu {
            id: self.around.menu,
            slots,
            chest,
            main: (
                first,
                main.iter().map(|slot| slot.y).fold(f32::MAX, f32::min),
            ),
        };
        let packets = buttons(self.elements, self.panel, self.cursor, &mut input, &menu);
        if !packets.is_empty() {
            state.outbox.extend(packets);
            state.pressed = true;
            self.used = true;
        }
    }
}

impl Buttons {
    fn ask(
        &self,
        does: Does,
        menu: &Menu,
        from: std::ops::Range<usize>,
        to: std::ops::Range<usize>,
    ) -> Vec<GamePacket> {
        let Some(stacks) = menu.slots.get(from.clone()) else {
            return Vec::new();
        };
        let list = |slots: std::ops::Range<usize>| slots.map(|slot| slot as u32).collect();
        match does {
            Does::Sort => {
                let moves = moves(stacks, from.start, creative_place);
                let merge = self.packet(self.messages.collect, menu.id, &[list(from)], |out| {
                    write_utf(out, MERGE_NAME);
                });
                let sort = self.packet(self.messages.sort, menu.id, &[moves], |_| {});
                vec![merge, sort]
            }
            Does::Fill | Does::Transfer => {
                let message = match does {
                    Does::Fill => self.messages.fill,
                    _ => self.messages.transfer,
                };
                if to.is_empty() {
                    return Vec::new();
                }
                // From the last slot on, as the pack has it.
                let lists = [list(from), list(to)];
                vec![self.packet(message, menu.id, &lists, |out| out.push(1))]
            }
        }
    }

    fn packet(
        &self,
        message: u8,
        menu: i32,
        lists: &[Vec<u32>],
        end: impl FnOnce(&mut Vec<u8>),
    ) -> GamePacket {
        let mut data = vec![message];
        write_varint(&mut data, menu as u32);
        for list in lists {
            write_varint(&mut data, list.len() as u32);
            for slot in list {
                write_varint(&mut data, *slot);
            }
        }
        end(&mut data);
        GamePacket::CustomPayload {
            id: self.channel.clone(),
            data,
        }
    }
}

/// Where the creative inventory's search has `stack`; what it hasn't is last.
fn creative_place(stack: &ItemStackData) -> usize {
    let place = creative_tabs::get().and_then(|tabs| tabs.search_place(stack));
    place.unwrap_or(usize::MAX)
}

/// The moves that sort `stacks`, whose first slot is `first`, once the server
/// has merged them: pairs of the slot a stack is in and the one it goes to.
///
/// They always swap slots among themselves. The server would overwrite a stack
/// in a slot that is moved to and not from, so none may be left out, also if
/// it merged other than thought here.
fn moves(stacks: &[ItemStack], first: usize, place: impl Fn(&ItemStackData) -> usize) -> Vec<u32> {
    let counts = merged(stacks);
    let mut order: Vec<usize> = (0..stacks.len()).collect();
    order.sort_by_cached_key(|&slot| {
        let stack = stacks[slot].as_present().filter(|_| counts[slot] > 0);
        let key = stack.map(|stack| (place(stack), std::cmp::Reverse(counts[slot])));
        (key.is_none(), key)
    });
    let moved = order.iter().enumerate().filter(|(to, from)| to != *from);
    moved
        .flat_map(|(to, from)| [(first + from) as u32, (first + to) as u32])
        .collect()
}

/// How many each slot has after `CollectHandler.collect`: each stack from the
/// last on fills up the ones before it, the first ones first.
fn merged(stacks: &[ItemStack]) -> Vec<i32> {
    let count = |stack: &ItemStack| stack.as_present().map_or(0, |stack| stack.count);
    let mut counts: Vec<i32> = stacks.iter().map(count).collect();
    for from in (1..stacks.len()).rev() {
        let Some(stack) = stacks[from].as_present() else {
            continue;
        };
        let most = stack.kind.max_stack_size();
        if counts[from] >= most {
            continue;
        }
        for to in 0..from {
            let like = stacks[to].as_present();
            let like = like.is_some_and(|other| other.is_same_item_and_components(stack));
            if !like || counts[to] == 0 || counts[to] >= most {
                continue;
            }
            let moved = counts[from].min(most - counts[to]);
            counts[to] += moved;
            counts[from] -= moved;
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use pomme_registry::builtin::ItemKind;

    use super::*;
    use crate::compat::FILES;

    fn buttons() -> Buttons {
        #[derive(serde::Deserialize)]
        struct File {
            sort_buttons: Buttons,
        }
        let (_, json) = FILES.iter().find(|(id, _)| *id == "clientsort").unwrap();
        serde_json::from_str::<File>(json).unwrap().sort_buttons
    }

    fn chest() -> Vec<ItemStack> {
        let mut slots = vec![ItemStack::Empty; 27 + 36];
        for (slot, kind, count) in [
            (3, ItemKind::Stone, 5),
            (9, ItemKind::Dirt, 7),
            (20, ItemKind::Stone, 9),
            (22, ItemKind::Apple, 2),
            (25, ItemKind::Stone, 60),
        ] {
            slots[slot] = ItemStackData::new(kind, count).into();
        }
        slots
    }

    /// Stone, dirt, apple.
    fn place(stack: &ItemStackData) -> usize {
        let order = [ItemKind::Stone, ItemKind::Dirt, ItemKind::Apple];
        order.iter().position(|kind| *kind == stack.kind).unwrap()
    }

    #[test]
    fn stacks_merge_as_on_the_server() {
        let counts = merged(&chest()[..27]);
        assert_eq!((counts[3], counts[20], counts[25]), (64, 10, 0));
        assert_eq!((counts[9], counts[22]), (7, 2));
    }

    /// The order the real client's button gave the same chest.
    #[test]
    fn the_biggest_stack_of_the_first_item_comes_first() {
        let moves = moves(&chest()[..27], 0, place);
        let to = |to: u32| {
            moves
                .chunks(2)
                .find(|pair| pair[1] == to)
                .map(|pair| pair[0])
        };
        assert_eq!([to(0), to(1), to(2), to(3)], [3, 20, 9, 22].map(Some));
    }

    /// Else the server would overwrite a stack.
    #[test]
    fn slots_moved_to_are_moved_from() {
        let moves = moves(&chest()[..27], 9, place);
        let mut from: Vec<u32> = moves.iter().copied().step_by(2).collect();
        let mut to: Vec<u32> = moves.iter().copied().skip(1).step_by(2).collect();
        from.sort_unstable();
        to.sort_unstable();
        assert!(!from.is_empty());
        assert_eq!(from, to);
        assert!(from.windows(2).all(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn a_sorted_chest_stays() {
        let mut slots = vec![ItemStack::Empty; 27];
        slots[0] = ItemStackData::new(ItemKind::Stone, 64).into();
        slots[1] = ItemStackData::new(ItemKind::Dirt, 1).into();
        assert!(moves(&slots, 0, place).is_empty());
    }

    #[test]
    fn a_move_names_both_sides_and_not_the_hotbar() {
        let slots = chest();
        let menu = Menu {
            id: 5,
            slots: &slots,
            chest: Chest::Slots(27, 18.0),
            main: (27, 85.0),
        };
        let packets = buttons().ask(Does::Transfer, &menu, 0..27, 27..54);
        let [GamePacket::CustomPayload { id, data }] = &packets[..] else {
            panic!("one message");
        };
        assert_eq!(id, "clientsort:main");
        assert_eq!(data[..4], [3, 5, 27, 0]);
        assert_eq!(data[29..32], [26, 27, 27]);
        assert_eq!(data[data.len() - 2..], [53, 1]);
    }
}
