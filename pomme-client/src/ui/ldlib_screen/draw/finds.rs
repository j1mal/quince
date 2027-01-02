//! Draws a prospector's map and the channels of an ender link, and the lists
//! that go with them.

use pomme_item::ItemStack;
use pomme_protocol::wire::write_utf;

use super::super::finds::{CHUNK, Channel, Land, Mode, name};
use super::super::{Fills, Kind, Picture, Screen};
use super::{Press, Spot, State, View, WHITE, WHOLE, argb32, fluids};
use crate::ui::recorded_screen::Around;
use crate::ui::text::TextSpan;

/// How much room a row of the map's list takes, and one of the channels'.
const ROW: f32 = 15.0;
const CHANNEL: f32 = 22.0;
/// The rows of channels, and the parts of one.
const CHANNEL_SIZE: [f32; 2] = [156.0, 16.0];
/// The most rows that a search shows at once.
const RESULTS: usize = 10;
const WORDS: f32 = CHANNEL_SIZE[0] - 3.0 * 18.0;
/// LDLib's red and grey, and what lies over the chunk under the mouse.
const RED: u32 = 0xFF9D_0122;
const DARK: u32 = 0xFF66_6666;
const OVER: u32 = 0x4B6C_6C6C;
/// An ender link's messages: another channel, whether its list is shown, and
/// the channel whose words are to go.
const CHOOSE: u32 = 0;
const LIST: u32 = 100;
const CLEAR: u32 = 200;

/// The group of a map or of channels that the list at `at` goes with.
fn owner(screen: &Screen, at: usize) -> Option<usize> {
    let mut groups = screen.widgets.iter();
    groups.position(|widget| list(screen, widget) == Some(at))
}

fn list(screen: &Screen, widget: &super::Widget) -> Option<usize> {
    match widget.kind {
        Kind::Chart(_) => {
            let side = screen.widgets.get(*widget.children.get(1)?)?;
            side.children.first().copied()
        }
        Kind::Channels { .. } => widget.children.get(2).copied(),
        _ => None,
    }
}

/// The search box of the map at `at`: itself, its field, and the group for what
/// it finds.
fn search(screen: &Screen, at: usize) -> Option<[usize; 3]> {
    let side = screen.widgets.get(at)?.children.get(1)?;
    let own = *screen.widgets.get(*side)?.children.get(1)?;
    let [field, results] = screen.widgets.get(own)?.children[..] else {
        return None;
    };
    Some([own, field, results])
}

/// The group of channels that the switch at `at` opens the list of.
fn opens(screen: &Screen, at: usize) -> Option<usize> {
    let mut groups = screen.widgets.iter();
    groups.position(|widget| {
        let title = widget.children.first();
        let title = title.and_then(|&title| screen.widgets.get(title));
        matches!(widget.kind, Kind::Channels { .. })
            && title.is_some_and(|title| title.children.first() == Some(&at))
    })
}

impl State {
    /// A press on the switch for the list of channels shows it instead of the
    /// rest, and asks for it.
    pub(super) fn open_channels(&mut self, screen: &Screen, switch: usize, menu: i32) {
        let Some(group) = opens(screen, switch).and_then(|at| screen.widgets.get(at)) else {
            return;
        };
        self.listed = !self.listed;
        let listed = self.listed;
        for (child, hidden) in [(1, listed), (2, !listed)] {
            let shows = group.children.get(child);
            if let Some(shows) = shows.and_then(|&at| self.shows.get_mut(at)) {
                shows.hidden = hidden;
            }
        }
        self.act(menu, group, LIST, &[listed.into()]);
    }

