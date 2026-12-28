//! A panel beside a mod's screen, opened by a button on it, with upgrades to
//! switch and set, as Inmis' backpacks have. What is in it, where the item
//! keeps it and what is sent come from the mod's file in `modded/compat`.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::LazyLock;

use pomme_item::ItemStack;
use pomme_item::defaults::ItemKindExt;
use pomme_protocol::codec::Reader;
use pomme_protocol::serverbound::GamePacket;
use pomme_protocol::wire::{write_utf, write_varint};
use simdnbt::owned::{Nbt, NbtCompound, NbtList, NbtTag};

use super::{Image, State as Screen, View, place_of};
use crate::recipe_table::{item_named, old_name};
use crate::renderer::pipelines::menu_overlay::{MenuElement, TooltipLine};
use crate::resources::ResourceId;
use crate::ui::common::{self, FONT_SIZE};
use crate::ui::text::argb32;
use crate::ui::{chat, pack_tooltips};

/// The mod's own measures.
const PADDING: f32 = 6.0;
const ROW: f32 = 18.0;
const LINE: f32 = 12.0;
const TEXT: f32 = 10.0;
const SWITCH: f32 = 10.0;
const SIGN: f32 = 8.0;
const WIDTH: [f32; 2] = [80.0, 176.0];
const MARGIN: f32 = 48.0;
const TITLE: f32 = 18.0;
const COLUMNS: usize = 3;
const PER_PAGE: usize = 9;

const BACK: u32 = 0xCC2A_241E;
const CHOSEN: u32 = 0x553E_352C;
const CELL: u32 = 0x5520_2020;
const OVER: u32 = 0x66FF_FFFF;
const BRIGHT: u32 = 0xFFE0_CDB7;
const DIM: u32 = 0xFFD8_C6B2;

/// The section `upgrade_panel` of a mod's file, by the menu.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kind {
    /// The button's place, counted from the screen's right edge.
    button: [f32; 4],
    /// Translation keys: the panel's name, and the one over an upgrade's
    /// settings.
    says: String,
    settings: String,
    on: String,
    off: String,
    /// The compound of the item's tag they are kept in.
    tag: String,
    channel: String,
    message: u8,
    /// The items that have the menu; each has its own upgrades and those of
    /// all before it.
    items: Vec<(String, Vec<String>)>,
    upgrades: Vec<Upgrade>,
    /// The order the message has them in.
    order: Vec<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Upgrade {
    id: String,
    icon: String,
    /// A translation key, and with `.desc` that of its description.
    says: String,
    /// The compound it is kept in, unless it is a lone switch.
    #[serde(default)]
    tag: Option<String>,
    /// What is kept of it, in the message's order; the first switches it.
    keeps: Vec<Field>,
    #[serde(default)]
    rows: Vec<Row>,
}

#[derive(serde::Deserialize)]
struct Field {
    name: String,
    #[serde(flatten)]
    first: First,
}

/// What a field is, by what it is at first.
#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum First {
    Switch(bool),
    /// One of these, the first unless told.
    Word(Vec<String>),
    Number {
        first: i32,
        most: i32,
    },
    /// Items' names, at most this many.
    Items(usize),
}

#[derive(serde::Deserialize)]
struct Row {
    /// How far it is below the settings' name.
    at: f32,
    says: String,
    #[serde(flatten)]
    part: Part,
}

/// What a row is, with the field it sets.
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "lowercase")]
enum Part {
    Switch(String),
    Word(String),
    Number(String),
    /// Puts what can be stacked of the backpack's content into the field.
    Fill(String),
    /// The items' grid is `down` below the row.
    Items {
        of: String,
        down: f32,
    },
}

impl Row {
    fn height(&self) -> f32 {
        match self.part {
            Part::Items { down, .. } => down + ROW * (PER_PAGE / COLUMNS) as f32,
            _ => LINE,
        }
    }
}

