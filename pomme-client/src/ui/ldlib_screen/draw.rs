//! Draws an LDLib screen, and turns clicks on it into messages.

mod finds;
pub(super) mod title;

use std::collections::HashMap;
use std::time::Instant;

use pomme_item::ItemStack;
use pomme_item::components::CustomData;
use pomme_protocol::wire::{write_utf, write_varint};
use serde_json::json;

use super::finds::{Channel, Land};
use super::wire::{PRESS, Shows, State};
use super::{Fills, Kind, Output, Picture, Screen, Spans, WHITE, Widget, fluids, limits, spans};
use crate::chat_component::{ClickEvent, HoverEvent};
use crate::player::menu_click::ContainerKind;
use crate::renderer::pipelines::menu_overlay::{MenuElement, TooltipLine};
use crate::ui::common::{self, FONT_SIZE};
use crate::ui::container::{
    ContainerInput, ContainerResult, DragState, Panel, SlotCtx, gesture_result, push_backdrop,
    push_cursor_stack,
};
use crate::ui::recorded_screen::Around;
use crate::ui::text::{TextSpan, argb32, font_spans, format_component_spans, span_text};
use crate::ui::text_edit::{SystemClipboard, TextFieldState};
use crate::world::block::model::Direction;

/// A fluid slot's message about the wheel.
const AMOUNT: u32 = 65_537;
const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const LINE: f32 = 9.0;
/// GregTech's tabs are this large, and start this far down.
const TAB: f32 = 24.0;
const TAB_START: f32 = 8.0;
/// The icon in a tab or side button.
const ICON: f32 = 16.0;

/// The edge of a field that isn't typed into.
const FIELD_EDGE: [f32; 4] = [0.627, 0.627, 0.627, 1.0];
const TILE: f32 = 16.0;
/// The most a notch of the wheel scrolls.
const WHEEL: f32 = 13.0;
/// The colour of a machine's chosen mode, LDLib's cyan.
const CHOSEN: u32 = -13_404_297_i32 as u32;
/// The colour of a text that a field doesn't take.
const REFUSED: u32 = -2_162_688_i32 as u32;
/// The largest side of a tank's fluid, in GUI units.
const MAX_TANK: f32 = 1024.0;

/// What a click there is for.
#[derive(Clone, Copy)]
enum Press {
    Nothing,
    Button,
    Switch,
    /// A button that goes on to the next value.
    Cycle,
    Tank,
    /// A slot that only names an item, for what forgets it.
    Forget,
    Field,
    /// The number of a page.
    Tab(usize),
    /// The button of the side that is at this place, which folds it out.
    Side(usize),
    /// The button of the list that is at this place.
    Selector(usize),
    /// A text in the list that is folded out.
    Choice,
    /// A button in a text.
    Text,
    /// The machine, which takes the mouse itself.
    Scene,
    /// A row in the list of what a prospector found, the first for all.
    Found(usize),
    /// A row in the list of channels, and the button that empties it.
    Channel(usize),
    Clear(usize),
    /// What a search found, by its place among all.
    Named(usize),
}

/// What the mouse does this frame, for a scene.
pub(super) struct Mouse {
    pub at: (f32, f32),
    /// Pixels in a GUI unit.
    pub scale: f32,
    pub pressed: Option<u32>,
    pub released: bool,
    pub held: bool,
    pub wheel: f32,
    pub shift: bool,
    pub control: bool,
}

/// A place that takes the mouse.
struct Spot<'a> {
    rect: [f32; 4],
    widget: &'a Widget,
    /// Its place in the screen.
    at: usize,
    press: Press,
    tips: &'a [Spans],
    /// What the text under the mouse shows and does.
    word: Option<(Vec<Spans>, String)>,
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    elements: &mut Vec<MenuElement>,
    (screen_w, screen_h, gs): (f32, f32, f32),
    cursor: (f32, f32),
    input: &ContainerInput,
    screen: &'static Screen,
    state: &mut State,
    around: &Around,
    slots: &[ItemStack],
    cursor_item: &ItemStack,
    drag: &mut Option<DragState>,
    last_click: &mut Option<(u16, Instant)>,
) -> ContainerResult {
    let kind = ContainerKind::Recorded(&screen.menu);
    let [w, h] = screen.size;
    let panel = push_backdrop(elements, screen_w, screen_h, gs, w, h);
    let mut view = View {
        elements,
        panel: &panel,
        cursor,
        around,
        screen,
        shows: &state.shows,
        title: screen.title(),
        says: None,
        tint: None,
        open: state.open,
        scrolled: &mut state.scrolled,
        typing: state.typing.as_ref(),
        contents: slots,
        fields: &state.fields,
        waits: state.waits.as_deref(),
        side: state.scene.selected,
        looks: &state.looks,
        land: &state.land,
        yaw: state.yaw,
        channels: &state.channels,
        channel: state.channel.as_deref(),
        scene: None,
        clip: None,
        size: [screen_w, screen_h],
        spots: Vec::new(),
        slots: Vec::new(),
    };
    view.widget(0, [0.0, 0.0]);
    let View {
        spots,
        slots: places,
        scene,
        ..
    } = view;
    state.scene.rect = scene;

    // The one drawn last lies on top.
    let spot = spots
        .iter()
        .rev()
        .find(|spot| panel.holds(cursor, spot.rect));
    let button = [
        input.left_pressed,
        input.right_pressed,
        input.middle_pressed,
    ];
    let button = button.iter().position(|&pressed| pressed);
    if input.mouse_pressed {
        state.typing = None;
        let chooses = spot.is_some_and(|spot| {
            matches!(spot.press, Press::Selector(_) | Press::Choice)
                || matches!(spot.widget.kind, Kind::Scrolled { .. })
        });
        if !chooses {
            state.close_list(screen);
        }
    }
    let used = match (spot, button) {
        (Some(spot), Some(button)) => state.press(screen, spot, button as u32, input.shift, around),
        _ => false,
    };
    let mouse = Mouse {
        at: cursor,
        scale: panel.scale,
        pressed: button.map(|button| button as u32),
        released: input.mouse_released,
        held: input.left_held || input.right_held,
        wheel: around.wheel,
        shift: input.shift,
        control: around.control,
    };
    let over = spot.is_some_and(|spot| matches!(spot.press, Press::Scene));
    state.turn_scene(screen, around.menu, over, &mouse);
    if let Some(spot) = spot.filter(|_| around.wheel != 0.0) {
        state.turn_amount(spot, input.shift, around);
        state.turn_circuit(screen, spot, slots, around);
        state.turn_number(spot, around);
    }
    state.write(screen, around);
    state.drag_number(screen, input, cursor.0 / panel.scale, around);

    let mut ctx = SlotCtx::new(elements, &panel, cursor, kind, slots, cursor_item, drag);
    for (num, [x, y]) in places {
        let item = slots.get(usize::from(num)).unwrap_or(&ItemStack::Empty);
        ctx.slot(x, y, item, None, num);
    }
    let (hovered, shown_cursor) = ctx.finish(cursor_item);
    push_cursor_stack(elements, cursor, panel.scale, &shown_cursor);
    let filled = hovered.and_then(|num| slots.get(usize::from(num)));
    let quiet = !cursor_item.is_empty() || filled.is_some_and(|item| !item.is_empty());
    if let Some(spot) = spot.filter(|_| !quiet) {
        let mut lines = state.tank_tips(spot);
        lines.extend(spot.tips.iter().cloned());
        lines.extend(state.field_tips(spot));
        if let Some(shows) = state.shows.get(spot.at)
            && matches!(spot.widget.kind, Kind::Progress(_))
        {
            lines.extend(shows.lines.iter().cloned());
        }
        lines.extend(spot.word.iter().flat_map(|(tips, _)| tips.iter().cloned()));
        if !lines.is_empty() {
            // A code's colour stays when its line is broken.
            let lines = lines.iter().map(|line| font_spans(line).into_owned());
            let lines = lines.map(TooltipLine::from_spans).collect();
            common::push_tooltip_lines(elements, cursor, screen_w, screen_h, gs, lines);
        }
    }
    // A press something took is not one on a slot, nor outside; nor is one on
    // the tabs and buttons beside the window.
    let used = used || spot.is_some() && hovered.is_none();
    let input = ContainerInput {
        left_pressed: input.left_pressed && !used,
        right_pressed: input.right_pressed && !used,
        middle_pressed: input.middle_pressed && !used,
        mouse_pressed: input.mouse_pressed && !used,
        ..*input
    };
    gesture_result(
        &input,
        hovered,
        &panel,
        cursor,
        kind,
        slots,
        cursor_item,
        drag,
        last_click,
    )
}

