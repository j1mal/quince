//! What the server says about an LDLib screen, and what clicks answer. A
//! message is about one widget: the numbers of the children that lead there,
//! what it is about, and the widget's own data.

use std::collections::HashMap;

use pomme_protocol::codec::Reader;
use pomme_protocol::serverbound::GamePacket;
use pomme_protocol::wire::write_varint;
use serde_json::Value;

use super::finds::{self, Channel, Land};
use super::scene::Scene;
use super::{Kind, Screen, Spans, Widget, spans};
use crate::net::NetworkEvent;
use crate::position::BlockPos;
use crate::ui::text::argb32;
use crate::ui::text_edit::TextFieldState;
use crate::world::block::model::Direction;
use crate::world::block::synced::named_nbt;

const CHANNEL: &str = "ldlib:networking";
/// The messages' numbers in [`CHANNEL`].
const OPEN: u8 = 0;
const UPDATE: u8 = 1;
const ACTION: u8 = 4;
/// What says that the message is for a child.
const CHILD: i32 = 1;
/// What says that a child's first message follows.
const NEW_CHILD: i32 = 2;
/// The kind of screen a machine opens, whose data starts with its block.
const MACHINE: &str = "gtceu:machine";
/// That of a cover, whose data goes on with its side.
const COVER: &str = "gtceu:cover";
/// What an ender link calls the list of its channels.
const CHANNELS: i32 = 101;
const HELD: &str = "ldlib:held_item";
const MAX_NAME: usize = 256;
const MAX_TEXT: usize = 262_144;
const MAX_LINES: usize = 1024;

#[derive(Debug)]
pub enum Message {
    /// A screen opens; `block` is `None` for one that is no machine's.
    Open {
        menu: i32,
        block: Option<BlockPos>,
        /// The side of the block, if the screen is of its cover there.
        side: Option<Direction>,
        /// The hand that holds the item, if the screen is an item's.
        hand: Option<u8>,
        data: Vec<u8>,
    },
    Update {
        menu: i32,
        data: Vec<u8>,
    },
}

/// The event for a `custom_payload`, if it is LDLib's about a screen.
pub fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    let mut data = Reader::new(payload);
    if data.utf(MAX_NAME).ok()? != CHANNEL {
        return None;
    }
    let message = match data.u8().ok()? {
        OPEN => open(&mut data),
        UPDATE => update(&mut data),
        _ => return None,
    };
    let event = message.map(|message| NetworkEvent::LdlibScreen(Box::new(message)));
    Some(event.map_err(|error| error.to_string()))
}

fn open(data: &mut Reader) -> Result<Message, pomme_protocol::codec::DecodeError> {
    let length = data.varint()? as usize;
    let bytes = data.bytes(length)?;
    let kind = data.utf(MAX_NAME)?;
    let (machine, cover) = (kind == MACHINE, kind == COVER);
    let menu = data.var_i32()?;
    let mut inner = Reader::new(bytes);
    let (mut block, mut side) = (None, None);
    if machine || cover {
        let (x, y, z) = inner.block_pos()?;
        block = Some(BlockPos::new(x, y, z));
    }
    if cover {
        side = Direction::VALUES.get(inner.varint()? as usize).copied();
    }
    let hand = match kind == HELD {
        true => Some(inner.varint()?.min(1) as u8),
        false => None,
    };
    let data = bytes[inner.pos()..].to_vec();
    Ok(Message::Open {
        menu,
        block,
        side,
        hand,
        data,
    })
}