impl Upgrade {
    /// The height of its settings, with their name.
    fn height(&self) -> f32 {
        let ends = self.rows.iter().map(|row| row.at + row.height());
        ends.reduce(f32::max).map_or(0.0, |end| LINE + end)
    }

    fn place(&self, field: &str) -> Option<usize> {
        self.keeps.iter().position(|keep| keep.name == field)
    }
}

static KINDS: LazyLock<HashMap<String, Kind>> =
    LazyLock::new(|| pack_tooltips::section("upgrade_panel").unwrap_or_default());

/// The images drawn here, for the screens' own list of them.
pub fn textures() -> Vec<ResourceId> {
    let all = KINDS.values().flat_map(|kind| {
        let icons = kind.upgrades.iter().map(|upgrade| &upgrade.icon);
        icons.chain([&kind.on, &kind.off])
    });
    let id = |name: &String| {
        let (namespace, path) = name.split_once(':')?;
        ResourceId::from_parts(namespace, path).ok()
    };
    all.filter_map(id).collect()
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Switch(bool),
    Word(usize),
    Number(i32),
    Items(Vec<String>),
}

impl Field {
    fn first(&self) -> Value {
        match &self.first {
            First::Switch(on) => Value::Switch(*on),
            First::Word(_) => Value::Word(0),
            First::Number { first, .. } => Value::Number(*first),
            First::Items(_) => Value::Items(Vec::new()),
        }
    }

    /// Its value in the compound it is kept in.
    fn read(&self, tag: Option<&NbtCompound>) -> Value {
        let told = tag.and_then(|tag| tag.get(&self.name));
        match (&self.first, told) {
            (First::Switch(_), Some(NbtTag::Byte(on))) => Value::Switch(*on != 0),
            (First::Word(words), Some(NbtTag::String(word))) => {
                let word = word.to_string().to_lowercase();
                let at = words.iter().position(|known| *known == word);
                Value::Word(at.unwrap_or(0))
            }
            (First::Number { .. }, Some(NbtTag::Int(number))) => Value::Number(*number),
            (First::Items(most), Some(NbtTag::List(NbtList::String(names)))) => {
                let names = names.iter().map(|name| name.to_string());
                Value::Items(known(names, *most))
            }
            _ => self.first(),
        }
    }
}

/// The items among `names`, each once, as the mod keeps them.
fn known(names: impl Iterator<Item = String>, most: usize) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for name in names {
        if kept.len() >= most {
            break;
        }
        if item_named(&name).is_some() && !kept.contains(&name) {
            kept.push(name);
        }
    }
    kept
}

/// Of one open screen.
#[derive(Default)]
pub struct State {
    kind: Option<&'static Kind>,
    /// The places of those it has.
    has: Vec<usize>,
    /// Every upgrade's fields.
    values: Vec<Vec<Value>>,
    /// What can be stacked of the content the backpack was opened with, which
    /// is all the mod's screen knows of it.
    content: Vec<String>,
    open: bool,
    /// The place of the one whose settings show.
    chosen: usize,
    page: usize,
    scroll: f32,
}

/// Where the panel is, from the screen's corner.
#[derive(Debug, PartialEq)]
struct Layout {
    rect: [f32; 4],
    /// The part of it that scrolls.
    top: f32,
    seen: f32,
    furthest: f32,
    list: f32,
    /// None without settings.
    settings: Option<f32>,
}

impl Layout {
    /// For a screen whose corner is at `corner` in a window `height` high, for
    /// `count` upgrades, the chosen one's settings `own` high and the highest
    /// `most`.
    fn new(corner: [f32; 2], height: f32, count: usize, [own, most]: [f32; 2], at: f32) -> Self {
        let [left, above] = corner;
        let list = count as f32 * ROW;
        let with = |more: f32| match more > 0.0 {
            true => list + PADDING + more,
            false => list,
        };
        let h = (TITLE + with(most) + PADDING).min((height - 2.0 * MARGIN).max(80.0));
        let room = (left - 26.0).max(0.0);
        let w = room.min(WIDTH[1]);
        let x = (left - w - PADDING).max(4.0);
        let mut y = ((height - h) / 2.0).floor().max(MARGIN);
        if y + h > height - MARGIN {
            y = (height - h - MARGIN).max(MARGIN);
        }
        let seen = h - TITLE - PADDING;
        let furthest = (with(own) - seen).max(0.0);
        let top = y - above + TITLE;
        let first = top - at.clamp(0.0, furthest);
        Self {
            rect: [x - left, y - above, w, h],
            top,
            seen,
            furthest,
            list: first,
            settings: (own > 0.0).then_some(first + list + PADDING),
        }
    }