impl State {
    /// What a tank says of its fluid. GregTech's own lines about temperature
    /// and state aren't known here.
    fn tank_tips(&self, spot: &Spot) -> Vec<Spans> {
        let (Kind::Tank { shown, .. }, Some(shows)) = (&spot.widget.kind, self.shows.get(spot.at))
        else {
            return Vec::new();
        };
        let fluid = shows.fluid.as_ref();
        let name = match fluid {
            Some(fluid) => match fluids::look(&fluid.name) {
                Some(look) => look.name.clone(),
                None => vec![TextSpan::new(fluid.name.clone(), WHITE)],
            },
            None => spans(&json!({"translate": "gtceu.fluid.empty"}), WHITE),
        };
        let mut lines = vec![name];
        if *shown {
            let held = fluids::commas(fluid.map_or(0, |fluid| fluid.amount));
            let with = [held, fluids::commas(shows.capacity)];
            let amount = json!({"translate": "gtceu.fluid.amount", "with": with});
            lines.push(spans(&amount, WHITE));
        }
        lines
    }

    /// What a field says of the numbers it takes.
    fn field_tips(&self, spot: &Spot) -> Vec<Spans> {
        let Kind::Field { wheel, .. } = spot.widget.kind else {
            return Vec::new();
        };
        let limits = self.shows.get(spot.at);
        let limits = limits.and_then(|shows| shows.limits.as_ref());
        let mut tips: Vec<_> = limits
            .map(|limits| limits.hint.clone())
            .into_iter()
            .collect();
        if wheel && self.typing.as_ref().is_some_and(|(at, _)| *at == spot.at) {
            tips.push(limits::wheel_hint());
        }
        tips
    }

    /// The wheel over the field that is typed in changes its number.
    fn turn_number(&mut self, spot: &Spot, around: &Around) {
        if !matches!(spot.widget.kind, Kind::Field { wheel: true, .. }) {
            return;
        }
        let (Some((at, field)), Some(shows)) = (&mut self.typing, self.shows.get(spot.at)) else {
            return;
        };
        let now = shows.lines.first().map(|line| span_text(line));
        let by = if around.wheel > 0.0 { 1.0 } else { -1.0 };
        let next = shows.limits.as_ref().zip(now);
        let next = next.and_then(|(limits, now)| limits.turned(&now, by));
        let Some(next) = next.filter(|_| *at == spot.at) else {
            return;
        };
        let width = |text: &str| (around.width)(text, FONT_SIZE);
        field.set_value(&next, field_width(spot.widget), &width);
        self.written(spot.widget, spot.at, next, around);
    }

    /// So does dragging the mouse, from a press on the field on.
    fn drag_number(&mut self, screen: &Screen, input: &ContainerInput, x: f32, around: &Around) {
        let Some((at, field)) = &mut self.typing else {
            self.dragged = None;
            return;
        };
        let at = *at;
        if input.mouse_pressed {
            self.dragged = Some(x);
            return;
        }
        if !(input.left_held || input.right_held) {
            self.dragged = None;
        }
        let (Some(before), Some(widget)) = (self.dragged, screen.widgets.get(at)) else {
            return;
        };
        if x == before || !matches!(widget.kind, Kind::Field { wheel: true, .. }) {
            return;
        }
        self.dragged = Some(x);
        let Some(shows) = self.shows.get(at) else {
            return;
        };
        let now = shows.lines.first().map(|line| span_text(line));
        let next = shows.limits.as_ref().zip(now);
        let Some(next) = next.and_then(|(limits, now)| limits.turned(&now, x - before)) else {
            return;
        };
        let width = |text: &str| (around.width)(text, FONT_SIZE);
        field.set_value(&next, field_width(widget), &width);
        self.written(widget, at, next, around);
    }