fn update(data: &mut Reader) -> Result<Message, pomme_protocol::codec::DecodeError> {
    let length = data.varint()? as usize;
    let bytes = data.bytes(length)?.to_vec();
    let menu = data.var_i32()?;
    Ok(Message::Update { menu, data: bytes })
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Fluid {
    pub name: String,
    pub amount: u64,
}

/// What the server last said of one widget.
#[derive(Clone, Default)]
pub(super) struct Shows {
    /// What may be written in it.
    pub limits: Option<super::limits::Limits>,
    pub hidden: bool,
    pub progress: f32,
    pub lines: Vec<Spans>,
    pub on: bool,
    pub chosen: u32,
    pub fluid: Option<Fluid>,
    pub capacity: u64,
}

/// An open screen.
pub struct State {
    pub(super) shows: Vec<Shows>,
    /// How many are on the cursor, if a tank just changed that.
    pub cursor_count: Option<i32>,
    pub outbox: Vec<GamePacket>,
    /// Something was pressed, for its sound.
    pub pressed: bool,
    /// The page to turn to, and those that led here.
    pub(super) turn: Option<usize>,
    /// The screen in another form, which this is the state of already.
    pub next: Option<&'static Screen>,
    /// The filter whose controls are shown was in its slot.
    pub(super) filter_seen: bool,
    pub(super) before: Vec<usize>,
    /// What pages show that another took the place of. The server says it only
    /// once.
    pub(super) aside: HashMap<usize, Vec<Shows>>,
    /// The side button that is folded out.
    pub(super) open: Option<usize>,
    /// How far each scrolled group is, by its place.
    pub(super) scrolled: HashMap<usize, f32>,
    /// The field that is typed into.
    pub(super) typing: Option<(usize, TextFieldState)>,
    /// The machine whose screen it is, and how a page shows it.
    pub block: Option<BlockPos>,
    /// The side of it with the cover whose screen it is.
    pub side: Option<Direction>,
    pub scene: Scene,
    /// Which value the field has that a widget's picture goes by.
    pub looks: HashMap<usize, usize>,
    /// What a prospector has found, and how the player stands.
    pub(super) land: Land,
    pub yaw: f32,
    /// An ender link's channels, whether they are shown, and the chosen one.
    pub(super) channels: Vec<Channel>,
    pub(super) listed: bool,
    pub(super) channel: Option<String>,
    /// The numbers in the machine's fields that the screen shows.
    pub fields: HashMap<String, i32>,
    /// Why the machine waits, if it does.
    pub waits: Option<Vec<super::Spans>>,
}

impl State {
    /// The screen as it opens with `data`.
    pub fn new(screen: &Screen, data: &[u8]) -> Self {
        let mut state = Self::empty(screen);
        let mut data = Reader::new(data);
        // The first messages follow each other without a length, so a screen
        // that isn't quite the recorded one can only be read up to there.
        if state.first(screen, 0, &mut data).is_none() || data.remaining() > 0 {
            tracing::warn!(
                "An LDLib screen isn't as the pack has it: {} bytes left",
                data.remaining()
            );
        }
        state
    }

    pub(super) fn empty(screen: &Screen) -> Self {
        let shows = screen.widgets.iter().map(|widget| Shows {
            hidden: widget.hidden,
            limits: widget.limits.clone(),
            ..Shows::default()
        });
        Self {
            shows: shows.collect(),
            cursor_count: None,
            outbox: Vec::new(),
            pressed: false,
            turn: None,
            next: None,
            filter_seen: false,
            before: Vec::new(),
            aside: HashMap::new(),
            open: None,
            scrolled: HashMap::new(),
            typing: None,
            block: None,
            side: None,
            scene: Scene::default(),
            looks: HashMap::new(),
            land: Land::default(),
            yaw: 0.0,
            channels: Vec::new(),
            listed: false,
            channel: None,
            fields: HashMap::new(),
            waits: None,
        }
    }

    /// Whether the keyboard belongs to a field.
    pub fn typing(&self) -> bool {
        self.typing.is_some()
    }

    /// The page that was asked for since the last time, with nothing on it
    /// yet: the server sends what its widgets show. Only one that was put aside
    /// is as it was.
    pub fn turned(&mut self, screen: &Screen) -> Option<&'static Screen> {
        let next = screen.page(self.turn.take()?)?;
        let before = std::mem::take(&mut self.before);
        let outbox = std::mem::take(&mut self.outbox);
        let pressed = self.pressed;
        let mut aside = std::mem::take(&mut self.aside);
        let shows = aside.remove(&next.page);
        let shows = shows.filter(|shows| shows.len() == next.widgets.len());
        let empty = Self::empty(next);
        *self = Self {
            shows: shows.unwrap_or(empty.shows),
            aside,
            block: self.block,
            side: self.side,
            scene: self.scene.again(),
            before,
            outbox,
            pressed,
            ..empty
        };
        Some(next)
    }

    /// Shows what only shows beside an item pipe; `pipe` says whether one is
    /// at the cover's own block, or else where it puts items.
    pub fn beside_pipes(&mut self, screen: &Screen, pipe: impl Fn(bool) -> bool) {
        for (at, switch) in screen.beside_pipes() {
            let own = self.shows.get(switch).is_some_and(|switch| switch.on);
            if let Some(shows) = self.shows.get_mut(at) {
                shows.hidden = !pipe(own);
            }
        }
    }

    /// Goes to a page as GregTech's frame does, which remembers the way.
    pub(super) fn go(&mut self, from: usize, to: usize) {
        if to == 0 {
            self.before.clear();
        } else if self.before.last() == Some(&to) {
            self.before.pop();
        } else {
            self.before.push(from);
        }
        self.turn = Some(to);
    }

    /// Shows and hides what goes with the value that a selector's button has.
    pub(super) fn choose(&mut self, widget: &Widget, value: u32) {
        for (at, limits) in widget.limited.get(value as usize).into_iter().flatten() {
            if let Some(shows) = self.shows.get_mut(*at) {
                shows.limits = Some(limits.clone());
            }
        }
        let shows = widget.shows.get(value as usize);
        for (hidden, places) in [false, true].into_iter().zip(shows.into_iter().flatten()) {
            for &at in places {
                if let Some(shows) = self.shows.get_mut(at) {
                    shows.hidden = hidden;
                }
            }
        }
    }

    pub(super) fn first(&mut self, screen: &Screen, at: usize, data: &mut Reader) -> Option<()> {
        let widget = screen.widgets.get(at)?;
        // It says nothing for its children.
        if matches!(widget.kind, Kind::Modes) {
            self.shows.get_mut(at)?.chosen = data.varint().ok()?;
            return Some(());
        }
        for &child in &widget.children {
            if !screen.widgets.get(child)?.client {
                self.first(screen, child, data)?;
            }
        }
        let shows = self.shows.get_mut(at)?;
        match &widget.kind {
            Kind::Progress(_) => shows.progress = progress(data)?,
            Kind::Label { color, .. } => {
                shows.lines = match data.bool().ok()? {
                    true => vec![component(data, *color)?],
                    false => plain(data, *color)?,
                }
            }
            Kind::Lines { .. } => shows.lines = components(data)?,
            Kind::Field { color, .. } => shows.lines = plain(data, *color)?,
            Kind::NamedGroup | Kind::Selector => shows.lines = plain(data, argb32(u32::MAX))?,
            Kind::CountedGroup => {
                shows.chosen = data.i32().ok()?.try_into().ok()?;
            }
            Kind::Tank { .. } => {
                if data.bool().ok()? {
                    shows.capacity = data.varlong().ok()?;
                    shows.fluid = fluid(data)?;
                }
            }
            Kind::Switch { .. } => shows.on = flag(data)?,
            Kind::Drawn(_) => {
                if data.bool().ok()? {
                    shows.lines = vec![component(data, super::WHITE)?];
                }
            }
            Kind::Cycle { .. } => {
                let value = data.varint().ok()?;
                shows.chosen = value;
                self.choose(widget, value);
            }
            Kind::Shown { .. } => shows.hidden = !data.bool().ok()?,
            Kind::Side(side) if side.states.is_some() => shows.on = data.bool().ok()?,
            Kind::Chart(_) => self.land = Land::opened(data)?,
            Kind::Unknown => return None,
            _ => {}
        }
        Some(())
    }

    pub fn update(&mut self, screen: &Screen, data: &[u8]) {
        if self.change(screen, data).is_none() {
            tracing::debug!("A change of an LDLib screen can't be read");
        }
    }

    fn change(&mut self, screen: &Screen, data: &[u8]) -> Option<()> {
        let mut data = Reader::new(data);
        let mut at = 0;
        // Each round goes one deeper into the tree.
        let (widget, about) = loop {
            let widget = screen.widgets.get(at)?;
            let about = data.var_i32().ok()?;
            if !matches!(about, CHILD | NEW_CHILD) || !widget.is_group() {
                break (widget, about);
            }
            let number = data.varint().ok()? as usize;
            let child = widget.children.get(number).copied();
            // A page that was turned to, a part at a time, or a filter.
            if about == NEW_CHILD {
                let rest = data.bytes(data.remaining()).ok()?;
                let mut own = self.moved(screen, screen);
                let mut data = Reader::new(rest);
                let read = child.and_then(|child| own.first(screen, child, &mut data));
                if read.is_some() && data.remaining() == 0 {
                    return self.first(screen, child?, &mut Reader::new(rest));
                }
                let filled = self.refill(screen, at, number, rest);
                return filled.or_else(|| self.first(screen, child?, &mut Reader::new(rest)));
            }
            at = child?;
        };
        let shows = self.shows.get_mut(at)?;
        match (&widget.kind, about) {
            (Kind::Progress(_), 0) => shows.progress = progress(&mut data)?,
            (Kind::Progress(_), 1) => shows.lines = components(&mut data)?,
            (Kind::Modes, 0) => shows.chosen = data.varint().ok()?,
            (Kind::Label { color, .. }, -1) => shows.lines = plain(&mut data, *color)?,
            (Kind::Label { color, .. }, -2) => {
                shows.lines = vec![component(&mut data, *color)?];
            }
            (Kind::Lines { .. }, 1) => shows.lines = components(&mut data)?,
            (Kind::Field { color, .. }, 1) => shows.lines = plain(&mut data, *color)?,
            (Kind::NamedGroup | Kind::Selector, 3) => {
                shows.lines = plain(&mut data, argb32(u32::MAX))?
            }
            (Kind::Tank { .. }, 0) => shows.capacity = data.varlong().ok()?,
            (Kind::Tank { .. }, 1) => shows.fluid = None,
            (Kind::Tank { .. }, 2) => shows.fluid = fluid(&mut data)?,
            (Kind::Tank { .. }, 3) => {
                let amount = data.varlong().ok()?;
                shows.fluid.as_mut()?.amount = amount;
            }
            (Kind::Tank { .. }, 4) => self.cursor_count = Some(data.var_i32().ok()?),
            (Kind::Switch { .. }, 2) => shows.on = data.bool().ok()?,
            (Kind::Drawn(_), -1) => shows.lines = vec![component(&mut data, super::WHITE)?],
            (Kind::Cycle { .. }, 1) => {
                let value = data.varint().ok()?;
                shows.chosen = value;
                self.choose(widget, value);
            }
            (Kind::Chart(chart), -1) => {
                let rest = data.bytes(data.remaining()).ok()?;
                self.land.add(chart.radius, rest)?;
            }
            (Kind::Channels { .. }, CHANNELS) => self.channels = finds::channels(&mut data)?,
            (Kind::Shown { .. }, 1) => shows.hidden = !data.bool().ok()?,
            (Kind::Side(side), 0) if side.states.is_some() && data.varint().ok()? == 0 => {
                shows.on = data.bool().ok()?;
            }
            _ => return None,
        }
        Some(())
    }

    /// Tells the server that something was done with `widget`.
    pub(super) fn act(&mut self, menu: i32, widget: &Widget, about: u32, data: &[u8]) {
        self.act_at(menu, &widget.path, about, data);
    }

    /// The same with the group that `widget` is in.
    pub(super) fn act_above(&mut self, menu: i32, widget: &Widget, about: u32, data: &[u8]) {
        if let Some((_, above)) = widget.path.split_last() {
            self.act_at(menu, above, about, data);
        }
    }

    fn act_at(&mut self, menu: i32, path: &[u32], about: u32, data: &[u8]) {
        let mut inner = Vec::new();
        for &child in path {
            write_varint(&mut inner, CHILD as u32);
            write_varint(&mut inner, child);
        }
        write_varint(&mut inner, about);
        inner.extend(data);
        let mut out = vec![ACTION];
        write_varint(&mut out, inner.len() as u32);
        out.extend(inner);
        write_varint(&mut out, menu as u32);
        self.outbox.push(GamePacket::CustomPayload {
            id: CHANNEL.to_owned(),
            data: out,
        });
    }
}