    /// Where the texts begin, and the switches.
    fn columns(&self) -> [f32; 2] {
        let [x, _, w, _] = self.rect;
        [x + PADDING, x + w - PADDING - SWITCH]
    }
}

impl State {
    /// The panel of `menu`, opened with `data`, which starts with the item.
    pub fn of_menu(menu: &str, data: &[u8]) -> Self {
        let Some(kind) = KINDS.get(menu) else {
            return Self::default();
        };
        let (name, tag) = opened_with(data).unwrap_or_default();
        Self::new(kind, &name, &tag)
    }

    fn new(kind: &'static Kind, item: &str, tag: &NbtCompound) -> Self {
        let tier = kind.items.iter().position(|(name, _)| name == item);
        let tiers = &kind.items[..tier.map_or(0, |tier| tier + 1)];
        let mut own = tiers.iter().flat_map(|(_, upgrades)| upgrades);
        let all = kind.upgrades.iter().enumerate();
        let has = all.filter(|(_, upgrade)| own.clone().any(|id| *id == upgrade.id));
        let has: Vec<usize> = has.map(|(at, _)| at).collect();
        debug_assert!(own.all(|id| kind.upgrades.iter().any(|upgrade| upgrade.id == *id)));
        let kept = tag.compound(&kind.tag);
        let values = kind.upgrades.iter().map(|upgrade| {
            let from = match &upgrade.tag {
                Some(tag) => kept.and_then(|kept| kept.compound(tag)),
                None => kept,
            };
            upgrade.keeps.iter().map(|keep| keep.read(from)).collect()
        });
        Self {
            kind: Some(kind),
            chosen: has.first().copied().unwrap_or(0),
            has,
            values: values.collect(),
            content: content(tag),
            ..Self::default()
        }
    }

    fn layout(&self, kind: &Kind, corner: [f32; 2], height: f32) -> Layout {
        let own = kind.upgrades.get(self.chosen).map_or(0.0, Upgrade::height);
        let all = self.has.iter().filter_map(|&at| kind.upgrades.get(at));
        let most = all.map(Upgrade::height).fold(0.0, f32::max);
        Layout::new(corner, height, self.has.len(), [own, most], self.scroll)
    }

    fn choose(&mut self, upgrade: usize) {
        if self.chosen != upgrade {
            self.chosen = upgrade;
            self.page = 0;
            self.scroll = 0.0;
        }
    }

    /// The value of the chosen upgrade's `field`, with what it may be.
    fn field(&mut self, field: &str) -> Option<(&'static First, &mut Value)> {
        let upgrade = self.kind?.upgrades.get(self.chosen)?;
        let at = upgrade.place(field)?;
        let value = self.values.get_mut(self.chosen)?.get_mut(at)?;
        Some((&upgrade.keeps[at].first, value))
    }

    /// The next one, or by `more` for a number; whether there is one.
    fn turn(&mut self, field: &str, more: i32) -> bool {
        match self.field(field) {
            Some((First::Switch(_), Value::Switch(on))) => *on = !*on,
            Some((First::Word(words), Value::Word(at))) => *at = (*at + 1) % words.len().max(1),
            Some((First::Number { most, .. }, Value::Number(number))) => {
                *number = number.saturating_add(more).clamp(0, *most);
            }
            _ => return false,
        }
        true
    }