    /// Keeps what a field holds now and tells it, unless it held that.
    fn written(&mut self, widget: &Widget, at: usize, text: String, around: &Around) {
        let (Kind::Field { color, .. }, Some(shows)) = (&widget.kind, self.shows.get_mut(at))
        else {
            return;
        };
        if shows
            .lines
            .first()
            .is_some_and(|line| span_text(line) == text)
        {
            return;
        }
        let mut data = Vec::new();
        write_utf(&mut data, &text);
        shows.lines = vec![vec![TextSpan::new(text, *color)]];
        // The server has none that the client made for itself.
        if !widget.client {
            self.act(around.menu, widget, 1, &data);
        }
    }

    /// Does what a click on `spot` does; whether it was for that.
    fn press(
        &mut self,
        screen: &Screen,
        spot: &Spot,
        button: u32,
        shift: bool,
        around: &Around,
    ) -> bool {
        let mut data = Vec::new();
        let mut about = 1;
        match spot.press {
            Press::Nothing | Press::Scene => return false,
            Press::Found(_) | Press::Channel(_) | Press::Clear(_) | Press::Named(_) => {
                return self.press_row(screen, spot, around);
            }
            Press::Field => {
                let Kind::Field { length, .. } = spot.widget.kind else {
                    return false;
                };
                let mut field = TextFieldState::new(length);
                if button != 1 {
                    let text = self
                        .shows
                        .get(spot.at)
                        .and_then(|shows| shows.lines.first());
                    let text = text.map(|line| span_text(line)).unwrap_or_default();
                    let width = |text: &str| (around.width)(text, FONT_SIZE);
                    field.set_value(&text, field_width(spot.widget), &width);
                }
                self.typing = Some((spot.at, field));
                return true;
            }
            Press::Tab(page) if page == screen.page => return true,
            Press::Tab(page) => {
                about = 0;
                // The first is the one before all others.
                write_varint(&mut data, (page as u32).wrapping_sub(1));
                self.go(screen.page, page);
            }
            Press::Choice => {
                let Kind::Choice(text) = &spot.widget.kind else {
                    return false;
                };
                let Some(list) = self.open.and_then(|at| screen.widgets.get(at)) else {
                    return false;
                };
                write_utf(&mut data, text);
                self.act(around.menu, list, 2, &data);
                // The server doesn't answer with what it was told.
                if let Some(shows) = self.open.and_then(|at| self.shows.get_mut(at)) {
                    shows.lines = vec![spans(&json!(text), WHITE)];
                }
                self.close_list(screen);
                self.pressed = true;
                return true;
            }
            Press::Button | Press::Switch | Press::Side(_) | Press::Selector(_) | Press::Text => {
                write_varint(&mut data, button);
                data.extend([u8::from(shift), u8::from(around.control)]);
            }
            Press::Tank => data.push(shift.into()),
            // The client goes on to the next value and tells which that is.
            Press::Cycle => {
                let (Kind::Cycle { range, .. }, Some(shows)) =
                    (&spot.widget.kind, self.shows.get_mut(spot.at))
                else {
                    return false;
                };
                let next = shows.chosen.saturating_add(1);
                shows.chosen = if next < *range { next } else { 0 };
                let chosen = shows.chosen;
                write_varint(&mut data, chosen);
                self.choose(spot.widget, chosen);
            }
            Press::Forget if button == 1 => about = 2,
            Press::Forget => return false,
        }
        match spot.press {
            // The client flips a switch at once and tells how it is then.
            Press::Switch => {
                if let Some(shows) = self.shows.get_mut(spot.at) {
                    shows.on = !shows.on;
                    data.push(shows.on.into());
                }
            }
            Press::Button if let Some(page) = spot.widget.turn => {
                self.aside.insert(screen.page, self.shows.clone());
                self.turn = Some(page);
            }
            Press::Button if spot.widget.back => {
                self.turn = Some(self.before.pop().unwrap_or(0));
            }
            // The middle button empties the circuit instead.
            Press::Side(at) => {
                let side = screen.widgets.get(at);
                let folds = side.is_some_and(|side| match &side.kind {
                    Kind::Side(extra) => side.children.len() > 1 && !(extra.circuit && button == 2),
                    _ => false,
                });
                if folds {
                    self.open = (self.open != Some(at)).then_some(at);
                }
            }
            Press::Selector(at) => {
                let opens = self.open != Some(at);
                self.close_list(screen);
                if opens && let Some(list) = list_of(screen, at) {
                    self.open = Some(at);
                    if let Some(shows) = self.shows.get_mut(list) {
                        shows.hidden = false;
                    }
                }
            }
            Press::Text => {
                if let Some((_, word)) = &spot.word {
                    write_utf(&mut data, word);
                }
            }
            _ => {}
        }
        self.act(around.menu, spot.widget, about, &data);
        if matches!(spot.press, Press::Switch) {
            self.open_channels(screen, spot.at, around.menu);
        }
        self.pressed = true;
        true
    }

    /// Folds a list to choose from away.
    fn close_list(&mut self, screen: &Screen) {
        let Some(list) = self.open.and_then(|at| list_of(screen, at)) else {
            return;
        };
        self.open = None;
        if let Some(shows) = self.shows.get_mut(list) {
            shows.hidden = true;
        }
    }

    /// The wheel over the button of the programmed circuit sets the next.
    fn turn_circuit(&mut self, screen: &Screen, spot: &Spot, slots: &[ItemStack], around: &Around) {
        let Press::Side(at) = spot.press else { return };
        let Some(slot) = screen.circuit(at) else {
            return;
        };
        let now = slots.get(usize::from(slot)).and_then(circuit);
        let next = match (around.wheel > 0.0, now) {
            (true, None) => Some(1),
            (true, Some(MAX_CIRCUIT)) => Some(0),
            (true, Some(now)) => Some(now + 1),
            (false, None) => Some(MAX_CIRCUIT),
            (false, Some(now)) => now.checked_sub(1).filter(|&next| next > 0),
        };
        let mut data = Vec::new();
        let about = match next {
            Some(next) => {
                write_varint(&mut data, next);
                4
            }
            None => 3,
        };
        self.act(around.menu, spot.widget, about, &data);
    }

    /// The wheel over a fluid that is only named changes how much of it.
    fn turn_amount(&mut self, spot: &Spot, shift: bool, around: &Around) {
        if !matches!(spot.widget.kind, Kind::Tank { turned: true, .. }) {
            return;
        }
        // TODO: with Alt held the mod goes by a thousandth of this.
        let by = around.wheel.signum() as i32 * 1000;
        let by = by * if shift { 10 } else { 1 } * if around.control { 100 } else { 1 };
        self.act(around.menu, spot.widget, AMOUNT, &by.to_be_bytes());
    }

