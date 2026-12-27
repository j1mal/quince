//! Draws an LDLib screen, and turns clicks on it into messages.

use std::time::Instant;

use pomme_item::ItemStack;
use pomme_protocol::wire::write_varint;
use serde_json::json;

use super::wire::{Shows, State};
use super::{Extra, Fills, Kind, Picture, Screen, Spans, WHITE, Widget, fluids, spans};
use crate::player::menu_click::ContainerKind;
use crate::renderer::pipelines::menu_overlay::{MenuElement, TooltipLine};
use crate::ui::common::{self, FONT_SIZE};
use crate::ui::container::{
    ContainerInput, ContainerResult, DragState, Panel, SlotCtx, gesture_result, push_backdrop,
    push_cursor_stack,
};
use crate::ui::recorded_screen::Around;
use crate::ui::text::{TextSpan, span_text};

const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const LINE: f32 = 9.0;
/// GregTech's tabs are this large, and start this far down.
const TAB: f32 = 24.0;
const TAB_START: f32 = 8.0;
/// The icon in a tab or side button.
const ICON: f32 = 16.0;

const TILE: f32 = 16.0;
/// The largest side of a tank's fluid, in GUI units.
const MAX_TANK: f32 = 1024.0;

/// What a click there is for.
#[derive(Clone, Copy)]
enum Press {
    Nothing,
    Button,
    Switch,
    Tank,
}

/// A place that takes the mouse.
struct Spot<'a> {
    rect: [f32; 4],
    widget: &'a Widget,
    /// Its place in the screen.
    at: usize,
    press: Press,
    tips: &'a [Spans],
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
        spots: Vec::new(),
        slots: Vec::new(),
    };
    view.widget(0, [0.0, 0.0]);
    let View {
        spots,
        slots: places,
        ..
    } = view;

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
    let used = match (spot, button) {
        (Some(spot), Some(button)) => state.press(spot, button as u32, input.shift, around),
        _ => false,
    };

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
        if !lines.is_empty() {
            let lines = lines.into_iter().map(TooltipLine::from_spans).collect();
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

    /// Does what a click on `spot` does; whether it was for that.
    fn press(&mut self, spot: &Spot, button: u32, shift: bool, around: &Around) -> bool {
        let mut data = Vec::new();
        match spot.press {
            Press::Nothing => return false,
            Press::Button | Press::Switch => {
                write_varint(&mut data, button);
                data.extend([u8::from(shift), u8::from(around.control)]);
            }
            Press::Tank => data.push(shift.into()),
        }
        // The client flips a switch at once and tells how it is then.
        if matches!(spot.press, Press::Switch)
            && let Some(shows) = self.shows.get_mut(spot.at)
        {
            shows.on = !shows.on;
            data.push(shows.on.into());
        }
        self.act(around.menu, spot.widget, 1, &data);
        self.pressed = true;
        true
    }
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
    spots: Vec<Spot<'static>>,
    /// The slots by number, and where their items go.
    slots: Vec<(u16, [f32; 2])>,
}