    /// Everything, as the mod's message has it.
    fn message(&self) -> Option<GamePacket> {
        let kind = self.kind?;
        let mut data = vec![kind.message];
        for id in &kind.order {
            let at = kind.upgrades.iter().position(|upgrade| upgrade.id == *id)?;
            for value in self.values.get(at)? {
                match value {
                    Value::Switch(on) => data.push(u8::from(*on)),
                    Value::Word(at) => write_varint(&mut data, *at as u32),
                    Value::Number(number) => write_varint(&mut data, *number as u32),
                    Value::Items(names) => {
                        write_varint(&mut data, names.len() as u32);
                        names.iter().for_each(|name| write_utf(&mut data, name));
                    }
                }
            }
        }
        Some(GamePacket::CustomPayload {
            id: kind.channel.clone(),
            data,
        })
    }
}

/// The name and tag of the stack a menu's opening data starts with.
fn opened_with(data: &[u8]) -> Option<(String, NbtCompound)> {
    let mut reader = Reader::new(data);
    if !reader.bool().ok()? {
        return None;
    }
    let number = reader.varint().ok()?;
    reader.u8().ok()?;
    let items = &pomme_modpack::active()?.registries;
    let name = items.name_of("item", number)?.to_owned();
    let mut rest = Cursor::new(&data[data.len() - reader.remaining()..]);
    match simdnbt::owned::read(&mut rest).ok()? {
        Nbt::Some(tag) => Some((name, tag.as_compound())),
        Nbt::None => Some((name, NbtCompound::new())),
    }
}

fn content(tag: &NbtCompound) -> Vec<String> {
    let Some(NbtTag::List(NbtList::Compound(stacks))) = tag.get("Inventory") else {
        return Vec::new();
    };
    let stacks = stacks.iter().filter_map(|entry| {
        let stack = entry.compound("Stack")?;
        let name = stack.string("id")?.to_string();
        let many = item_named(&name)?.max_stack_size() > 1;
        (many && stack.byte("Count").unwrap_or(0) > 0).then_some(name)
    });
    known(stacks, usize::MAX)
}

fn told(key: &str) -> &str {
    crate::lang::translate(key).unwrap_or(key)
}