    /// Has the chosen field take what was typed.
    fn write(&mut self, screen: &Screen, around: &Around) {
        let Some((at, mut field)) = self.typing.take() else {
            return;
        };
        let (Some(widget), Some(shows)) = (screen.widgets.get(at), self.shows.get(at)) else {
            return;
        };
        let width = |text: &str| (around.width)(text, FONT_SIZE);
        let mut changed = false;
        for event in around.typed {
            changed |= field.handle(event, &mut SystemClipboard, field_width(widget), &width);
        }
        if changed {
            let before = shows.lines.first().map(|line| span_text(line));
            let before = before.unwrap_or_default();
            let text = match &shows.limits {
                Some(limits) => limits.held(field.value(), &before),
                None => field.value().to_owned(),
            };
            // One that is corrected to what it was stays as it is written.
            if text != before && text != field.value() {
                field.set_value(&text, field_width(widget), &width);
            }
            self.written(widget, at, text, around);
        }
        self.typing = Some((at, field));
    }
}

/// The place of the list that the selector at `at` folds out.
fn list_of(screen: &Screen, at: usize) -> Option<usize> {
    let selector = screen.widgets.get(at)?;
    matches!(selector.kind, Kind::Selector).then(|| selector.children.get(2).copied())?
}

/// The highest programmed circuit.
const MAX_CIRCUIT: u32 = 32;

/// The number of a programmed circuit.
fn circuit(stack: &ItemStack) -> Option<u32> {
    let ItemStack::Present(stack) = stack else {
        return None;
    };
    let data = stack.component::<CustomData>()?;
    let number = data.nbt.compound()?.int("Configuration")?;
    u32::try_from(number)
        .ok()
        .filter(|&number| number <= MAX_CIRCUIT)
}

fn field_width(widget: &Widget) -> f32 {
    let inset = match widget.kind {
        Kind::Field { bordered: true, .. } => 8.0,
        _ => 2.0,
    };
    (widget.rect[2] - inset).max(0.0)
}

fn meets(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let (left, top) = (a[0].max(b[0]), a[1].max(b[1]));
    let right = (a[0] + a[2]).min(b[0] + b[2]);
    let bottom = (a[1] + a[3]).min(b[1] + b[3]);
    (right > left && bottom > top).then_some([left, top, right - left, bottom - top])
}

impl Screen {
    /// The name of the first page.
    fn title(&self) -> &[Spans] {
        let tabs = self.widgets.iter().find_map(|widget| match &widget.kind {
            Kind::Tabs { tabs, .. } => tabs.first(),
            _ => None,
        });
        tabs.map_or(&[], |tab| &tab.tips)
    }

    /// The slot with the programmed circuit that the side at `at` sets.
    fn circuit(&self, at: usize) -> Option<u16> {
        let side = self.widgets.get(at)?;
        if !matches!(&side.kind, Kind::Side(extra) if extra.circuit) {
            return None;
        }
        let mut left = vec![at];
        while let Some(widget) = left.pop().and_then(|at| self.widgets.get(at)) {
            if let Kind::Slot(slot) = widget.kind {
                return Some(slot);
            }
            left.extend(&widget.children);
        }
        None
    }
}

/// One frame's drawing.
struct View<'a> {
    elements: &'a mut Vec<MenuElement>,
    panel: &'a Panel,
    cursor: (f32, f32),
    around: &'a Around<'a>,
    screen: &'static Screen,
    shows: &'a [Shows],
    /// What a text without words says.
    title: &'static [Spans],
    /// What the texts of the widget being drawn say.
    says: Option<&'a Spans>,
    /// The colour of the pictures being drawn, in place of their own.
    tint: Option<[f32; 4]>,
    /// The side that is folded out.
    open: Option<usize>,
    scrolled: &'a mut HashMap<usize, f32>,
    typing: Option<&'a (usize, TextFieldState)>,
    contents: &'a [ItemStack],
    /// What the machine says of itself, and its chosen side.
    fields: &'a HashMap<String, i32>,
    waits: Option<&'a [Spans]>,
    side: Option<Direction>,
    looks: &'a HashMap<usize, usize>,
    land: &'a Land,
    yaw: f32,
    channels: &'a [Channel],
    channel: Option<&'a str>,
    /// Where the machine is shown, in pixels.
    scene: Option<[f32; 4]>,
    /// What shows of the widgets being drawn, if not all.
    clip: Option<[f32; 4]>,
    /// The game's window, in pixels.
    size: [f32; 2],
    spots: Vec<Spot<'static>>,
    /// The slots by number, and where their items go.
    slots: Vec<(u16, [f32; 2])>,
}

