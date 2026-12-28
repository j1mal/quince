//! What a mod's screen has around its list to choose from, as Chipped's
//! workbenches do: a search, a preview of the chosen block, and a button that
//! with shift does it to all. It comes from the mod's file in `modded/compat`.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_item::ItemStack;

use super::press::Message;
use super::{State as Screen, View, choices};
use crate::player::inventory::item_resource_name;
use crate::renderer::pipelines::menu_overlay::{MenuElement, TooltipLine};
use crate::ui::common::{self, SLOT_SIZE, SLOT_STRIDE};
use crate::ui::pack_tooltips;
use crate::ui::text::{TextSpan, argb32};
use crate::ui::text_edit::TextFieldState;

/// An item icon is a block this much smaller, turned as the preview has it.
const ICON_BLOCK: f32 = 0.625;
const NOWHERE: (f32, f32) = (f32::MIN, f32::MIN);

/// The section `choice_tools` of a mod's file, by the menu.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kind {
    /// Where the search is, and how many letters it takes.
    search: [f32; 4],
    letters: usize,
    /// How far the list moves with a notch of the wheel, how high its window
    /// is for that, where it is cut off, and between which heights it can be
    /// pointed at.
    step: f32,
    window: f32,
    clip: [f32; 4],
    reach: [f32; 2],
    /// What goes over the inventory's slots, as ARGB: the stack picked, others
    /// of its item, and the rest.
    picked: String,
    same: String,
    other: String,
    craft: Craft,
    preview: Preview,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Craft {
    rect: [f32; 4],
    /// Its text in the recording, by where it is, and what it is with shift: a
    /// translation key.
    text: [f32; 2],
    all: String,
    send: Vec<Message>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    /// The middle of the first block, and how long a block's edge is.
    at: [f32; 2],
    edge: f32,
    modes: Vec<Mode>,
    /// The mode it starts with.
    first: usize,
}

/// The blocks shown, and by how much they are moved.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Mode {
    button: [f32; 4],
    /// A translation key.
    tip: String,
    shift: [f32; 2],
    /// From the furthest to the nearest.
    blocks: Vec<[f32; 3]>,
}

/// Of one open screen.
pub struct State {
    pub kind: Option<&'static Kind>,
    search: TextFieldState,
    /// The search shows once something was picked.
    open: bool,
    pub typing: bool,
    /// How far the list is scrolled, in pixels.
    scroll: f32,
    mode: usize,
    /// What was chosen: the search may hide it.
    chosen: ItemStack,
}

impl Default for State {
    fn default() -> Self {
        Self {
            kind: None,
            search: TextFieldState::new(0),
            open: false,
            typing: false,
            scroll: 0.0,
            mode: 0,
            chosen: ItemStack::Empty,
        }
    }
}

impl State {
    pub fn of_menu(name: &str) -> Self {
        static KINDS: LazyLock<HashMap<String, Kind>> =
            LazyLock::new(|| pack_tooltips::section("choice_tools").unwrap_or_default());
        let Some(kind) = KINDS.get(name) else {
            return Self::default();
        };
        Self {
            kind: Some(kind),
            search: TextFieldState::new(kind.letters),
            mode: kind.preview.first,
            ..Self::default()
        }
    }

    /// The player clicked on the slot with `stack`, which then is the chosen
    /// one as well.
    pub fn pick(&mut self, stack: &ItemStack) {
        self.open = !stack.is_empty();
        self.typing &= self.open;
        self.scroll = 0.0;
        self.chosen = single(stack);
    }

    /// Leaves what the search finds.
    pub fn find(&self, list: &mut Vec<ItemStack>) {
        let wanted = self.search.value().to_lowercase();
        if self.kind.is_some() && !wanted.trim().is_empty() {
            list.retain(|stack| {
                let name = stack.as_present().map(common::item_display_name);
                name.is_some_and(|name| name.to_lowercase().contains(&wanted))
            });
        }
    }

    /// What the recording's text at `at` says instead, with shift held.
    pub fn says(&self, at: [f32; 2], shift: bool) -> Option<&'static str> {
        let craft = &self.kind.filter(|_| shift)?.craft;
        let all = craft.all.as_str();
        (at == craft.text).then(|| crate::lang::translate(all).unwrap_or(all))
    }
}

fn single(stack: &ItemStack) -> ItemStack {
    let mut stack = stack.clone();
    if let ItemStack::Present(data) = &mut stack {
        data.count = 1;
    }
    stack
}

fn same_item(a: &ItemStack, b: &ItemStack) -> bool {
    match (a.as_present(), b.as_present()) {
        (Some(a), Some(b)) => a.kind == b.kind,
        _ => false,
    }
}

impl Kind {
    /// How far a list of `count` can be scrolled.
    fn furthest(&self, count: usize, columns: usize) -> f32 {
        (count.div_ceil(columns) as f32 * SLOT_STRIDE - self.window).max(0.0)
    }
}