    /// A press on a row of such a list. Whether it was for that.
    pub(super) fn press_row(&mut self, screen: &Screen, spot: &Spot, around: &Around) -> bool {
        match spot.press {
            Press::Found(row) => {
                let land = &mut self.land;
                land.only = row
                    .checked_sub(1)
                    .and_then(|row| land.found.get(row))
                    .cloned();
            }
            Press::Named(row) => {
                let Kind::Chart(chart) = &spot.widget.kind else {
                    return false;
                };
                let land = &mut self.land;
                land.only = land.found.get(row).cloned();
                // The field says what was chosen.
                let field = search(screen, spot.at).map(|[_, field, _]| field);
                let shows = field.and_then(|at| self.shows.get_mut(at));
                if let (Some(id), Some(shows)) = (&land.only, shows) {
                    shows.lines = vec![name(chart, land.mode.unwrap_or(Mode::Ores), id)];
                }
            }
            Press::Channel(row) | Press::Clear(row) => {
                let group = owner(screen, spot.at).and_then(|at| screen.widgets.get(at));
                let channel = self.channels.get(row).map(|channel| channel.color.clone());
                let (Some(group), Some(channel)) = (group, channel) else {
                    return false;
                };
                let mut data = Vec::new();
                if let (Press::Clear(_), Kind::Channels { prefix, .. }) = (spot.press, &group.kind)
                {
                    write_utf(&mut data, &format!("{prefix}{channel}"));
                    self.act(around.menu, group, CLEAR, &data);
                    self.act(around.menu, group, LIST, &[1]);
                } else if self.channel.as_ref() != Some(&channel) {
                    write_utf(&mut data, &channel);
                    self.channel = Some(channel);
                    self.act(around.menu, group, CHOOSE, &data);
                } else {
                    return true;
                }
            }
            _ => return false,
        }
        self.pressed = true;
        true
    }
}