impl<'a> View<'a> {
    /// Draws a widget and those in it, whose parent is at `[left, top]`.
    fn widget(&mut self, at: usize, [left, top]: [f32; 2]) {
        let screen = self.screen;
        let (Some(widget), Some(shows)) = (screen.widgets.get(at), self.shows.get(at)) else {
            return;
        };
        let output = widget.output.as_ref().map(|output| self.output(output));
        // A label for it is there while the machine puts out by itself.
        let hidden = match (&widget.kind, output) {
            (Kind::Label { .. }, Some((_, auto))) => !auto,
            _ => shows.hidden,
        };
        if hidden {
            return;
        }
        let [x, y, w, h] = widget.rect;
        let rect = [left + x, top + y, w, h];
        let [x, y, ..] = rect;
        let full = shows.progress;
        self.says = widget.says.as_ref();
        let looks = matches!(&widget.kind, Kind::Cycle { looks, .. } if !looks.is_empty());
        let by = widget.by.as_ref().and_then(|by| {
            let value = self.looks.get(&at)?;
            by.looks.get(*value)?.as_ref()
        });
        let background = by.or(widget.background.as_ref());
        if let Some(picture) = background.filter(|_| !looks) {
            self.picture(picture, rect, WHOLE, full);
        }
        let mut press = Press::Nothing;
        let mut tips: &'static [Spans] = &widget.tips;
        match &widget.kind {
            Kind::Progress(Some(picture)) => self.picture(picture, rect, WHOLE, full),
            Kind::Label { shadow, .. } => {
                for (row, line) in shows.lines.iter().enumerate() {
                    self.text(x, y + row as f32 * (LINE + 2.0), line, *shadow);
                }
            }
            Kind::Lines {
                limit,
                space,
                centred,
            } => self.lines(at, [x, y, *limit, *space], *centred, &shows.lines),
            Kind::Field { bordered, .. } => {
                self.field(at, shows, *bordered, rect);
                press = Press::Field;
            }
            Kind::Tank {
                fills,
                amount,
                clicked,
                phantom,
                ..
            } => {
                self.tank(shows, *fills, *amount, rect);
                if *clicked || *phantom {
                    press = Press::Tank;
                }
            }
            Kind::Switch {
                base,
                pressed,
                says,
            } => {
                let picture = if shows.on { pressed } else { base };
                if let Some(picture) = picture {
                    self.picture(picture, rect, WHOLE, 0.0);
                }
                if let Some(says) = says {
                    tips = &says[usize::from(shows.on)];
                }
                press = Press::Switch;
            }
            Kind::Choice(_) => press = Press::Choice,
            Kind::Button | Kind::Shown { button: true } => press = Press::Button,
            Kind::Cycle {
                looks, tips: own, ..
            } => {
                let chosen = shows.chosen as usize;
                if let Some(Some(picture)) = looks.get(chosen) {
                    self.picture(picture, rect, WHOLE, full);
                }
                if let Some(own) = own.get(chosen).filter(|own| !own.is_empty()) {
                    tips = own;
                }
                press = Press::Cycle;
            }
            Kind::Said {
                lines,
                size,
                step,
                centred,
                shadow,
            } => {
                for (row, line) in lines.iter().enumerate() {
                    let wide = (self.around.spans_width)(line, *size);
                    let left = if *centred { (w - wide) / 2.0 } else { 0.0 };
                    self.sized(x + left, y + row as f32 * step, line, *shadow, *size);
                }
            }
            Kind::Drawn(Some(picture)) => {
                self.says = shows.lines.first().or(self.says);
                self.picture(picture, rect, WHOLE, full);
            }
            Kind::Colour => {
                let color = self.typed_color(at);
                self.swatch(rect, color);
            }
            Kind::Slot(num) => self.slots.push((*num, [x + 1.0, y + 1.0])),
            Kind::Forgets(num) => {
                self.slots.push((*num, [x + 1.0, y + 1.0]));
                press = Press::Forget;
            }
            Kind::Scene => {
                self.elements.push(MenuElement::PictureInPicture);
                self.scene = Some(self.panel.rect(rect));
                press = Press::Scene;
            }
            _ => {}
        }
        if matches!(press, Press::Switch) && shows.on && !widget.tips_on.is_empty() {
            tips = &widget.tips_on;
        }
        if let (Some(own), Some((look, _))) = (&widget.output, output) {
            tips = &own.tips[look];
            if let Some(looks) = &own.looks {
                self.picture(&looks[look.saturating_sub(1)], rect, WHOLE, 0.0);
            }
        }
        if let Some(picture) = &widget.hover
            && self.panel.holds(self.cursor, rect)
        {
            self.picture(picture, rect, WHOLE, full);
        }
        if let Some(picture) = &widget.overlay {
            self.picture(picture, rect, WHOLE, full);
        }
        self.says = None;
        let shows_more = matches!(widget.kind, Kind::Tank { .. })
            || matches!(widget.kind, Kind::Progress(_)) && !shows.lines.is_empty();
        let hovers = shows_more || !matches!(press, Press::Nothing) || !tips.is_empty();
        if hovers && !widget.inactive {
            self.take(at, rect, press, tips, None);
        }
        match &widget.kind {
            Kind::Sides => self.sides(widget, [x, y]),
            Kind::Scrolled {
                bar,
                behind,
                slider,
            } => self.scroll(at, rect, *bar, [behind.as_ref(), slider.as_ref()]),
            Kind::Selector => {
                let [button, _, list] = widget.children[..] else {
                    return;
                };
                self.widget(button, [x, y]);
                self.take(button, rect, Press::Selector(at), &[], None);
                if let Some(line) = shows.lines.first() {
                    let size = FONT_SIZE * self.panel.scale;
                    let width = (self.around.width)(&span_text(line), size) / self.panel.scale;
                    let left = x + ((w - width) / 2.0).max(0.0);
                    self.text(left.floor(), y + 1.0 + (h - 1.0 - LINE) / 2.0, line, false);
                }
                self.widget(list, [x, y]);
            }
            Kind::Modes => {
                for (row, &child) in widget.children.iter().enumerate() {
                    let chosen = row / 2 == shows.chosen as usize;
                    self.tint = Some(if chosen { argb32(CHOSEN) } else { WHITE });
                    self.widget(child, [x, y]);
                    self.tint = None;
                }
            }
            _ => {
                for &child in &widget.children {
                    self.widget(child, [x, y]);
                }
            }
        }
        match &widget.kind {
            Kind::Chart(_) => {
                self.chart(at, rect);
                self.search(at, [x, y]);
            }
            Kind::Tabs { tabs, tab, chosen } => {
                for (row, extra) in tabs.iter().enumerate() {
                    let rect = [x, y + TAB_START + row as f32 * TAB, TAB, TAB];
                    let lit = row == screen.page || self.panel.holds(self.cursor, rect);
                    if let Some(back) = if lit { chosen } else { tab } {
                        self.picture(back, rect, WHOLE, 0.0);
                    }
                    self.icon(extra.icon.as_ref(), rect);
                    self.take(at, rect, Press::Tab(row), &extra.tips, None);
                }
            }
            Kind::Notes(notes) => {
                let waits = self.waits;
                let shown = notes.iter().filter(|note| match note.waits {
                    Some(_) => waits.is_some(),
                    None => !note.hidden,
                });
                for (row, note) in shown.enumerate() {
                    let rect = [x, y + row as f32 * (w + 2.0), w, w];
                    if let Some(icon) = &note.icon {
                        self.picture(icon, rect, WHOLE, 0.0);
                    }
                    let why = note.waits.as_ref().and(waits);
                    let why = why.map(|lines| (lines.to_vec(), String::new()));
                    self.take(at, rect, Press::Nothing, &note.tips, why);
                }
            }
            _ => {}
        }
    }