impl Preview {
    /// The middles of the mode's blocks.
    fn places(&self, mode: &Mode) -> impl Iterator<Item = [f32; 2]> {
        // Seen from the north east and 30 degrees above.
        let (aside, rise) = (self.edge * 0.5_f32.sqrt(), self.edge * 0.75_f32.sqrt());
        let [x, y] = [self.at[0] + mode.shift[0], self.at[1] + mode.shift[1]];
        mode.blocks.iter().map(move |[east, up, south]| {
            [
                x - (east + south) * aside,
                y - up * rise - (south - east) * aside / 2.0,
            ]
        })
    }
}

impl View<'_> {
    /// Draws the list and what is around it, for what is in the slot `picked`.
    pub(super) fn tools(
        &mut self,
        state: &mut Screen,
        kind: &'static Kind,
        slots: &[ItemStack],
        made: &[ItemStack],
    ) {
        let picked = state.choices.pointed;
        let stack = picked.and_then(|at| slots.get(at));
        let stack = stack.unwrap_or(&ItemStack::Empty);
        if stack.is_empty() {
            // It may have gone since.
            state.tools.chosen = ItemStack::Empty;
        } else if !state.tools.chosen.is_empty() {
            self.marks(kind, slots, picked);
        }
        self.preview(state, kind);
        if state.tools.open {
            self.look_for(state, kind);
        }
        if let Some(choices) = self.screen.choices.as_ref().filter(|_| !made.is_empty()) {
            self.grid(state, kind, choices, made);
        }
        if self.panel.holds(self.cursor, kind.craft.rect) {
            self.pointer = true;
            if self.input.left_pressed && self.press().is_some() {
                state.pressed = true;
                state.tools.typing = false;
                if !stack.is_empty() {
                    if !state.tools.chosen.is_empty() {
                        let chosen = Some((0, &state.tools.chosen));
                        let send = self.fill(state, chosen, false);
                        let send = send.messages(&kind.craft.send);
                        state.outbox.extend(send);
                    }
                    // The mod forgets what was picked, and so does its server.
                    state.choices.pointed = None;
                    state.tools.chosen = ItemStack::Empty;
                    state.tools.scroll = 0.0;
                }
            }
        }
    }

    fn marks(&mut self, kind: &Kind, slots: &[ItemStack], picked: Option<usize>) {
        let color = |text: &str| argb32(u32::from_str_radix(text, 16).unwrap_or(0));
        let [chosen, same, other] = [&kind.picked, &kind.same, &kind.other].map(|c| color(c));
        let stack = picked.and_then(|at| slots.get(at));
        for (at, slot) in self.screen.slots.iter().enumerate() {
            let alike = stack
                .zip(slots.get(at))
                .is_some_and(|(a, b)| same_item(a, b));
            let color = match (Some(at) == picked, alike) {
                (true, _) => chosen,
                (_, true) if self.input.shift => chosen,
                (_, true) => same,
                _ => other,
            };
            let edge = SLOT_SIZE + 2.0;
            let rect = [slot.x - 1.0, slot.y - 1.0, edge, edge];
            let [x, y, w, h] = self.panel.rect(rect);
            self.elements.push(MenuElement::Rect {
                x,
                y,
                w,
                h,
                corner_radius: 0.0,
                color,
            });
        }
    }

    fn preview(&mut self, state: &mut Screen, kind: &'static Kind) {
        let preview = &kind.preview;
        for (at, mode) in preview.modes.iter().enumerate() {
            let over = self.panel.holds(self.cursor, mode.button);
            if over {
                let tip = crate::lang::translate(&mode.tip).unwrap_or(&mode.tip);
                let span = TextSpan::new(tip.to_owned(), common::WHITE);
                self.tooltip = Some(vec![TooltipLine::from_spans(vec![span])]);
            }
            if over && self.input.left_pressed && self.press().is_some() {
                state.tools.mode = at;
                state.tools.typing = false;
                state.pressed = true;
            }
        }
        let Some(mode) = preview.modes.get(state.tools.mode) else {
            return;
        };
        let Some(data) = state.tools.chosen.as_present() else {
            return;
        };
        let name = item_resource_name(data.kind);
        // One with a flat icon has no block to put beside others.
        let places: Vec<_> = match (self.around.solid)(&name) {
            true => preview.places(mode).collect(),
            false => vec![preview.at],
        };
        let size = preview.edge / ICON_BLOCK;
        for [x, y] in places {
            let rect = [x - size / 2.0, y - size / 2.0, size, size];
            let rect = self.panel.rect(rect);
            common::push_item_glyph(self.elements, rect, name.clone(), Some(data), None);
        }
    }

    fn look_for(&mut self, state: &mut Screen, kind: &'static Kind) {
        let around = self.around;
        let width = |text: &str| (around.width)(text, common::FONT_SIZE);
        let [x, _, w, _] = kind.search;
        let over = self.panel.holds(self.cursor, kind.search);
        let tools = &mut state.tools;
        if over && self.input.left_pressed && self.press().is_some() {
            tools.typing = true;
            tools.search.set_focused(true);
            let along = (self.cursor.0 - self.panel.rect([x, 0.0, 0.0, 0.0])[0]) / self.panel.scale;
            let at = tools.search.pos_from_click(along, w, &width);
            let shift = self.input.shift;
            tools.search.on_click(at, shift, w, &width);
        }
        if tools.typing && self.typed(&mut tools.search, w) {
            // The list is made anew with the next frame.
            tools.scroll = 0.0;
        }
        self.field(&tools.search, kind.search, tools.typing);
    }

    fn grid(
        &mut self,
        state: &mut Screen,
        kind: &'static Kind,
        choices: &'static choices::Choices,
        made: &[ItemStack],
    ) {
        let layout = choices.layout(made.len());
        let columns = layout.columns();
        let furthest = kind.furthest(made.len(), columns);
        let to = state.tools.scroll - self.around.wheel * kind.step;
        state.tools.scroll = to.clamp(0.0, furthest);
        let [left, top] = layout.cells[0];
        let rows = made.len().div_ceil(columns);
        let rows = rows.max(layout.cells.len().div_ceil(columns));
        let [x, y, w, h] = self.panel.rect(kind.clip);
        self.elements.push(MenuElement::ScissorPush { x, y, w, h });
        let cursor = self.cursor;
        let [_, low, _, high] = self.panel.rect([0.0, kind.reach[0], 0.0, kind.reach[1]]);
        if !(low..=low + high).contains(&cursor.1) {
            self.cursor = NOWHERE;
        }
        for row in 0..rows {
            let y = top + row as f32 * SLOT_STRIDE - state.tools.scroll;
            if y + SLOT_STRIDE < kind.clip[1] || y > kind.clip[1] + kind.clip[3] {
                continue;
            }
            for column in 0..columns {
                let x = left + column as f32 * SLOT_STRIDE;
                for image in &layout.cell[0] {
                    image.moved(x, y).push(self.elements, self.panel);
                }
                let Some(stack) = made.get(row * columns + column) else {
                    self.item(x, y, &ItemStack::Empty);
                    continue;
                };
                self.item(x, y, stack);
                let over = self.panel.is_hovering(self.cursor, [x, y, 16.0, 16.0]);
                if over && self.input.left_pressed && self.press().is_some() {
                    state.tools.chosen = single(stack);
                    state.tools.typing = false;
                    state.pressed = true;
                }
            }
        }
        self.cursor = cursor;
        self.elements.push(MenuElement::ScissorPop);
    }
}

