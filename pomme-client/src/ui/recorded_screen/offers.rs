//! A list of the orders in a menu's slots, each a row with what it asks for
//! on the left and what it gives on the right, as Bountiful's board has. What
//! it looks like comes from the mod's file in `modded/compat`.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_item::ItemStack;
use serde_json::Value;

use super::press::Message;
use super::{Image, RowImage, State as Screen, View, place_of};
use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::resources::ResourceId;
use crate::ui::common::{self, FONT_SIZE, SLOT_SIZE};
use crate::ui::orders::{self, Offer, Thing};
use crate::ui::pack_tooltips;
use crate::ui::text::argb32;

/// How far apart the things of a row are.
const STRIDE: f32 = 20.0;
const MAX_SLOTS: usize = 256;

/// The section `offer_lists` of a mod's file, by the menu.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    /// The menu's first slots, which hold the orders.
    slots: usize,
    /// Where the list is, how large a row is and how many it shows.
    at: [f32; 2],
    size: [f32; 2],
    rows: usize,
    /// A row's pictures, from its corner.
    row: Vec<RowImage>,
    /// What goes over them: usually, if it is the chosen one, and besides if
    /// the cursor is over another. As ARGB.
    shade: String,
    chosen: String,
    hover: String,
    /// The recording's text for a list with nothing in it.
    empty: String,
    /// What goes behind the chosen one's slot, from its corner.
    mark: RowImage,
    mark_shade: String,
    /// The scroll bar's handle at its top, and how high the bar is.
    knob: RowImage,
    bar: f32,
    /// What is behind the handle, as ARGB.
    track: String,
    choose: Vec<Message>,
    level: Option<RowLevel>,
}

/// How far the board has come, from how many orders were brought to it.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RowLevel {
    /// The menu's number that counts them.
    number: usize,
    /// How many the first level takes. After each `raise` levels, one more.
    first: i64,
    raise: i64,
    /// The filled part of the bar, all of it.
    bar: RowImage,
    /// The recording's text for no level, and where it is.
    text: String,
    at: [f32; 2],
    /// From which level on it has which colour.
    colors: Vec<(i64, String)>,
    /// Where the tooltip is, with `%level`, `%color` and `%discount`, the
    /// percentage the level is of `full`.
    tip: [f32; 4],
    tooltip: Value,
    full: f64,
}

struct Level {
    number: usize,
    first: i64,
    raise: i64,
    bar: Option<Image>,
    text: String,
    at: [f32; 2],
    colors: Vec<(i64, String)>,
    tip: [f32; 4],
    tooltip: String,
    full: f64,
}

pub struct Kind {
    slots: usize,
    at: [f32; 2],
    size: [f32; 2],
    rows: usize,
    row: Vec<Image>,
    shade: [f32; 4],
    chosen: [f32; 4],
    hover: [f32; 4],
    empty: String,
    mark: Option<Image>,
    mark_shade: [f32; 4],
    knob: Option<Image>,
    /// How far the handle goes down.
    way: f32,
    bar: [f32; 4],
    track: [f32; 4],
    choose: Vec<Message>,
    level: Option<Level>,
}

static ROWS: LazyLock<HashMap<String, Row>> =
    LazyLock::new(|| pack_tooltips::section("offer_lists").unwrap_or_default());

/// The images the lists draw, for the screens' own list of them.
pub fn textures() -> Vec<ResourceId> {
    let images = ROWS.values().flat_map(|row| {
        let level = row.level.iter().map(|level| &level.bar);
        row.row.iter().chain([&row.mark, &row.knob]).chain(level)
    });
    let id = |image: &RowImage| {
        let (namespace, path) = image.texture.split_once(':')?;
        ResourceId::from_parts(namespace, path).ok()
    };
    images.filter_map(id).collect()
}

fn color(text: &str) -> [f32; 4] {
    argb32(u32::from_str_radix(text, 16).unwrap_or(0))
}