    /// How the chosen side stands to where the machine puts out, by the place
    /// of what is said of it, and whether it does so by itself.
    fn output(&self, output: &Output) -> (usize, bool) {
        let field = |name: &str| self.fields.get(name).copied();
        let auto = field(&output.auto) == Some(1);
        let look = match self.side {
            None => 0,
            Some(side) if field(&output.side) != Some(side as i32) => 1,
            Some(_) => 2 + usize::from(auto),
        };
        (look, auto)
    }

    /// Has the mouse mean something in `rect`, as far as that shows.
    fn take(
        &mut self,
        at: usize,
        rect: [f32; 4],
        press: Press,
        tips: &'static [Spans],
        word: Option<(Vec<Spans>, String)>,
    ) {
        let rect = match self.clip {
            Some(clip) => meets(clip, rect),
            None => Some(rect),
        };
        if let (Some(rect), Some(widget)) = (rect, self.screen.widgets.get(at)) {
            self.spots.push(Spot {
                rect,
                widget,
                at,
                press,
                tips,
                word,
            });
        }
    }

    /// The buttons beside the window. The one that is folded out grows to the
    /// left, over all else, and the others close up.
    fn sides(&mut self, panel: &'static Widget, [x, _]: [f32; 2]) {
        // The mod places them after the window has its size; the export before.
        let y = self.screen.size[1] - panel.rect[3] - 4.0;
        let mut row = 0;
        for &side in &panel.children {
            if self.open != Some(side) {
                let y = y + row as f32 * (TAB + 2.0);
                self.side(side, [x, y, TAB, TAB], false);
                row += 1;
            }
        }
        let open = self.open.filter(|open| panel.children.contains(open));
        let Some(open) = open else { return };
        let screen = self.screen;
        let view = screen
            .widgets
            .get(open)
            .and_then(|side| side.children.get(1));
        let Some(view) = view.and_then(|&view| screen.widgets.get(view)) else {
            return;
        };
        let [_, _, w, h] = view.rect;
        let beside = if panel.children.len() > 1 { -2.0 } else { TAB };
        let scale = self.panel.scale;
        let bottom = (self.size[1] - self.panel.oy) / scale;
        let left = (x - w + beside).max(-self.panel.ox / scale);
        let top = y.min(bottom - h);
        self.slots
            .retain(|(_, [x, y])| meets([*x, *y, 16.0, 16.0], [left, top, w, h]).is_none());
        self.side(open, [left, top, w, h], true);
    }

    /// A button beside the window, with what it folds out if `open`.
    fn side(&mut self, at: usize, rect: [f32; 4], open: bool) {
        let screen = self.screen;
        let (Some(widget), Some(shows)) = (screen.widgets.get(at), self.shows.get(at)) else {
            return;
        };
        let Kind::Side(side) = &widget.kind else {
            return;
        };
        let [x, y, w, _] = rect;
        if let Some(picture) = &widget.background {
            self.picture(picture, rect, WHOLE, 0.0);
        }
        self.take(at, rect, Press::Nothing, &[], None);
        let view = widget
            .children
            .get(1)
            .and_then(|&at| screen.widgets.get(at));
        if let Some(view) = view.filter(|_| open) {
            for &child in &view.children {
                self.widget(child, [x, y]);
            }
        }
        let button = [x + w - TAB, y, TAB, TAB];
        let chosen = self.looks.get(&at).and_then(|&at| side.choices.get(at));
        let set = screen
            .circuit(at)
            .and_then(|slot| self.contents.get(usize::from(slot)));
        match (set, &side.states) {
            (Some(ItemStack::Present(circuit)), _) => {
                let [x, y, w, _] = self.panel.rect(inner(button));
                common::push_item_icon(self.elements, x, y, w, self.panel.scale, circuit);
            }
            (_, Some([off, on])) => self.icon(Some(if shows.on { on } else { off }), button),
            _ => self.icon(chosen.unwrap_or(side).icon.as_ref(), button),
        }
        let tips = match shows.on && !side.tips_on.is_empty() {
            true => &side.tips_on,
            false => &chosen.unwrap_or(side).tips,
        };
        if let Some(&own) = widget.children.first() {
            self.take(own, button, Press::Side(at), tips, None);
        }
    }

    fn icon(&mut self, icon: Option<&Picture>, rect: [f32; 4]) {
        if let Some(icon) = icon {
            self.picture(icon, inner(rect), WHOLE, 0.0);
        }
    }

    /// What is in a group that scrolls, and its bar.
    fn scroll(&mut self, at: usize, rect: [f32; 4], bar: f32, looks: [Option<&Picture>; 2]) {
        let screen = self.screen;
        let Some(widget) = screen.widgets.get(at) else {
            return;
        };
        let [x, y, w, h] = rect;
        let bottoms = widget.children.iter().map(|&child| self.bottom(child));
        let content = bottoms.fold(h, f32::max).max(self.rows_bottom(at));
        let far = self.scrolled.entry(at).or_default();
        if self.around.wheel != 0.0 && self.panel.holds(self.cursor, rect) {
            *far -= self.around.wheel.signum() * WHEEL;
        }
        *far = far.clamp(0.0, content - h);
        let far = *far;
        let clip = self.clip.map_or(Some(rect), |clip| meets(clip, rect));
        let Some(clip) = clip else { return };
        let before = self.clip.replace(clip);
        let slots = self.slots.len();
        let [px, py, pw, ph] = self.panel.rect(clip);
        self.elements.push(MenuElement::ScissorPush {
            x: px,
            y: py,
            w: pw,
            h: ph,
        });
        for &child in &widget.children {
            self.widget(child, [x, y - far]);
        }
        self.rows(at, [x, y - far], w - 4.0);
        self.elements.push(MenuElement::ScissorPop);
        // Slots are drawn after all else, so only whole ones.
        let mut place = 0;
        self.slots.retain(|(_, [x, y])| {
            place += 1;
            let whole = meets([*x, *y, 16.0, 16.0], clip).is_some_and(|[.., w, h]| w + h >= 32.0);
            place <= slots || whole
        });
        self.clip = before;
        if bar > 0.0 {
            let left = x + w - bar;
            if let Some(behind) = looks[0] {
                self.picture(behind, [left, y, bar, h], WHOLE, 0.0);
            }
            if let Some(slider) = looks[1] {
                let tall = (h / content * h).floor();
                self.picture(slider, [left, y + far * h / content, bar, tall], WHOLE, 0.0);
            }
        }
    }