impl View<'_> {
    /// How far down the rows in the list at `at` go.
    pub(super) fn rows_bottom(&self, at: usize) -> f32 {
        let screen = self.screen;
        let kind = owner(screen, at).and_then(|at| screen.widgets.get(at));
        match kind.map(|group| &group.kind) {
            Some(Kind::Chart(_)) => (self.land.found.len() + 1) as f32 * ROW,
            Some(Kind::Channels { .. }) => self.channels.len() as f32 * CHANNEL + 1.0,
            _ => 0.0,
        }
    }

    /// The rows that the client puts in the list at `at`.
    pub(super) fn rows(&mut self, at: usize, [x, y]: [f32; 2], wide: f32) {
        let screen = self.screen;
        let group = owner(screen, at).and_then(|at| screen.widgets.get(at));
        match group.map(|group| &group.kind) {
            Some(Kind::Chart(chart)) => {
                let land = self.land;
                let mode = land.mode.unwrap_or(Mode::Ores);
                // "All" is in the export, and stands first.
                for row in 0..=land.found.len() {
                    let rect = [x, y + row as f32 * ROW, wide, ROW];
                    let id = row.checked_sub(1).and_then(|row| land.found.get(row));
                    if let Some(id) = id {
                        let icon = [x, rect[1], ROW, ROW];
                        if mode == Mode::Fluids {
                            self.fluid(id, icon);
                        } else if let Some(Picture::Item { stack, scale }) =
                            chart.resource(id).and_then(|found| found.icon.as_ref())
                        {
                            self.item(stack, *scale, icon);
                        }
                        let words = name(chart, mode, id);
                        self.text(x + ROW, rect[1] + 3.0, &words, true);
                    }
                    if land.only.as_ref() == id {
                        self.edge(rect, -1.0);
                    }
                    self.take(at, rect, Press::Found(row), &[], None);
                }
            }
            Some(Kind::Channels { clear, slot, .. }) => {
                let channels = self.channels;
                let current = self.channel.map(str::to_owned).or_else(|| self.typed(at));
                for (row, channel) in channels.iter().enumerate() {
                    let [w, h] = CHANNEL_SIZE;
                    let (x, y) = (x + 10.0, y + 1.0 + row as f32 * CHANNEL);
                    self.swatch([x, y, h, h], solid(&channel.color));
                    let high = if channel.says.is_empty() { 4.0 } else { 0.0 };
                    let black = [0.0, 0.0, 0.0, 1.0];
                    let words = vec![TextSpan::new(channel.color.clone(), black)];
                    let left = (WORDS - (self.around.spans_width)(&words, super::FONT_SIZE)) / 2.0;
                    self.text(x + h + 2.0 + left.max(0.0), y + high, &words, false);
                    if !channel.says.is_empty() {
                        let gray = argb32(0xFF55_5555);
                        let words = vec![TextSpan::new(channel.says.clone(), gray)];
                        let left = WORDS - (self.around.spans_width)(&words, super::FONT_SIZE);
                        let left = (left / 2.0).max(0.0);
                        let place = [x + h + 2.0 + left, y + 9.0, WORDS - left, 9.0];
                        self.cut(place, &words);
                    }
                    let rect = [x, y, w, h];
                    if current.as_ref() == Some(&channel.color) {
                        self.edge(rect, 1.0);
                    }
                    self.take(at, rect, Press::Channel(row), &[], None);
                    let inside = [x + w - 2.0 * h - 2.0, y];
                    self.inside(channel, slot.as_ref(), inside);
                    if let Some(clear) = clear {
                        let button = [x + w - h, y, h, h];
                        self.picture(clear, button, WHOLE, 0.0);
                        self.take(at, button, Press::Clear(row), &[], None);
                    }
                }
            }
            _ => {}
        }
    }

    /// The item or the fluid of a channel.
    fn inside(&mut self, channel: &Channel, slot: Option<&Picture>, [x, y]: [f32; 2]) {
        // Only what holds a fluid says how much fits.
        let tank = channel.fluid.capacity > 0;
        let size = if tank { 16.0 } else { 18.0 };
        if let Some(slot) = slot {
            self.picture(slot, [x, y, size, size], WHOLE, 0.0);
        }
        if tank {
            self.tank(&channel.fluid, Fills::Whole, true, [x, y, size, size]);
            return;
        }
        let place = [x + 1.0, y + 1.0, 16.0, 16.0];
        self.item(&channel.item, 1.0, place);
        let many = match &channel.item {
            ItemStack::Present(stack) if stack.count != 1 => stack.count.to_string(),
            _ => return,
        };
        let many = vec![TextSpan::new(many, WHITE)];
        let wide = (self.around.spans_width)(&many, super::FONT_SIZE);
        self.text(x + 18.0 - wide, y + 10.0, &many, true);
    }

    /// What the search box of the map at `at` finds for what is being typed,
    /// over all else.
    pub(super) fn search(&mut self, at: usize, [x, y]: [f32; 2]) {
        let (screen, land) = (self.screen, self.land);
        let Some([own, field, results]) = search(screen, at) else {
            return;
        };
        let typed = self.typing.filter(|(typed, _)| *typed == field);
        let Some((_, typed)) = typed.filter(|(_, typed)| !typed.value().is_empty()) else {
            return;
        };
        let places = [screen.widgets[at].children[1], own, results];
        let places = places.map(|at| &screen.widgets[at]);
        let [left, top] = places.iter().fold([x, y], |[x, y], widget| {
            [x + widget.rect[0], y + widget.rect[1]]
        });
        let Kind::Chart(chart) = &screen.widgets[at].kind else {
            return;
        };
        let found = chart.named(land, typed.value());
        let wide = places[2].rect[2];
        let high = found.len().min(RESULTS) as f32 * ROW;
        let all = [left, top, wide, high];
        if self.around.wheel != 0.0 && self.panel.holds(self.cursor, all) {
            let far = self.scrolled.entry(results).or_default();
            *far -= self.around.wheel.signum();
        }
        let more = found.len().saturating_sub(RESULTS) as f32;
        let far = self.scrolled.entry(results).or_default();
        *far = far.clamp(0.0, more);
        let first = *far as usize;
        // It hides the list below it.
        self.take(at, all, Press::Nothing, &[], None);
        if let Some(behind) = &places[2].background {
            self.picture(behind, all, WHOLE, 0.0);
        }
        let mode = land.mode.unwrap_or(Mode::Ores);
        for (row, &place) in found.iter().skip(first).take(RESULTS).enumerate() {
            let rect = [left, top + row as f32 * ROW, wide, ROW];
            let words = name(chart, mode, &land.found[place]);
            let spare = wide - (self.around.spans_width)(&words, super::FONT_SIZE);
            let start = left + (spare / 2.0).max(0.0).floor();
            self.text(start, rect[1] + 3.0, &words, true);
            if self.panel.holds(self.cursor, rect) {
                self.edge(rect, -1.0);
            }
            self.take(at, rect, Press::Named(place), &[], None);
        }
    }

    /// The colour in the field of the cover whose list is at `at`.
    fn typed(&self, at: usize) -> Option<String> {
        let group = owner(self.screen, at)?;
        let mut after = self.screen.widgets.iter().zip(self.shows).skip(group);
        let field = after.find(|(widget, _)| matches!(widget.kind, Kind::Field { .. }));
        Some(super::span_text(field?.1.lines.first()?))
    }

    /// A chosen row's border, around it or within.
    fn edge(&mut self, rect: [f32; 4], width: f32) {
        let border = Picture::Border {
            color: WHITE,
            width,
        };
        self.picture(&border, rect, WHOLE, 0.0);
    }

    pub(super) fn swatch(&mut self, rect: [f32; 4], color: [f32; 4]) {
        let [x, y, w, h] = rect;
        self.fill(self.panel.rect(rect), [0.0, 0.0, 0.0, 1.0]);
        let inner = [x + 1.0, y + 1.0, w - 2.0, h - 2.0];
        self.fill(self.panel.rect(inner), color);
    }

    /// The prospector's map in its group at `[x, y]`, which is `h` high.
    pub(super) fn chart(&mut self, at: usize, [x, y, _, h]: [f32; 4]) {
        let screen = self.screen;
        let Some(Kind::Chart(chart)) = screen.widgets.get(at).map(|widget| &widget.kind) else {
            return;
        };
        let (land, side) = (self.land, chart.side());
        let size = side * CHUNK;
        let (left, top) = (x + 3.0, y + ((h - size as f32) / 2.0).floor() - 1.0);
        // The switch beside it is for a dark ground.
        let mut all = screen.widgets.iter().zip(self.shows);
        let switch = all.find(|(widget, _)| matches!(widget.kind, Kind::Switch { .. }));
        let ground = match switch.is_some_and(|(_, shows)| shows.on) {
            true => argb32(DARK),
            false => WHITE,
        };
        let color = |x: i32, z: i32| {
            let find = land.at(chart.radius, [x, z]);
            let color = find.map_or(ground, |find| match land.mode {
                Some(Mode::Fluids) => fluids::look(&find.id).map_or(ground, |look| look.color),
                _ => chart.resource(&find.id).map_or(ground, |own| own.color),
            });
            // The lines between chunks are half black.
            let line = x % CHUNK == 0 || z % CHUNK == 0;
            let [r, g, b, _] = color;
            if line {
                [r / 2.0, g / 2.0, b / 2.0, 1.0]
            } else {
                [r, g, b, 1.0]
            }
        };
        for z in 0..size {
            // Equal pixels in a row are one.
            let mut from = 0;
            while from < size {
                let own = color(from, z);
                let same = (from..size).take_while(|&x| color(x, z) == own).count() as i32;
                let run = [left + from as f32, top + z as f32, same as f32, 1.0];
                self.fill(self.panel.rect(run), own);
                from += same;
            }
        }
        if land.mode == Some(Mode::Fluids) {
            for place in (0..side * side).map(|at| [at % side, at / side]) {
                self.vein(land, chart.radius, place, [left, top]);
            }
        }
        self.player(land, chart.radius, [left, top, size as f32]);
        for place in (0..side * side).map(|at| [at % side, at / side]) {
            let [cx, cz] = place.map(|at| (at * CHUNK) as f32);
            let rect = [left + cx, top + cz, CHUNK as f32, CHUNK as f32];
            if self.panel.holds(self.cursor, rect) {
                self.fill(self.panel.rect(rect), argb32(OVER));
                let tips = (land.tips(chart, place), String::new());
                self.take(at, rect, Press::Nothing, &[], Some(tips));
            }
        }
    }

    /// A chunk's fluid, as high as how much of it is left.
    fn vein(&mut self, land: &Land, radius: i32, place: [i32; 2], [left, top]: [f32; 2]) {
        let chunk = land.chunk(radius, place).into_iter().flatten().flatten();
        let Some(find) = chunk.into_iter().next() else {
            return;
        };
        let part = find.numbers[1].min(100) as f32 / 100.0;
        let [x, y] = place.map(|at| (at * CHUNK) as f32 + 1.0);
        let (wide, high) = (CHUNK as f32, (CHUNK as f32 * part).floor());
        let rect = [left + x, top + y + wide - high, wide, high];
        self.fluid(&find.id, rect);
    }

    fn fluid(&mut self, id: &str, rect: [f32; 4]) {
        if let Some(look) = fluids::look(id)
            && let Some(sprite) = look.sprite
        {
            let [x, y, w, h] = self.panel.rect(rect);
            let above = (1.0 - rect[3] / CHUNK as f32).clamp(0.0, 1.0) * look.frame;
            self.elements.push(super::MenuElement::SubImage {
                x,
                y,
                w,
                h,
                sprite,
                src_rect: [0.0, above, 1.0, look.frame],
                tint: look.color,
            });
        }
    }

    /// The lines that meet at the player, and where they look.
    fn player(&mut self, land: &Land, radius: i32, [left, top, size]: [f32; 3]) {
        let red = argb32(RED);
        let [px, pz] = land.player(radius);
        // The mod is a pixel off in half of each chunk.
        let line = |at: i32| match at.rem_euclid(CHUNK) {
            0 | 8.. => at as f32 - 1.0,
            _ => at as f32,
        };
        let inside = |at: i32| (0..=size as i32).contains(&at);
        if !inside(px) || !inside(pz) {
            return;
        }
        self.fill(self.panel.rect([left + line(px), top, 1.0, size]), red);
        self.fill(self.panel.rect([left, top + line(pz), size, 1.0]), red);
        // The arrow is the mod's own image, turned. Pictures here can't be, so
        // this draws one of its shape.
        let (sin, cos) = self.yaw.to_radians().sin_cos();
        let (ahead, aside) = ([-sin, cos], [cos, sin]);
        let (x, y) = (left + px as f32, top + pz as f32);
        for a in -12..12 {
            for b in -12..12 {
                let at = [(a as f32 + 0.5), (b as f32 + 0.5)];
                let far = at[0] * ahead[0] + at[1] * ahead[1];
                let off = (at[0] * aside[0] + at[1] * aside[1]).abs();
                let dot = at[0].abs() < 3.0 && at[1].abs() < 3.0;
                let tip = (5.0..11.0).contains(&far) && off <= 11.0 - far;
                if dot || tip {
                    self.fill(self.panel.rect([x + a as f32, y + b as f32, 1.0, 1.0]), red);
                }
            }
        }
    }
}

/// A colour as an ender link names it. Its last part, how clear it is, doesn't
/// show.
pub(super) fn solid(text: &str) -> [f32; 4] {
    match (u32::from_str_radix(text, 16), text.len()) {
        (Ok(color), 8) => argb32(color >> 8 | 0xFF00_0000),
        _ => WHITE,
    }
}