impl Widget {
    fn is_group(&self) -> bool {
        matches!(
            self.kind,
            Kind::Group
                | Kind::Scrolled { .. }
                | Kind::Sides
                | Kind::Modes
                | Kind::NamedGroup
                | Kind::CountedGroup
                | Kind::Selector
                | Kind::Choice(_)
                | Kind::Side(_)
                | Kind::Scene
                | Kind::Chart(_)
                | Kind::Channels { .. }
        )
    }
}

/// A switch's state. Anything else means that the message isn't about it.
fn flag(data: &mut Reader) -> Option<bool> {
    match data.u8().ok()? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// How far a bar is. A machine that holds nothing divides nothing by nothing.
fn progress(data: &mut Reader) -> Option<f32> {
    let progress = data.f64().ok()? as f32;
    Some(if progress.is_finite() { progress } else { 0.0 })
}

fn component(data: &mut Reader, color: [f32; 4]) -> Option<Spans> {
    let mut text = serde_json::from_str(data.utf(MAX_TEXT).ok()?).ok()?;
    keep_clicks(&mut text);
    Some(spans(&text, color))
}

/// What a text that is a button starts with, in place of an address.
pub(super) const PRESS: &str = "@!";

/// LDLib's buttons in texts are links to no address, for which the game would
/// refuse the whole text. As commands they are read, and never run.
fn keep_clicks(text: &mut Value) {
    match text {
        Value::Array(all) => all.iter_mut().for_each(keep_clicks),
        Value::Object(row) => {
            if let Some(Value::Object(click)) = row.get_mut("clickEvent")
                && let Some(value) = click.get("value").and_then(Value::as_str)
                && value.starts_with('@')
            {
                click.insert("action".to_owned(), "run_command".into());
            }
            row.values_mut().for_each(keep_clicks);
        }
        _ => {}
    }
}

fn components(data: &mut Reader) -> Option<Vec<Spans>> {
    let count = data.varint().ok()? as usize;
    if count > MAX_LINES {
        return None;
    }
    (0..count)
        .map(|_| component(data, argb32(u32::MAX)))
        .collect()
}

/// A text that may name a translation.
fn plain(data: &mut Reader, color: [f32; 4]) -> Option<Vec<Spans>> {
    let text = data.utf(MAX_TEXT).ok()?;
    let text = crate::lang::translate(text).unwrap_or(text);
    let lines = text.split('\n').take(MAX_LINES);
    Some(lines.map(|line| spans(&Value::from(line), color)).collect())
}

/// A fluid as a tag; `Some(None)` for none.
fn fluid(data: &mut Reader) -> Option<Option<Fluid>> {
    Some(named_nbt(data)?.as_ref().and_then(fluid_of))
}

pub(super) fn fluid_of(tag: &simdnbt::owned::NbtCompound) -> Option<Fluid> {
    let name = tag.string("FluidName").map(|name| name.to_string());
    // LDLib's own holds more than Forge's.
    let amount = tag.long("Amount").or(tag.int("Amount").map(i64::from));
    let amount = amount.and_then(|amount| u64::try_from(amount).ok());
    let fluid = name
        .zip(amount)
        .map(|(name, amount)| Fluid { name, amount });
    fluid.filter(|fluid| fluid.amount > 0 && fluid.name != "minecraft:empty")
}

#[cfg(test)]
mod tests {
    use super::super::tests::screen;
    use super::*;

    const TREE: &str = r#"{"class": "WidgetGroup", "rect": [0, 0, 176, 166], "children": [
        {"class": "ProgressWidget", "rect": [0, 0, 20, 20]},
        {"class": "ButtonWidget", "rect": [0, 0, 20, 20], "client": true},
        {"class": "Own", "rect": [5, 5, 9, 9], "children": [
            {"class": "LabelWidget", "rect": [0, 0, 1, 1], "client": true},
            {"class": "SwitchWidget", "rect": [0, 0, 1, 1]},
            {"class": "LabelWidget", "rect": [0, 0, 1, 1]},
            {"class": "TankWidget", "rect": [0, 0, 1, 1]}]}]}"#;

    fn first() -> Vec<u8> {
        let mut data = 0.5f64.to_be_bytes().to_vec();
        data.push(1);
        data.extend([0, 2]);
        data.extend(b"Hi");
        data.extend([1, 0x80, 0x7D]);
        // {FluidName: "a:b", Amount: 7}
        data.extend([10, 0, 0, 8, 0, 9]);
        data.extend(b"FluidName\0\x03a:b\x03\0\x06Amount\0\0\0\x07\0");
        data
    }

    #[test]
    fn a_screen_reads_what_it_opens_with() {
        let screen = screen(TREE);
        let state = State::new(&screen, &first());
        assert_eq!(state.shows[1].progress, 0.5);
        assert!(state.shows[5].on);
        assert_eq!(state.shows[6].lines[0][0].text, "Hi");
        assert_eq!(state.shows[7].capacity, 16000);
        let fluid = state.shows[7].fluid.as_ref().unwrap();
        assert_eq!((fluid.name.as_str(), fluid.amount), ("a:b", 7));
    }

    #[test]
    fn a_change_finds_its_widget() {
        let screen = screen(TREE);
        let mut state = State::new(&screen, &first());
        state.update(&screen, &[1, 2, 1, 1, 2, 0]);
        assert!(!state.shows[5].on);
        state.update(&screen, &[1, 2, 1, 3, 3, 9]);
        assert_eq!(state.shows[7].fluid.as_ref().unwrap().amount, 9);
        state.update(&screen, &[1, 2, 1, 3, 1]);
        assert!(state.shows[7].fluid.is_none());
        // Nonsense changes nothing and is survived.
        state.update(&screen, &[1, 99, 1]);
        state.update(&screen, &[1]);
        State::new(&screen, &first()[..5]);
    }

    #[test]
    fn a_click_names_its_widget() {
        let screen = screen(TREE);
        let mut state = State::new(&screen, &first());
        state.act(3, &screen.widgets[5], 1, &[0, 0, 0, 1]);
        let [GamePacket::CustomPayload { id, data }] = &state.outbox[..] else {
            panic!("nothing sent");
        };
        assert_eq!(id, CHANNEL);
        assert_eq!(data[..], [4, 9, 1, 2, 1, 1, 1, 0, 0, 0, 1, 3]);
    }

    #[test]
    fn a_selector_shows_what_goes_with_its_value() {
        let screen = screen(
            r#"{"class": "WidgetGroup", "rect": [0, 0, 176, 166], "children": [
                {"class": "EnumSelectorWidget", "rect": [0, 0, 20, 20], "children": [
                    {"class": "CycleButtonWidget", "rect": [0, 0, 20, 20], "range": 2}],
                 "shows": [{"show": [[1]], "hide": [[2], [99]]}, {"show": [[2]], "hide": [[1]]}]},
                {"class": "LabelWidget", "rect": [0, 0, 1, 1]},
                {"class": "LabelWidget", "rect": [0, 0, 1, 1]}]}"#,
        );
        let mut state = State::empty(&screen);
        let button = &screen.widgets[2];
        for (value, hidden) in [(0, [false, true]), (1, [true, false]), (7, [true, false])] {
            state.choose(button, value);
            assert_eq!([3, 4].map(|at: usize| state.shows[at].hidden), hidden);
        }
    }

    #[test]
    fn a_selector_says_what_may_be_written() {
        let screen = screen(
            r#"{"class": "WidgetGroup", "rect": [0, 0, 176, 166], "children": [
                {"class": "EnumSelectorWidget", "rect": [0, 0, 20, 20], "beside_pipe": [1], "children": [
                    {"class": "CycleButtonWidget", "rect": [0, 0, 20, 20], "range": 2}],
                 "shows": [{}, {"limits": [
                    {"field": [2], "hover": {"translate": "ldlib.gui.text_field.number.1", "with": ["5"]}},
                    {"field": [9], "hover": {"translate": "ldlib.gui.text_field.number.3"}}]}]},
                {"class": "SwitchWidget", "rect": [0, 0, 1, 1]},
                {"class": "LabelWidget", "rect": [0, 0, 1, 1]}]}"#,
        );
        let mut state = State::empty(&screen);
        for (value, limited) in [(0, false), (1, true), (7, true)] {
            state.choose(&screen.widgets[2], value);
            assert_eq!(state.shows[4].limits.is_some(), limited);
        }
        // It shows beside a pipe, and the switch says where.
        for on in [false, true] {
            state.shows[3].on = on;
            state.beside_pipes(&screen, |own| own);
            assert_eq!(state.shows[1].hidden, !on);
        }
    }

    #[test]
    fn a_button_turns_the_page_and_widgets_stand_outside() {
        let screen = screen(
            r#"{"class": "WidgetGroup", "rect": [0, 0, 176, 166], "children": [
                {"class": "WidgetGroup", "rect": [-80, 0, 300, 150], "children": [
                    {"class": "ButtonWidget", "rect": [0, 0, 20, 20], "turn": 1},
                    {"class": "ButtonWidget", "rect": [90, 10, 20, 20]}]}]}"#,
        );
        assert_eq!(screen.widgets[2].turn, Some(1));
        assert_eq!(screen.widgets[3].turn, None);
        // All but the last is beside the window.
        let outside = screen.outside(376.0, 166.0, false);
        assert_eq!(
            outside,
            [[20.0, 0.0, 300.0, 150.0], [20.0, 0.0, 20.0, 20.0]]
        );
    }

    #[test]
    fn the_icons_beside_the_window_take_as_much_room_as_show() {
        let screen = screen(
            r#"{"class": "WidgetGroup", "rect": [0, 0, 176, 166], "children": [
                {"class": "TooltipsPanel", "rect": [174, 2, 20, 0], "notes": [
                    {"tips": []}, {"tips": [], "hidden": true},
                    {"tips": [], "hidden": true, "waits": "logic"}]}]}"#,
        );
        for (waits, high) in [(false, 22.0), (true, 44.0)] {
            let outside = screen.outside(376.0, 166.0, waits);
            assert_eq!(outside, [[274.0, 2.0, 20.0, high]]);
        }
    }

    #[test]
    fn a_held_item_opens_by_its_hand() {
        let mut payload = vec![16];
        payload.extend(CHANNEL.as_bytes());
        payload.extend([OPEN, 2, 1, 42, 15]);
        payload.extend(HELD.as_bytes());
        payload.push(5);
        let Some(Ok(NetworkEvent::LdlibScreen(message))) = event(&payload) else {
            panic!("not read");
        };
        let Message::Open {
            menu, hand, data, ..
        } = *message
        else {
            panic!("not opened");
        };
        assert_eq!((menu, hand), (5, Some(1)));
        assert_eq!(data, [42]);
    }

    #[test]
    fn a_machine_opens_by_its_block() {
        let mut payload = vec![16];
        payload.extend(CHANNEL.as_bytes());
        payload.push(OPEN);
        payload.push(9);
        pomme_protocol::wire::write_block_pos(&mut payload, (1, -2, 3));
        payload.push(42);
        payload.push(13);
        payload.extend(MACHINE.as_bytes());
        payload.push(5);
        let Some(Ok(NetworkEvent::LdlibScreen(message))) = event(&payload) else {
            panic!("not read");
        };
        let Message::Open {
            menu, block, data, ..
        } = *message
        else {
            panic!("not opened");
        };
        assert_eq!((menu, block), (5, Some(BlockPos::new(1, -2, 3))));
        assert_eq!(data, [42]);
        assert!(matches!(event(&payload[..20]), Some(Err(_))));
    }
}