impl Kind {
    /// The list in the menu type `name`.
    pub fn of_menu(name: &str) -> Option<&'static Self> {
        static KINDS: LazyLock<HashMap<&str, Kind>> = LazyLock::new(|| {
            let rows = ROWS.iter();
            rows.filter_map(|(name, row)| Some((name.as_str(), Kind::new(row, &mut place_of)?)))
                .collect()
        });
        KINDS.get(name)
    }

    fn new(row: &Row, place: &mut dyn FnMut(&str) -> Option<u16>) -> Option<Self> {
        let mut image = |image: &RowImage| Image::new(image.clone(), place);
        let [x, y, w, h] = row.knob.rect;
        let level = row.level.as_ref().map(|level| Level {
            number: level.number,
            first: level.first.max(1),
            raise: level.raise.max(1),
            bar: image(&level.bar),
            text: level.text.clone(),
            at: level.at,
            colors: level.colors.clone(),
            tip: level.tip,
            tooltip: level.tooltip.to_string(),
            full: level.full,
        });
        (row.slots <= MAX_SLOTS && (1..=64).contains(&row.rows)).then(|| Self {
            slots: row.slots,
            at: row.at,
            size: row.size,
            rows: row.rows,
            row: row.row.iter().filter_map(&mut image).collect(),
            shade: color(&row.shade),
            chosen: color(&row.chosen),
            hover: color(&row.hover),
            empty: row.empty.clone(),
            mark: image(&row.mark),
            mark_shade: color(&row.mark_shade),
            knob: image(&row.knob),
            way: (row.bar - h).max(1.0),
            bar: [x, y, w, row.bar],
            track: color(&row.track),
            choose: row.choose.clone(),
            level,
        })
    }

    /// The first row shown of `count`, with the handle that far down.
    fn first(&self, count: usize, knob: f32) -> usize {
        let below = count.saturating_sub(self.rows);
        (f64::from(knob) / f64::from(self.way) * below as f64).round() as usize
    }
}

impl Level {
    /// The level, how far it is to the next in percent, and its colour.
    fn of(&self, count: i64) -> (i64, i64, &str) {
        let (mut left, mut each, mut level) = (count.max(0), self.first, 0);
        while left >= each * self.raise {
            left -= each * self.raise;
            level += self.raise;
            each += 1;
        }
        level += left / each;
        let colors = self.colors.iter().rev();
        let mut colors = colors.filter(|(from, _)| level >= *from);
        let color = colors.next().map_or("white", |(_, color)| color);
        (level, left % each * 100 / each, color)
    }

    fn says(&self, level: i64, color: &str) -> String {
        let discount = format!("{:.1}", level as f64 / self.full * 100.0);
        let text = self.tooltip.replace("%level", &level.to_string());
        text.replace("%color", color)
            .replace("%discount", &discount)
    }
}

/// Of one open screen.
#[derive(Default)]
pub struct State {
    pub list: Option<&'static Kind>,
    /// The orders, by their slots, and the slots they were read from.
    offers: Vec<(usize, Offer)>,
    read: Vec<ItemStack>,
    /// The chosen one's slot, and what was in it.
    chosen: Option<(usize, ItemStack)>,
    /// How far down the handle is, and whether it is being dragged.
    knob: f32,
    dragged: bool,
}

impl From<Option<&'static Kind>> for State {
    fn from(list: Option<&'static Kind>) -> Self {
        Self {
            list,
            ..Self::default()
        }
    }
}

impl State {
    /// Whether a text of the recording isn't so now, or is drawn here.
    pub fn hides(&self, text: &str, at: [f32; 2]) -> bool {
        self.list.is_some_and(|kind| {
            let level = kind.level.as_ref();
            text == kind.empty && !self.offers.is_empty()
                || level.is_some_and(|level| level.text == text && level.at[1] == at[1])
        })
    }

    pub fn read(&mut self, slots: &[ItemStack]) {
        let Some(kind) = self.list else {
            return;
        };
        let slots = &slots[..slots.len().min(kind.slots)];
        if self.read != slots {
            let offers = slots.iter().enumerate();
            let offers = offers.filter_map(|(slot, stack)| Some((slot, orders::offer(stack)?)));
            self.offers = offers.collect();
            self.read = slots.to_vec();
        }
    }
}