impl View<'_> {
    /// Draws a widget and those in it, whose parent is at `[left, top]`.
    fn widget(&mut self, at: usize, [left, top]: [f32; 2]) {
        let screen = self.screen;
        let (Some(widget), Some(shows)) = (screen.widgets.get(at), self.shows.get(at)) else {
            return;
        };
        if shows.hidden {
            return;
        }
        let [x, y, w, h] = widget.rect;
        let rect = [left + x, top + y, w, h];
        let [x, y, ..] = rect;
        let full = shows.progress;
        if let Some(picture) = &widget.background {
            self.picture(picture, rect, WHOLE, full);
        }
        let mut press = Press::Nothing;
        match &widget.kind {
            Kind::Progress(Some(picture)) => self.picture(picture, rect, WHOLE, full),
            Kind::Label { shadow, .. } => {
                for (row, line) in shows.lines.iter().enumerate() {
                    self.text(x, y + row as f32 * (LINE + 2.0), line, *shadow);
                }
            }
            Kind::Lines { limit } => self.lines(x, y, *limit, &shows.lines),
            Kind::Field { .. } => {
                for line in &shows.lines {
                    self.text(x, y + ((h - LINE) / 2.0).max(0.0), line, true);
                }
            }
            Kind::Tank {
                fills,
                amount,
                clicked,
                ..
            } => {
                self.tank(shows, *fills, *amount, rect);
                if *clicked {
                    press = Press::Tank;
                }
            }
            Kind::Switch { base, pressed } => {
                let picture = if shows.on { pressed } else { base };
                if let Some(picture) = picture {
                    self.picture(picture, rect, WHOLE, 0.0);
                }
                press = Press::Switch;
            }
            Kind::Button | Kind::Cycle | Kind::Shown { button: true } => press = Press::Button,
            Kind::Slot(num) => self.slots.push((*num, [x + 1.0, y + 1.0])),
            _ => {}
        }
        if let Some(picture) = &widget.hover
            && self.panel.holds(self.cursor, rect)
        {
            self.picture(picture, rect, WHOLE, full);
        }
        if let Some(picture) = &widget.overlay {
            self.picture(picture, rect, WHOLE, full);
        }
        let tank = matches!(widget.kind, Kind::Tank { .. });
        let hovers = tank || !matches!(press, Press::Nothing) || !widget.tips.is_empty();
        if hovers && !widget.inactive {
            self.spots.push(Spot {
                rect,
                widget,
                at,
                press,
                tips: &widget.tips,
            });
        }
        for &child in &widget.children {
            self.widget(child, [x, y]);
        }
        match &widget.kind {
            Kind::Side(side) => self.side(at, side, shows.on, rect),
            Kind::Tabs { tabs, tab, chosen } => {
                for (row, extra) in tabs.iter().enumerate() {
                    let back = if row == 0 { chosen } else { tab };
                    let rect = [x, y + TAB_START + row as f32 * TAB, TAB, TAB];
                    if let Some(back) = back {
                        self.picture(back, rect, WHOLE, 0.0);
                    }
                    self.extra(at, extra, extra.icon.as_ref(), rect);
                }
            }
            Kind::Notes(notes) => {
                let shown = notes.iter().filter(|note| !note.hidden);
                for (row, note) in shown.enumerate() {
                    let rect = [x, y + row as f32 * (w + 2.0), w, w];
                    if let Some(icon) = &note.icon {
                        self.picture(icon, rect, WHOLE, 0.0);
                    }
                    self.spot(at, note, rect);
                }
            }
            _ => {}
        }
    }

    /// The icon of a button beside the window; its own button takes the click.
    fn side(&mut self, at: usize, side: &'static Extra, on: bool, rect: [f32; 4]) {
        let states = side.states.as_ref();
        let icon = states.map(|[off, pressed]| if on { pressed } else { off });
        let taker = self
            .spots
            .pop_if(|spot| matches!(spot.press, Press::Button));
        self.extra(at, side, icon.or(side.icon.as_ref()), rect);
        if let (Some(taker), Some(spot)) = (taker, self.spots.last_mut()) {
            (spot.widget, spot.at, spot.press) = (taker.widget, taker.at, taker.press);
        }
    }

    fn extra(&mut self, at: usize, extra: &'static Extra, icon: Option<&Picture>, rect: [f32; 4]) {
        let [x, y, w, h] = rect;
        let inner = [x + (w - ICON) / 2.0, y + (h - ICON) / 2.0, ICON, ICON];
        if let Some(icon) = icon {
            self.picture(icon, inner, WHOLE, 0.0);
        }
        self.spot(at, extra, rect);
    }

    fn spot(&mut self, at: usize, extra: &'static Extra, rect: [f32; 4]) {
        let screen = self.screen;
        if let Some(widget) = screen.widgets.get(at) {
            self.spots.push(Spot {
                rect,
                widget,
                at,
                press: Press::Nothing,
                tips: &extra.tips,
            });
        }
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
                                tint: *color,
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
            Picture::Item(stack) => {
                if let ItemStack::Present(data) = stack {
                    common::push_item_icon(self.elements, x, y, w, self.panel.scale, data);
                }
            }
            Picture::Title { color, shadow } => {
                let Some(line) = self.title.first() else {
                    return;
                };
                let mut line = line.clone();
                for span in &mut line {
                    if span.color == WHITE {
                        span.color = *color;
                    }
                }
                let size = FONT_SIZE * self.panel.scale;
                let width = (self.around.width)(&span_text(&line), size) / self.panel.scale;
                // One too long for its place rolls by in the mod; here it is
                // cut.
                let left = shown[0] + ((shown[2] - width) / 2.0).max(0.0);
                let clipped = width > shown[2];
                if clipped {
                    self.elements.push(MenuElement::ScissorPush { x, y, w, h });
                }
                self.text(
                    left.floor(),
                    shown[1] + (shown[3] - LINE) / 2.0,
                    &line,
                    *shadow,
                );
                if clipped {
                    self.elements.push(MenuElement::ScissorPop);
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
        let [x, y, ..] = self.panel.rect([x, y.floor(), 0.0, 0.0]);
        self.elements.push(MenuElement::McText {
            x,
            y,
            spans: spans.clone(),
            scale: FONT_SIZE * self.panel.scale,
            centered: false,
            shadow,
        });
    }

    /// Lines of text, broken where they get wider than `limit`, if that is
    /// anything.
    fn lines(&mut self, x: f32, y: f32, limit: f32, lines: &[Spans]) {
        let size = FONT_SIZE * self.panel.scale;
        let limit = if limit > 0.0 { limit } else { f32::MAX };
        let around = self.around;
        let scale = self.panel.scale;
        let width = |line: &[TextSpan]| (around.width)(&span_text(line), size) / scale;
        let broken: Vec<Spans> = lines
            .iter()
            .flat_map(|line| crate::ui::chat::wrap_spans(line, limit, &width))
            .collect();
        for (row, line) in broken.iter().enumerate() {
            self.text(x, y + row as f32 * (LINE + 2.0), line, true);
        }
    }
}