impl View<'_> {
    /// The button and, once pressed, the panel, for a window `height` high.
    pub(super) fn upgrades(&mut self, state: &mut Screen, height: f32, slots: &[ItemStack]) {
        let Some(kind) = state.upgrades.kind else {
            return;
        };
        let corner = [self.panel.ox, self.panel.oy].map(|at| (at / self.panel.scale).round());
        let layout = |state: &Screen| state.upgrades.layout(kind, corner, height);
        let [x, y, w, h] = kind.button;
        let button = [self.panel.w / self.panel.scale + x, y, w, h];
        let on_button = self.panel.holds(self.cursor, button);
        let mut changed = false;
        if on_button && self.input.left_pressed && self.press().is_some() {
            state.upgrades.open = !state.upgrades.open;
        } else if state.upgrades.open && !state.upgrades.has.is_empty() {
            let place = layout(state);
            let over = self.panel.holds(self.cursor, place.rect);
            if over && self.around.wheel != 0.0 {
                let to = state.upgrades.scroll - self.around.wheel.signum() * ROW;
                state.upgrades.scroll = to.clamp(0.0, place.furthest);
            }
            let clicked = self.input.left_pressed || self.input.right_pressed;
            if over && clicked && self.press().is_some() {
                let place = layout(state);
                changed = self.pressed_upgrade(&mut state.upgrades, kind, &place, slots);
            }
        }
        if changed {
            state.outbox.extend(state.upgrades.message());
        }
        if on_button {
            self.pointer = true;
            self.area(button, OVER);
            self.explain(told(&format!("{}.tooltip", kind.says)));
        }
        if state.upgrades.open && !state.upgrades.has.is_empty() {
            let place = layout(state);
            state.upgrades.scroll = state.upgrades.scroll.clamp(0.0, place.furthest);
            self.panel_of(&mut state.upgrades, kind, &place);
        }
    }

    fn area(&mut self, rect: [f32; 4], color: u32) {
        let [x, y, w, h] = self.panel.rect(rect);
        self.elements.push(MenuElement::Rect {
            x,
            y,
            w,
            h,
            corner_radius: 0.0,
            color: argb32(color),
        });
    }

    fn says(&mut self, x: f32, y: f32, text: &str, color: u32) {
        let [x, y, _, _] = self.panel.rect([x, y, 0.0, 0.0]);
        self.elements.push(MenuElement::TextFlat {
            x,
            y,
            text: text.to_owned(),
            scale: FONT_SIZE * self.panel.scale,
            color: argb32(color),
        });
    }

    fn picture(&mut self, name: &str, rect: [f32; 4]) {
        let Some(texture) = place_of(name) else {
            return;
        };
        let uv = [0.0, 0.0, 1.0, 1.0];
        Image { texture, rect, uv }.push(self.elements, self.panel);
    }

    fn explain(&mut self, text: &str) {
        self.tooltip = Some(self.lines(text, 200.0));
    }

    /// `text` in lines no wider than `most`.
    fn lines(&self, text: &str, most: f32) -> Vec<TooltipLine> {
        let line = TooltipLine::new(text.to_owned(), common::WHITE);
        let lines = chat::wrap_spans(&line.spans, most, &|spans| {
            let widths = spans.iter();
            let widths = widths.map(|span| (self.around.width)(&span.text, FONT_SIZE));
            widths.sum()
        });
        lines.into_iter().map(TooltipLine::from_spans).collect()
    }

    /// Whether the cursor is on the text at `x`, `y`.
    fn on_text(&self, x: f32, y: f32, text: &str) -> bool {
        let width = (self.around.width)(text, FONT_SIZE);
        self.panel.holds(self.cursor, [x, y, width, TEXT])
    }

    fn panel_of(&mut self, state: &mut State, kind: &'static Kind, place: &Layout) {
        let [x, y, w, _] = place.rect;
        let [left, right] = place.columns();
        self.area(place.rect, BACK);
        self.says(left, y + PADDING, told(&kind.says), BRIGHT);
        let [cx, cy, cw, ch] = self.panel.rect([x, place.top, w, place.seen]);
        self.elements.push(MenuElement::ScissorPush {
            x: cx,
            y: cy,
            w: cw,
            h: ch,
        });
        let mut y = place.list;
        for &at in &state.has {
            let Some(upgrade) = kind.upgrades.get(at) else {
                continue;
            };
            let row = [x + 2.0, y, w - 4.0, ROW];
            if at == state.chosen {
                self.area(row, CHOSEN);
            }
            self.picture(&upgrade.icon, [left, y + 1.0, 16.0, 16.0]);
            self.says(left + 20.0, y + 5.0, told(&upgrade.says), BRIGHT);
            let on = state.values[at].first() == Some(&Value::Switch(true));
            self.switch(kind, right, y + 4.0, on);
            if self.panel.holds(self.cursor, row) {
                let mut lines = vec![TooltipLine::new(
                    told(&upgrade.says).to_owned(),
                    common::WHITE,
                )];
                let more = format!("{}.desc", upgrade.says);
                lines.extend(self.lines(told(&more), 180.0));
                self.tooltip = Some(lines);
            }
            y += ROW;
        }
        if let (Some(upgrade), Some(top)) = (kind.upgrades.get(state.chosen), place.settings) {
            let title = told(&kind.settings).replace("%s", told(&upgrade.says));
            self.says(left, top, &title, BRIGHT);
            for row in &upgrade.rows {
                let y = top + LINE + row.at;
                self.upgrade_row(state, kind, row, [left, right, y]);
            }
        }
        self.elements.push(MenuElement::ScissorPop);
    }

    fn switch(&mut self, kind: &Kind, x: f32, y: f32, on: bool) {
        let name = if on { &kind.on } else { &kind.off };
        self.picture(name, [x, y, SWITCH, SWITCH]);
    }

    fn upgrade_row(
        &mut self,
        state: &mut State,
        kind: &Kind,
        row: &'static Row,
        [left, right, y]: [f32; 3],
    ) {
        let text = row.text(state);
        let over = self.on_text(left, y, &text);
        let lit = over && matches!(row.part, Part::Fill(_));
        self.says(left, y, &text, if lit { BRIGHT } else { DIM });
        if over && !matches!(row.part, Part::Items { .. }) {
            let plain = format!("{}.tooltip", row.says);
            let tip = match (crate::lang::translate(&plain), row.word(state)) {
                (Some(tip), _) => Some(tip),
                (None, Some(word)) => {
                    crate::lang::translate(&format!("{}.{word}.tooltip", row.says))
                }
                (None, None) => None,
            };
            if let Some(tip) = tip {
                self.explain(tip);
            }
        }
        match &row.part {
            Part::Switch(field) => {
                let on = state.field(field).map(|(_, value)| value.clone());
                self.switch(kind, right, y, on == Some(Value::Switch(true)));
            }
            Part::Number(_) => {
                self.says(right - 14.0, y, "-", DIM);
                self.says(right, y, "+", DIM);
            }
            Part::Items { of, down } => {
                let Some((_, Value::Items(names))) = state.field(of) else {
                    return;
                };
                let names = names.clone();
                let pages = names.len().div_ceil(PER_PAGE).max(1);
                state.page = state.page.min(pages - 1);
                let shown = names.iter().skip(state.page * PER_PAGE);
                let mut shown = shown.map(|name| item_named(name));
                for [x, y] in cells(left, y + down) {
                    self.area([x, y, ROW, ROW], CELL);
                    if let Some(item) = shown.next().flatten() {
                        self.upgrade_item(x + 1.0, y + 1.0, &ItemStack::new(item, 1));
                    }
                }
                if pages > 1 {
                    let y = y + down - TEXT;
                    self.says(right - 12.0, y, "<", DIM);
                    self.says(right, y, ">", DIM);
                }
            }
            Part::Word(_) | Part::Fill(_) => {}
        }
    }

    /// An item in the grid, which has no tooltip and no light under the
    /// cursor.
    fn upgrade_item(&mut self, x: f32, y: f32, stack: &ItemStack) {
        let cursor = std::mem::replace(&mut self.cursor, (f32::MIN, f32::MIN));
        self.item(x, y, stack);
        self.cursor = cursor;
    }

    /// A press on the panel; whether it changed an upgrade.
    fn pressed_upgrade(
        &mut self,
        state: &mut State,
        kind: &'static Kind,
        place: &Layout,
        slots: &[ItemStack],
    ) -> bool {
        let [x, _, w, _] = place.rect;
        let [left, right] = place.columns();
        for (row, at) in state.has.clone().into_iter().enumerate() {
            let y = place.list + row as f32 * ROW;
            if !self.panel.holds(self.cursor, [x + 2.0, y, w - 4.0, ROW]) {
                continue;
            }
            let switch = [right, y + 4.0, SWITCH, SWITCH];
            if !self.panel.holds(self.cursor, switch) {
                state.choose(at);
                return false;
            }
            let Some(Value::Switch(on)) = state.values[at].first_mut() else {
                return false;
            };
            *on = !*on;
            return true;
        }
        let (Some(upgrade), Some(top)) = (kind.upgrades.get(state.chosen), place.settings) else {
            return false;
        };
        for row in &upgrade.rows {
            let y = top + LINE + row.at;
            let on = |x: f32, w: f32| self.panel.holds(self.cursor, [x, y, w, TEXT]);
            let changed = match &row.part {
                Part::Switch(field) if on(right, SWITCH) => state.turn(field, 0),
                Part::Word(field) if self.on_text(left, y, &row.text(state)) => {
                    state.turn(field, 0)
                }
                Part::Number(field) if on(right - 14.0, SIGN) => state.turn(field, -1),
                Part::Number(field) if on(right, SIGN) => state.turn(field, 1),
                Part::Fill(field) if self.on_text(left, y, told(&row.says)) => {
                    let content = state.content.clone();
                    state.page = 0;
                    match state.field(field) {
                        Some((First::Items(most), Value::Items(names))) => {
                            *names = known(content.into_iter(), *most);
                            true
                        }
                        _ => false,
                    }
                }
                Part::Items { of, down } => {
                    return self.pressed_items(state, of, [left, right, y + down], slots);
                }
                _ => continue,
            };
            return changed;
        }
        false
    }

    fn pressed_items(
        &mut self,
        state: &mut State,
        field: &str,
        [left, right, y]: [f32; 3],
        slots: &[ItemStack],
    ) -> bool {
        // What is on the cursor, or else in the slot under it.
        let under = self.screen.slots.iter().zip(slots).find(|(slot, _)| {
            let rect = [slot.x, slot.y, 16.0, 16.0];
            slot.active && self.panel.is_hovering(self.cursor, rect)
        });
        let taken = match self.cursor_item.is_empty() {
            true => under.map(|(_, stack)| stack),
            false => Some(self.cursor_item),
        };
        let taken = taken.and_then(ItemStack::as_present);
        let taken = taken.map(|data| old_name(data.kind.to_str()));
        let on = |rect| self.panel.holds(self.cursor, rect);
        let page = state.page;
        let Some((First::Items(most), Value::Items(names))) = state.field(field) else {
            return false;
        };
        let last = names.len().div_ceil(PER_PAGE).max(1) - 1;
        let page = page.min(last);
        let turned = match last > 0 {
            true if on([right - 12.0, y - TEXT, SIGN, SIGN]) => Some(page.saturating_sub(1)),
            true if on([right, y - TEXT, SIGN, SIGN]) => Some((page + 1).min(last)),
            _ => None,
        };
        if let Some(turned) = turned {
            state.page = turned;
            return false;
        }
        let cell = cells(left, y).position(|[x, y]| on([x, y, ROW, ROW]));
        let Some(at) = cell.map(|cell| page * PER_PAGE + cell) else {
            return false;
        };
        if at < names.len() {
            names.remove(at);
            return true;
        }
        match taken {
            Some(name) if !names.contains(&name) => {
                if names.len() < *most {
                    names.push(name);
                }
                true
            }
            _ => false,
        }
    }
}