    /// Where a widget ends in its parent; texts are as long as they are.
    fn bottom(&self, at: usize) -> f32 {
        let (Some(widget), Some(shows)) = (self.screen.widgets.get(at), self.shows.get(at)) else {
            return 0.0;
        };
        let high = match widget.kind {
            Kind::Lines { limit, space, .. } => {
                self.broken(limit, &shows.lines).len() as f32 * (LINE + space) - space
            }
            _ => widget.rect[3],
        };
        widget.rect[1] + high
    }

    /// The fluid in a tank, in whole tiles from the bottom, and how much it is.
    fn tank(&mut self, shows: &Shows, fills: Fills, amount: bool, [x, y, w, h]: [f32; 4]) {
        let Some(fluid) = &shows.fluid else {
            return;
        };
        let full = fluid.amount as f64 / fluid.amount.max(shows.capacity).max(1) as f64;
        let [px, py, pw, ph] = fills.part(full as f32);
        let (iw, ih) = ((w - 2.0).min(MAX_TANK), (h - 2.0).min(MAX_TANK));
        let left = (x + 1.0 + px * iw).floor();
        let top = (y + 1.0 + py * ih).floor();
        let (wide, high) = ((iw * pw).floor(), (ih * ph).floor());
        if let Some(look) = fluids::look(&fluid.name)
            && let Some(sprite) = look.sprite
        {
            let mut bottom = high;
            while bottom > 0.0 {
                let tall = bottom.min(TILE);
                let mut from = 0.0;
                while from < wide {
                    let broad = (wide - from).min(TILE);
                    let tile = [left + from, top + bottom - tall, broad, tall];
                    let [x, y, w, h] = self.panel.rect(tile);
                    let above = (1.0 - tall / TILE) * look.frame;
                    self.elements.push(MenuElement::SubImage {
                        x,
                        y,
                        w,
                        h,
                        sprite,
                        src_rect: [0.0, above, broad / TILE, look.frame],
                        tint: look.color,
                    });
                    from += TILE;
                }
                bottom -= TILE;
            }
        }
        if amount {
            // In half size, placed as the mod does.
            let text = format!("{}B", fluids::buckets(fluid.amount));
            let size = FONT_SIZE * self.panel.scale;
            let width = (self.around.width)(&text, size) / self.panel.scale;
            let left = ((x + w / 3.0) * 2.0 - width + 21.0).trunc() / 2.0;
            let top = ((y + h / 3.0 + 6.0) * 2.0).trunc() / 2.0;
            let [x, y, ..] = self.panel.rect([left, top, 0.0, 0.0]);
            self.elements.push(MenuElement::McText {
                x,
                y,
                spans: vec![TextSpan::new(text, WHITE)],
                scale: size / 2.0,
                centered: false,
                shadow: true,
            });
        }
    }

    /// The `part` of a picture, `[x, y, w, h]` of 1, in the same part of
    /// `rect`. `full` is how far a bar is.
    fn picture(&mut self, picture: &Picture, rect: [f32; 4], part: [f32; 4], full: f32) {
        let [px, py, pw, ph] = part;
        let shown = [
            rect[0] + px * rect[2],
            rect[1] + py * rect[3],
            pw * rect[2],
            ph * rect[3],
        ];
        let [x, y, w, h] = self.panel.rect(shown);
        match picture {
            Picture::Image {
                sprite,
                area: [u, v, uw, vh],
                color,
                scale,
            } => {
                let (u0, v0) = (u + px * uw, v + py * vh);
                self.elements.push(MenuElement::SubImage {
                    x: x + w * (1.0 - scale) / 2.0,
                    y: y + h * (1.0 - scale) / 2.0,
                    w: w * scale,
                    h: h * scale,
                    sprite: *sprite,
                    src_rect: [u0, v0, u0 + pw * uw, v0 + ph * vh],
                    tint: *color,
                });
            }
            Picture::Framed {
                sprite,
                border: [bw, bh],
                edge: [u, v],
                color,
            } => {
                let color = self.tint.unwrap_or(*color);
                let scale = self.panel.scale;
                let (bw, bh) = (bw * scale, bh * scale);
                let across = [(x, bw, 0.0, *u), (x + bw, w - 2.0 * bw, *u, 1.0 - u)];
                let across = across.into_iter().chain([(x + w - bw, bw, 1.0 - u, 1.0)]);
                let down = [(y, bh, 0.0, *v), (y + bh, h - 2.0 * bh, *v, 1.0 - v)];
                let down = down.into_iter().chain([(y + h - bh, bh, 1.0 - v, 1.0)]);
                for (y, h, v0, v1) in down {
                    for (x, w, u0, u1) in across.clone() {
                        if w > 0.0 && h > 0.0 {
                            self.elements.push(MenuElement::SubImage {
                                x,
                                y,
                                w,
                                h,
                                sprite: *sprite,
                                src_rect: [u0, v0, u1, v1],
                                tint: color,
                            });
                        }
                    }
                }
            }
            Picture::Layers(layers) => {
                for layer in layers {
                    self.picture(layer, rect, part, full);
                }
            }
            Picture::Progress {
                fills,
                empty,
                full: filled,
            } => {
                if let Some(empty) = empty {
                    self.picture(empty, rect, part, full);
                }
                if let Some(filled) = filled {
                    self.picture(filled, rect, fills.part(full), full);
                }
            }
            Picture::Item { stack, scale } => self.item(stack, *scale, shown),
            Picture::Title { style, text } => {
                let line = self.says.or(text.as_ref()).or(self.title.first());
                if let Some(line) = line {
                    self.title(line, style, shown);
                }
            }
            Picture::Filled(color) => self.fill([x, y, w, h], *color),
            Picture::Border { color, width } => {
                // A width below nothing goes inwards.
                let line = width.abs() * self.panel.scale;
                let out = if *width > 0.0 { line } else { 0.0 };
                let (x, y, w, h) = (x - out, y - out, w + 2.0 * out, h + 2.0 * out);
                self.fill([x, y, w, line], *color);
                self.fill([x, y + h - line, w, line], *color);
                self.fill([x, y + line, line, h - 2.0 * line], *color);
                self.fill([x + w - line, y + line, line, h - 2.0 * line], *color);
            }
        }
    }

