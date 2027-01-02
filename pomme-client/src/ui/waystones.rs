//! Waystones' screens: where to travel, and a waystone's name. Laid out as
//! the mod's own.

use super::common::rgb;
use super::mod_screens::{Action, Frame, GRAY, TITLE, YELLOW};
use super::text_edit::{SystemClipboard, TextFieldState, TextInputEvent};
use crate::net::waystones::{Menu, Message, Waystone, sort};

/// `EditBox`'s colours.
const EDGE: u32 = 0xA0_A0A0;
const TYPED: u32 = 0xE0_E0E0;
const CARET: u32 = 0xD0_D0D0;
const WIDTH: f32 = 200.0;
const ROW: f32 = 22.0;
/// The mod's limit on a name.
const MAX_NAME: usize = 128;

/// Where the player is, for how far each waystone is.
pub struct Here<'a> {
    pub dimension: &'a str,
    pub at: glam::DVec3,
    pub creative: bool,
}

pub struct Waystones {
    menu: Menu,
    /// The search, or the name being given.
    field: TextFieldState,
    page: usize,
    global: bool,
    pub leaving: bool,
}

impl Waystones {
    pub fn new(menu: Menu) -> Self {
        let mut field = TextFieldState::new(MAX_NAME);
        let mut global = false;
        if let Menu::Settings(waystone) = &menu {
            field.set_value(&waystone.name, WIDTH, &|text| text.len() as f32 * 6.0);
            global = waystone.global;
        }
        Self {
            menu,
            field,
            page: 0,
            global,
            leaving: false,
        }
    }

    pub fn build(&mut self, frame: &mut Frame, here: &Here, actions: &mut Vec<Action>) {
        if self.leaving {
            actions.push(Action::CloseMenu);
            return;
        }
        let x = ((frame.w - WIDTH) / 2.0).floor();
        match &mut self.menu {
            Menu::Select { from, to, own } => {
                let top = if from.is_some() { 34.0 } else { 14.0 };
                if let Some(from) = from {
                    let area = [x, 6.0, WIDTH, 22.0];
                    frame.text(
                        x,
                        6.0,
                        WIDTH,
                        words("waystone_selection.current_location"),
                        YELLOW,
                    );
                    let line = format!("{} (rename)", name(from));
                    let color = if frame.hovers(area) { YELLOW } else { TITLE };
                    frame.text(x, 17.0, WIDTH, &line, color);
                    if frame.clicks(area) {
                        actions.push(Action::Send(from.request_edit()));
                    }
                }
                field(
                    frame,
                    [x, top, WIDTH, 18.0],
                    &mut self.field,
                    "Search waystones",
                );
                let list = Shown {
                    from: from.as_ref(),
                    here,
                    own: *own,
                };
                let query = self.field.value().to_lowercase();
                list.build(frame, x, top + 24.0, to, &query, &mut self.page, actions);
            }
            Menu::Settings(waystone) => {
                let y = (frame.h / 2.0).floor() - 20.0;
                let done = frame.typed.iter().any(|event| {
                    use winit::keyboard::KeyCode::{Enter, NumpadEnter};
                    matches!(
                        event,
                        TextInputEvent::Key {
                            code: Enter | NumpadEnter,
                            ..
                        }
                    )
                });
                frame.text(x, y - 14.0, WIDTH, "Name of this waystone", TITLE);
                field(frame, [x, y, WIDTH, 20.0], &mut self.field, "");
                if here.creative && waystone.is_waystone() {
                    let mark = if self.global { "x" } else { "" };
                    if frame.button([x, y + 30.0, 20.0, 20.0], mark, true) {
                        self.global = !self.global;
                    }
                    let label = words("waystone_settings.is_global");
                    frame.text(x + 25.0, y + 36.0, 74.0, label, TITLE);
                }
                let label = crate::lang::translate("gui.done").unwrap_or("Done");
                if frame.button([x + 100.0, y + 30.0, 100.0, 20.0], label, true) || done {
                    let edit = waystone.edit(self.field.value().trim(), self.global);
                    actions.push(Action::Send(edit));
                    actions.push(Action::CloseMenu);
                }
            }
        }
    }
}

struct Shown<'a> {
    from: Option<&'a Waystone>,
    here: &'a Here<'a>,
    own: bool,
}