#[cfg(test)]
mod tests {
    use pomme_registry::builtin::ItemKind;

    use super::*;

    fn chipped() -> Kind {
        let files = crate::compat::FILES.iter();
        let (_, json) = files.clone().find(|(name, _)| *name == "chipped").unwrap();
        let mut file: serde_json::Value = serde_json::from_str(json).unwrap();
        serde_json::from_value(file["choice_tools"]["chipped:workbench"].take()).unwrap()
    }

    #[test]
    fn the_preview_stands_where_the_mod_puts_it() {
        let kind = chipped();
        assert_eq!(kind.preview.modes.len(), 4);
        let places = |mode: usize| -> Vec<[i32; 2]> {
            let places = kind.preview.places(&kind.preview.modes[mode]);
            places.map(|at| at.map(|v| v.round() as i32)).collect()
        };
        assert_eq!(places(0), [[45, 62]]);
        // To the north is right and down, up is up.
        assert_eq!(places(1), [[31, 55], [45, 62], [59, 69]]);
        assert_eq!(places(2), [[45, 79], [45, 62], [45, 45]]);
        assert_eq!(places(3), [[38, 67], [52, 74], [38, 50], [52, 57]]);
    }

    #[test]
    fn a_list_is_searched_and_scrolled() {
        let kind = Box::leak(Box::new(chipped()));
        assert_eq!(kind.furthest(54, 9), 0.0);
        assert_eq!(kind.furthest(55, 9), 18.0);
        let mut state = State {
            kind: Some(kind),
            search: TextFieldState::new(kind.letters),
            ..State::default()
        };
        let all = [ItemKind::Stone, ItemKind::Sandstone, ItemKind::Apple];
        let all = all.map(|kind| ItemStack::new(kind, 1)).to_vec();
        let found = |state: &State| {
            let mut list = all.clone();
            state.find(&mut list);
            list.len()
        };
        assert_eq!(found(&state), 3);
        let missing = "no such block";
        state.search.set_value(missing, 115.0, &|_| 1.0);
        assert_eq!(found(&state), 0);
        state.search.set_value(" ", 115.0, &|_| 1.0);
        assert_eq!(found(&state), 3);
    }

    #[test]
    fn picking_a_stack_chooses_it() {
        let mut state = State::default();
        state.pick(&ItemStack::new(ItemKind::Stone, 12));
        assert!(state.open);
        assert_eq!(state.chosen, ItemStack::new(ItemKind::Stone, 1));
        state.typing = true;
        state.pick(&ItemStack::Empty);
        assert!(!state.open && !state.typing && state.chosen.is_empty());
    }
}