impl View<'_> {
    fn shade(&mut self, rect: [f32; 4], color: [f32; 4]) {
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

    pub(super) fn offers(&mut self, state: &mut Screen, kind: &'static Kind, slots: &[ItemStack]) {
        if let Some(level) = &kind.level {
            self.level(level);
        }
        self.scroll_offers(&mut state.offers, kind);
        // The slots' own items go over this.
        if let Some((slot, stack)) = &state.offers.chosen
            && !stack.is_empty()
            && let Some(slot) = self.screen.slots.get(*slot)
        {
            let (x, y) = (slot.x, slot.y);
            if let Some(mark) = &kind.mark {
                mark.moved(x, y).push(self.elements, self.panel);
            }
            self.shade([x, y, SLOT_SIZE, SLOT_SIZE], kind.mark_shade);
        }
        let first = kind.first(state.offers.offers.len(), state.offers.knob);
        let mut pressed = None;
        let shown = state.offers.offers.iter().skip(first).take(kind.rows);
        for (at, (slot, offer)) in shown.enumerate() {
            let stack = slots.get(*slot).unwrap_or(&ItemStack::Empty);
            let chosen = state.offers.chosen.as_ref().map(|(_, stack)| stack) == Some(stack);
            let [w, h] = kind.size;
            let (x, y) = (kind.at[0], kind.at[1] + at as f32 * h);
            for image in &kind.row {
                image.moved(x, y).push(self.elements, self.panel);
            }
            let row = [x, y, w, h];
            self.shade(row, if chosen { kind.chosen } else { kind.shade });
            if self.panel.holds(self.cursor, row) {
                if !chosen {
                    self.shade(row, kind.hover);
                }
                if self.press().is_some() {
                    pressed = Some((*slot, stack.clone()));
                }
            }
            for (at, thing) in offer.needs.iter().enumerate() {
                self.thing(x + at as f32 * STRIDE + 1.0, y + 1.0, thing);
            }
            for (at, thing) in offer.gives.iter().enumerate() {
                self.thing(x + w - (at + 1) as f32 * STRIDE, y + 1.0, thing);
            }
        }
        if let Some((slot, stack)) = pressed {
            let choose = self.fill(state, Some((slot, &stack)), false);
            let choose = choose.messages(&kind.choose);
            state.outbox.extend(choose);
            state.offers.chosen = Some((slot, stack));
        }
        self.shade(kind.bar, kind.track);
        if let Some(knob) = &kind.knob {
            let knob = knob.moved(0.0, state.offers.knob);
            knob.push(self.elements, self.panel);
        }
    }

    /// Follows the wheel over the list, and the mouse on the bar.
    fn scroll_offers(&mut self, state: &mut State, kind: &Kind) {
        let count = state.offers.len();
        let [w, h] = kind.size;
        let list = [kind.at[0], kind.at[1], w, count as f32 * h];
        if self.around.wheel != 0.0 && self.panel.holds(self.cursor, list) {
            let turn = kind.way * -self.around.wheel / count.max(1) as f32;
            state.knob = (state.knob + turn.trunc()).clamp(0.0, kind.way);
        }
        if self.panel.holds(self.cursor, kind.bar) && self.press().is_some() {
            state.dragged = true;
        }
        state.dragged &= self.input.left_held || self.input.right_held || self.input.mouse_pressed;
        if state.dragged {
            let height = kind.bar[3] - kind.way;
            let y = ((self.cursor.1 - self.panel.oy) / self.panel.scale).floor();
            state.knob = (y - kind.bar[1] - (height / 2.0).floor()).clamp(0.0, kind.way);
        }
    }

    /// One thing of a row: its picture, how many, and its tooltip.
    fn thing(&mut self, x: f32, y: f32, thing: &Thing) {
        let scale = self.panel.scale;
        let size = SLOT_SIZE * scale;
        let stack = orders::turn(&thing.stacks).and_then(ItemStack::as_present);
        let [px, py, _, _] = self.panel.rect([x, y, 0.0, 0.0]);
        if let Some(stack) = stack {
            common::push_item_icon(self.elements, px, py, size, scale, stack);
        }
        let text = thing.amount.to_string();
        let width = (self.around.width)(&text, FONT_SIZE * scale);
        self.elements.push(MenuElement::Text {
            x: px + 17.0 * scale - width,
            y: py + 9.0 * scale,
            text,
            scale: FONT_SIZE * scale,
            color: thing.color,
            centered: false,
        });
        if self.panel.holds(self.cursor, [x, y, 18.0, 18.0]) {
            let own = |stack| {
                let registries = self.around.registries;
                crate::ui::chat::stack_tooltip_lines(stack, registries, false)
            };
            self.tooltip = thing.says.clone().or_else(|| stack.map(own));
        }
    }

    fn level(&mut self, level: &Level) {
        let count = self.numbers.get(level.number).copied().unwrap_or(0);
        let (reached, percent, color) = level.of(count.into());
        if let Some(bar) = &level.bar {
            let part = (percent + 1) as f32 / bar.rect[2];
            let mut bar = bar.clone();
            bar.rect[2] *= part;
            bar.uv[2] = bar.uv[0] + (bar.uv[2] - bar.uv[0]) * part;
            bar.push(self.elements, self.panel);
        }
        let says = serde_json::from_str(&level.says(reached, color));
        let says = pack_tooltips::read(&[says.unwrap_or_default()]);
        let text = serde_json::json!({"text": reached.to_string(), "color": color});
        let color = pack_tooltips::read(&[text]);
        let color = color.first().and_then(|line| line.spans.first());
        let color = color.map_or(common::WHITE, |span| span.color);
        let scale = self.panel.scale;
        let [x, y, _, _] = self.panel.rect([level.at[0], level.at[1], 0.0, 0.0]);
        let text = reached.to_string();
        let width = (self.around.width)(&text, FONT_SIZE);
        self.elements.push(MenuElement::TextFlat {
            x: x - (width / 2.0).floor() * scale,
            y,
            text,
            scale: FONT_SIZE * scale,
            color,
        });
        if self.panel.holds(self.cursor, level.tip) {
            self.tooltip = Some(says);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> Kind {
        let file = include_str!("../../../../modded/compat/bountiful.json");
        let mut file: Value = serde_json::from_str(file).unwrap();
        let row = file["offer_lists"]["bountiful:board"].take();
        let row: Row = serde_json::from_value(row).unwrap();
        Kind::new(&row, &mut |_| Some(0)).unwrap()
    }

    #[test]
    fn a_long_list_is_scrolled_by_its_handle() {
        let board = board();
        assert_eq!(board.way, 113.0);
        assert_eq!(board.first(5, 113.0), 0);
        assert_eq!(board.first(21, 0.0), 0);
        assert_eq!(board.first(21, 57.0), 7);
        assert_eq!(board.first(21, 113.0), 14);
    }

    #[test]
    fn levels_take_more_as_they_go() {
        let board = board();
        let level = board.level.as_ref().unwrap();
        assert_eq!(level.of(0), (0, 0, "white"));
        assert_eq!(level.of(-4), (0, 0, "white"));
        assert_eq!(level.of(3), (1, 50, "white"));
        // Ten for the first five, then three each.
        assert_eq!(level.of(14), (6, 33, "aqua"));
        assert_eq!(level.of(i64::from(i16::MAX)).2, "gold");
        let says: Value = serde_json::from_str(&level.says(6, "aqua")).unwrap();
        assert!(says.to_string().contains("8.0%"), "{says}");
    }

    #[test]
    fn the_empty_words_go_once_there_is_something() {
        let kind: &'static Kind = Box::leak(Box::new(board()));
        let mut state = State::from(Some(kind));
        let empty = "It's Empty! Check back soon!";
        assert!(!state.hides(empty, [15.0, 78.0]));
        assert!(state.hides("0", [185.0, 73.0]));
        state.offers.push((
            0,
            Offer {
                needs: Vec::new(),
                gives: Vec::new(),
            },
        ));
        assert!(state.hides(empty, [15.0, 78.0]));
        assert!(!State::default().hides("0", [185.0, 73.0]));
    }
}