    fn fill(&mut self, [x, y, w, h]: [f32; 4], color: [f32; 4]) {
        self.elements.push(MenuElement::Rect {
            x,
            y,
            w,
            h,
            corner_radius: 0.0,
            color,
        });
    }

    fn text(&mut self, x: f32, y: f32, spans: &Spans, shadow: bool) {
        self.sized(x, y, spans, shadow, FONT_SIZE);
    }

    fn sized(&mut self, x: f32, y: f32, spans: &Spans, shadow: bool, size: f32) {
        let [x, y, ..] = self.panel.rect([x, y.floor(), 0.0, 0.0]);
        self.elements.push(MenuElement::McText {
            x,
            y,
            spans: spans.clone(),
            scale: size * self.panel.scale,
            centered: false,
            shadow,
        });
    }

    /// The colour that is written in hexadecimal in the field next to `at`.
    fn typed_color(&self, at: usize) -> [f32; 4] {
        let mut after = self.screen.widgets.iter().zip(self.shows).skip(at + 1);
        let field = after.find(|(widget, _)| matches!(widget.kind, Kind::Field { .. }));
        let text = field.and_then(|(_, shows)| shows.lines.first());
        finds::solid(&text.map(|line| span_text(line)).unwrap_or_default())
    }

    fn item(&mut self, stack: &ItemStack, scale: f32, rect: [f32; 4]) {
        if let ItemStack::Present(data) = stack {
            let [x, y, w, h] = self.panel.rect(rect);
            let (x, y) = (x + w * (1.0 - scale) / 2.0, y + h * (1.0 - scale) / 2.0);
            common::push_item_icon(self.elements, x, y, w * scale, self.panel.scale, data);
        }
    }

    /// A text, as much of it as there is room for.
    fn cut(&mut self, rect: [f32; 4], line: &Spans) {
        let [x, y, w, h] = self.panel.rect(rect);
        self.elements.push(MenuElement::ScissorPush { x, y, w, h });
        self.text(rect[0], rect[1], line, false);
        self.elements.push(MenuElement::ScissorPop);
    }

    /// A field and what is written in it.
    fn field(&mut self, at: usize, shows: &Shows, bordered: bool, rect: [f32; 4]) {
        let [x, y, w, h] = rect;
        let typing = self.typing.filter(|(field, _)| *field == at);
        if bordered {
            let edge = if typing.is_some() { WHITE } else { FIELD_EDGE };
            let (outer, inner) = (self.panel.rect(rect), [x + 1.0, y + 1.0, w - 2.0, h - 2.0]);
            self.fill(outer, edge);
            let inner = self.panel.rect(inner);
            self.fill(inner, [0.0, 0.0, 0.0, 1.0]);
        }
        let left = if bordered { x + 4.0 } else { x + 2.0 };
        let top = if bordered {
            y + (h - 8.0) / 2.0
        } else {
            y + (h - LINE) / 2.0 + 1.0
        };
        let Some((_, field)) = typing else {
            for line in shows.lines.iter().take(1) {
                self.text(left, top, line, true);
            }
            return;
        };
        let Some(widget) = self.screen.widgets.get(at) else {
            return;
        };
        let around = self.around;
        let width = |text: &str| (around.width)(text, FONT_SIZE);
        let info = field.render_info(field_width(widget), true, &width);
        let held = shows.lines.first().map(|line| span_text(line));
        let color = match widget.kind {
            // What it can't hold is red.
            _ if held.unwrap_or_default() != field.value() => argb32(REFUSED),
            Kind::Field { color, .. } => color,
            _ => WHITE,
        };
        let value = &field.value()[info.display_start..info.display_end];
        self.text(
            left,
            top,
            &vec![TextSpan::new(value.to_owned(), color)],
            true,
        );
        if info.caret_visible {
            let before = width(&value[..info.caret_byte]);
            let caret = vec![TextSpan::new("_".to_owned(), color)];
            self.text(left + before, top, &caret, true);
        }
    }

    /// Lines of text, broken where they get wider than `limit`, if that is
    /// anything.
    fn broken(&self, limit: f32, lines: &[Spans]) -> Vec<Spans> {
        let limit = if limit > 0.0 { limit } else { f32::MAX };
        let around = self.around;
        let width = |line: &[TextSpan]| (around.spans_width)(line, FONT_SIZE);
        lines
            .iter()
            // A formatting code has no width, and ends with its own piece.
            .flat_map(|line| crate::ui::chat::wrap_spans(&font_spans(line), limit, &width))
            .collect()
    }

    /// Such lines, with their buttons and what they say to the mouse.
    fn lines(&mut self, at: usize, rect: [f32; 4], centred: bool, lines: &[Spans]) {
        let [x, y, limit, space] = rect;
        let around = self.around;
        for (row, line) in self.broken(limit, lines).iter().enumerate() {
            let step = if centred { LINE + space } else { LINE + 2.0 };
            let top = y + row as f32 * step;
            let mut left = x;
            if centred {
                left += ((limit - (around.spans_width)(line, FONT_SIZE)) / 2.0).floor();
            }
            self.text(left, top, line, true);
            for span in line {
                let width = (around.spans_width)(std::slice::from_ref(span), FONT_SIZE);
                let rect = [left, top, width, LINE + space];
                left += width;
                let Some(style) = &span.component_style else {
                    continue;
                };
                let tips = match &style.hover_event {
                    Some(HoverEvent::Text(text)) => vec![format_component_spans(text, WHITE)],
                    _ => Vec::new(),
                };
                let word = match &style.click_event {
                    Some(ClickEvent::RunCommand(word)) => word.strip_prefix(PRESS),
                    _ => None,
                };
                if word.is_some() || !tips.is_empty() {
                    let press = if word.is_some() {
                        Press::Text
                    } else {
                        Press::Nothing
                    };
                    let word = word.unwrap_or_default().to_owned();
                    self.take(at, rect, press, &[], Some((tips, word)));
                }
            }
        }
    }
}

/// Where the icon is in a tab or side button.
fn inner([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    [x + (w - ICON) / 2.0, y + (h - ICON) / 2.0, ICON, ICON]
}