/// The corners of the grid's cells.
fn cells(left: f32, top: f32) -> impl Iterator<Item = [f32; 2]> {
    (0..PER_PAGE).map(move |at| {
        let (column, row) = (at % COLUMNS, at / COLUMNS);
        [left + column as f32 * ROW, top + row as f32 * ROW]
    })
}

impl Row {
    fn word(&self, state: &mut State) -> Option<&'static str> {
        let Part::Word(field) = &self.part else {
            return None;
        };
        match state.field(field)? {
            (First::Word(words), Value::Word(at)) => words.get(*at).map(String::as_str),
            _ => None,
        }
    }

    fn text(&self, state: &mut State) -> String {
        let name = told(&self.says);
        if let Part::Number(field) = &self.part
            && let Some((_, Value::Number(number))) = state.field(field)
        {
            return format!("{name}: {number}");
        }
        let Some(word) = self.word(state) else {
            return name.to_owned();
        };
        let word = format!("{}.{word}", self.says);
        match name.contains("%s") {
            true => name.replace("%s", told(&word)),
            false => format!("{name}: {}", told(&word)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inmis() -> &'static Kind {
        let mut files = crate::compat::FILES.iter();
        let (_, json) = files.find(|(name, _)| *name == "inmis").unwrap();
        let mut file: serde_json::Value = serde_json::from_str(json).unwrap();
        let kind = file["upgrade_panel"]["inmis:backpack"].take();
        Box::leak(Box::new(serde_json::from_value(kind).unwrap()))
    }

    fn names(state: &State) -> Vec<&str> {
        let kind = state.kind.unwrap();
        let has = state.has.iter().map(|&at| kind.upgrades[at].id.as_str());
        has.collect()
    }

    #[test]
    fn a_backpack_has_the_upgrades_of_the_lesser_ones() {
        let of = |item: &str| State::new(inmis(), item, &NbtCompound::new());
        assert!(of("inmis:baby_backpack").has.is_empty());
        assert!(of("minecraft:stone").has.is_empty());
        let gilded = of("inmis:gilded_backpack");
        let want = ["funnelling", "quiverlink", "farmhand", "seedflow"];
        assert_eq!(names(&gilded), want);
        assert_eq!(of("inmis:endless_backpack").has.len(), 10);
        let heights = inmis().upgrades.iter().map(Upgrade::height);
        let want = [102.0, 24.0, 0.0, 36.0, 36.0, 0.0, 0.0, 0.0, 100.0, 112.0];
        assert_eq!(heights.collect::<Vec<_>>(), want);
    }

    #[test]
    fn the_panel_stands_where_the_mod_puts_it() {
        // An endless backpack in a window of 640 by 360.
        let at = |scroll| Layout::new([177.0, 68.0], 360.0, 10, [102.0, 112.0], scroll);
        let place = at(0.0);
        assert_eq!(place.rect, [-157.0, -20.0, 151.0, 264.0]);
        assert_eq!((place.top, place.seen), (-2.0, 240.0));
        assert_eq!((place.list, place.settings), (-2.0, Some(184.0)));
        assert_eq!(place.furthest, 48.0);
        assert_eq!(at(900.0).list, -50.0);
        // One with few, and no settings.
        let place = Layout::new([231.0, 113.0], 360.0, 3, [0.0, 0.0], 0.0);
        assert_eq!(place.rect, [-182.0, 28.0, 176.0, 78.0]);
        assert_eq!((place.settings, place.furthest), (None, 0.0));
        // A narrow window has it over the screen.
        let place = Layout::new([8.0, 10.0], 100.0, 3, [0.0, 0.0], 0.0);
        assert_eq!(place.rect[0] + 8.0, 4.0);
    }

    #[test]
    fn what_was_kept_is_read_and_sent() {
        let string = |text: &str| NbtTag::String(text.into());
        let mut funnel = NbtCompound::new();
        funnel.insert("enabled", NbtTag::Byte(1));
        funnel.insert("mode", string("disallow"));
        let filters = ["minecraft:stone", "no:such", "minecraft:stone"];
        let filters = filters.map(|name| name.into()).to_vec();
        funnel.insert("filters", NbtTag::List(NbtList::String(filters)));
        let mut kept = NbtCompound::new();
        kept.insert("funnelling", NbtTag::Compound(funnel));
        let mut tag = NbtCompound::new();
        tag.insert("Augments", NbtTag::Compound(kept));
        let mut state = State::new(inmis(), "inmis:endless_backpack", &tag);
        let sent = |state: &State| match state.message() {
            Some(GamePacket::CustomPayload { id, data }) => {
                assert_eq!(id, "inmis:main");
                data
            }
            _ => panic!("no message"),
        };
        let mut want = vec![1, 1, 1, 1, 15];
        want.extend(b"minecraft:stone");
        want.extend([1, 0]);
        want.extend([0, 1, 1]);
        want.extend([0, 7, 1]);
        want.extend([0, 0, 0, 0]);
        want.extend([1, 1, 1, 0, 0]);
        want.extend([0, 1, 1, 0]);
        assert_eq!(sent(&state), want);
        assert!(state.turn("mode", 0));
        assert_eq!(sent(&state)[2], 0);
        assert!(!state.turn("minimum_light", 1));
        state.choose(3);
        for _ in 0..20 {
            assert!(state.turn("minimum_light", 1));
        }
        assert_eq!(state.values[3][1], Value::Number(15));
    }
}