impl Shown<'_> {
    #[allow(clippy::too_many_arguments)]
    fn build(
        &self,
        frame: &mut Frame,
        x: f32,
        top: f32,
        all: &mut Vec<Waystone>,
        query: &str,
        page: &mut usize,
        actions: &mut Vec<Action>,
    ) {
        if all.is_empty() {
            let line = words("waystone_selection.no_waystones_activated");
            frame.paragraph(x, top + 6.0, WIDTH, line, [1.0, 0.33, 0.33, 1.0]);
            return;
        }
        let found: Vec<_> = (0..all.len())
            .filter(|&index| query.is_empty() || name(&all[index]).to_lowercase().contains(query))
            .collect();
        let fits = (((frame.h - top - 30.0) / ROW) as usize).max(1);
        let pages = found.len().div_ceil(fits).max(1);
        *page = (*page).min(pages - 1);
        let mut y = top;
        let mut change = None;
        for (place, &index) in found.iter().enumerate().skip(*page * fits).take(fits) {
            let waystone = &all[index];
            let row = [x, y, WIDTH, 20.0];
            let is_here = self.from.is_some_and(|from| from.id == waystone.id);
            if frame.button(row, "", !is_here) {
                actions.push(Action::Send(waystone.select()));
            }
            let far = self.distance(waystone);
            let color = match (is_here, waystone.global) {
                (true, _) => GRAY,
                (_, true) => YELLOW,
                _ => TITLE,
            };
            frame.text(x + 6.0, y + 6.0, WIDTH - 60.0, name(waystone), color);
            let span = super::text::TextSpan::new(far.clone(), GRAY);
            let far_w = (frame.spans_width)(&[span], super::common::FONT_SIZE);
            frame.text(x + WIDTH - 4.0 - far_w, y + 6.0, far_w + 1.0, &far, GRAY);
            if self.own {
                let mut arrow = |dx: f32, label: &str, other: Option<&usize>| {
                    let at = [x + WIDTH + dx, y + 3.0, 14.0, 14.0];
                    if frame.button(at, label, other.is_some()) {
                        change = other.map(|&other| Change::Swap(index, other));
                    }
                };
                let above = place.checked_sub(1).and_then(|above| found.get(above));
                arrow(4.0, "^", above);
                arrow(20.0, "v", found.get(place + 1));
                let forget = [x + WIDTH + 36.0, y + 3.0, 14.0, 14.0];
                if frame.button(forget, "x", !waystone.global || self.here.creative) {
                    change = Some(Change::Forget(index));
                }
                if frame.hovers(forget) {
                    frame.tooltip(&[(
                        "Take it off this list. Clicking the waystone itself brings it back.",
                        TITLE,
                    )]);
                }
            }
            y += ROW;
        }
        match change {
            Some(Change::Swap(a, b)) => {
                actions.push(Action::Send(sort(a, b)));
                actions.push(Action::Waystones(Message::Swapped(a, b)));
                all.swap(a, b);
            }
            Some(Change::Forget(index)) => {
                let gone = all.remove(index);
                actions.push(Action::Send(gone.forget()));
                actions.push(Action::Waystones(Message::Forgotten(gone.id)));
            }
            None => {}
        }
        if pages > 1 {
            let next = words("waystone_selection.next_page");
            let previous = words("waystone_selection.previous_page");
            let turn = -frame.pointer.scroll;
            if frame.button([x, y + 4.0, 95.0, 20.0], previous, *page > 0)
                || turn < 0.0 && *page > 0
            {
                *page -= 1;
            } else if frame.button([x + 105.0, y + 4.0, 95.0, 20.0], next, *page + 1 < pages)
                || turn > 0.0 && *page + 1 < pages
            {
                *page += 1;
            }
        }
    }

    fn distance(&self, waystone: &Waystone) -> String {
        if waystone.dimension != self.here.dimension {
            let path = waystone.dimension.rsplit(':').next().unwrap_or_default();
            return path.replace(['_', '/'], " ");
        }
        let (x, y, z) = waystone.at;
        let at = glam::DVec3::new(x.into(), y.into(), z.into()) + 0.5;
        let blocks = at.distance(self.here.at);
        if blocks < 10_000.0 {
            format!("{}m", blocks as i32)
        } else {
            format!("{:.1}km", blocks / 1000.0)
        }
    }
}

enum Change {
    Swap(usize, usize),
    Forget(usize),
}

/// Always has the keyboard, as it is the only field there is.
pub fn field(frame: &mut Frame, rect: [f32; 4], state: &mut TextFieldState, hint: &str) {
    field_of(frame, rect, state, hint, true);
}

/// A field that may be one of several; `focused` has the keyboard.
pub fn field_of(
    frame: &mut Frame,
    rect: [f32; 4],
    state: &mut TextFieldState,
    hint: &str,
    focused: bool,
) {
    let [x, y, w, h] = rect;
    let width_of = frame.spans_width;
    let width = |text: &str| {
        let span = super::text::TextSpan::new(text.to_owned(), TITLE);
        width_of(&[span], super::common::FONT_SIZE)
    };
    let typed = if focused { frame.typed } else { &[] };
    for event in typed {
        state.handle(event, &mut SystemClipboard, w - 8.0, &width);
    }
    // `EditBox`: its edge lies around it.
    let edge = if focused { TITLE } else { rgb(EDGE) };
    let around = [x - 1.0, y - 1.0, w + 2.0, h + 2.0];
    frame.panel(around, [0.0, 0.0, 0.0, 1.0], edge);
    let info = state.render_info(w - 8.0, focused, &width);
    let shown = &state.value()[info.display_start..info.display_end];
    let text_y = y + ((h - 8.0) / 2.0).floor();
    if shown.is_empty() && !focused && !hint.is_empty() {
        frame.text(x + 4.0, text_y, w - 8.0, hint, GRAY);
        return;
    }
    frame.text(x + 4.0, text_y, w, shown, rgb(TYPED));
    if info.caret_visible {
        let caret = x + 4.0 + width(&shown[..info.caret_byte]);
        if info.insert_mode {
            frame.rect([caret, text_y - 1.0, 1.0, 11.0], rgb(CARET));
        } else {
            let gap = if shown.is_empty() { 0.0 } else { 1.0 };
            frame.text(caret + gap, text_y, w, "_", rgb(TYPED));
        }
    }
}

fn name(waystone: &Waystone) -> &str {
    if waystone.name.is_empty() {
        words("waystone_selection.unnamed_waystone")
    } else {
        &waystone.name
    }
}

fn words(key: &'static str) -> &'static str {
    crate::lang::translate(&format!("gui.waystones.{key}")).unwrap_or(key)
}
