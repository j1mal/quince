//! The advancements window, as Better Advancements draws it: as large as the
//! screen allows, each tab a tree to drag about.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use super::common::{self, FONT_SIZE, rgb};
use super::mod_screens::Frame;
use super::recorded_screen;
use super::text::{InlineObject, Picture, TextSpan, span_text};
use super::toast::{AdvancementData, AdvancementDisplay, AdvancementFrame, AdvancementsUpdate};
use crate::renderer::pipelines::menu_overlay::MenuElement;

const SHEET: f32 = 256.0;
const MISSING: &str = "minecraft:missingno";
const INK: u32 = 0x40_4040;
/// The window's distance from the screen's edges.
const LEFT: f32 = 30.0;
const TOP: f32 = 40.0;
/// How far up a parent with a display is looked for.
const MOST_PARENTS: usize = 512;
/// Seconds each page of the criteria shows.
const PAGE: u128 = 3;

#[derive(Default)]
pub struct Advancements {
    known: HashMap<String, Entry>,
    /// In the order the game goes through them.
    order: Vec<String>,
    tabs: Vec<Tab>,
    pub open: bool,
    /// The selected tab's root.
    selected: Option<String>,
    page: usize,
    scroll: HashMap<String, (f32, f32)>,
    /// How dark the tree is behind a hovered one.
    fade: f32,
    drawn: Option<Instant>,
    /// Where the pointer was while dragging.
    dragged: Option<(f32, f32)>,
}

struct Entry {
    data: Arc<AdvancementData>,
    progress: HashMap<String, bool>,
}

struct Tab {
    root: String,
    nodes: Vec<Node>,
}

struct Node {
    id: String,
    /// Where it stands in the tree.
    at: (f32, f32),
    /// Where the one before it does.
    parent: Option<(f32, f32)>,
}

impl Entry {
    fn has(&self, group: &[String]) -> bool {
        (group.iter()).any(|criterion| self.progress.get(criterion) == Some(&true))
    }

    /// How many of its requirements are met, and how many it has.
    fn met(&self) -> (usize, usize) {
        let groups = &self.data.requirements;
        let met = groups.iter().filter(|group| self.has(group)).count();
        (met, groups.len())
    }

    fn part(&self) -> f32 {
        match self.met() {
            (_, 0) => 0.0,
            (met, all) => met as f32 / all as f32,
        }
    }

    fn done(&self) -> bool {
        let (met, all) = self.met();
        all > 0 && met == all
    }

    fn shown(&self) -> Option<&AdvancementDisplay> {
        let display = self.data.display.as_ref()?;
        (!display.hidden || self.done()).then_some(display)
    }
}

/// `String.hashCode`.
fn string_hash(text: &str) -> i32 {
    text.encode_utf16().fold(0, |hash: i32, unit| {
        hash.wrapping_mul(31).wrapping_add(i32::from(unit))
    })
}

/// `ResourceLocation.hashCode`.
fn id_hash(id: &str) -> i32 {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let hash = string_hash(namespace).wrapping_mul(31);
    hash.wrapping_add(string_hash(path))
}

/// Sorts `all` as a Java `HashMap` made for that many goes through them,
/// which the order of the tabs comes from.
fn as_java_goes<T>(all: &mut [T], hash: impl Fn(&T) -> i32) {
    let size = match all.len() {
        n @ 0..3 => n + 1,
        n => n * 4 / 3 + 1,
    };
    let places = size.next_power_of_two() as u32 - 1;
    all.sort_by_key(|one| {
        let hash = hash(one) as u32;
        (hash ^ hash >> 16) & places
    });
}

impl Advancements {
    pub fn apply(&mut self, update: &AdvancementsUpdate) {
        if update.reset {
            self.known.clear();
            self.order.clear();
        }
        if !update.removed.is_empty() {
            let gone: HashSet<&String> = update.removed.iter().collect();
            self.known.retain(|id, _| !gone.contains(id));
            self.order.retain(|id| !gone.contains(id));
        }
        let mut added: Vec<&(String, Arc<AdvancementData>)> = update.added.iter().collect();
        as_java_goes(&mut added, |(id, _)| id_hash(id));
        tracing::info!(
            "ADV reset {} added {} roots {:?}",
            update.reset,
            added.len(),
            added
                .iter()
                .filter(|(_, d)| d.parent.is_none())
                .map(|(i, d)| (
                    i.as_str(),
                    d.display.as_ref().and_then(|d| d.background.clone())
                ))
                .collect::<Vec<_>>()
        );
        for (id, data) in added {
            let entry = Entry {
                data: data.clone(),
                progress: HashMap::new(),
            };
            if self.known.insert(id.clone(), entry).is_none() {
                self.order.push(id.clone());
            }
        }
        for (id, progress) in &update.progress {
            if let Some(entry) = self.known.get_mut(id) {
                entry.progress.clone_from(progress);
            }
        }
        if !update.added.is_empty() || !update.removed.is_empty() || update.reset {
            self.plant();
        }
    }

    /// The nearest one before `id` that is displayed, and its root.
    fn before<'a>(&'a self, id: &'a str) -> Option<(Option<&'a str>, &'a str)> {
        let mut near = None;
        let mut at = id;
        for _ in 0..MOST_PARENTS {
            let Some(parent) = &self.known.get(at)?.data.parent else {
                return Some((near, at));
            };
            at = parent;
            if near.is_none() && self.known.get(at)?.data.display.is_some() {
                near = Some(at);
            }
        }
        None
    }

    fn plant(&mut self) {
        let place = |id: &str| {
            let data = &self.known.get(id)?.data;
            data.display.as_ref()?;
            let (x, y) = data.at;
            Some(((x * 32.0).floor(), (y * 27.0).floor()))
        };
        let mut tabs: Vec<Tab> = Vec::new();
        let mut by_root: HashMap<&str, usize> = HashMap::new();
        for id in &self.order {
            let is_root = (self.known.get(id)).is_some_and(|entry| entry.data.parent.is_none());
            if let Some(at) = place(id).filter(|_| is_root) {
                by_root.insert(id, tabs.len());
                let node = Node {
                    id: id.clone(),
                    at,
                    parent: None,
                };
                tabs.push(Tab {
                    root: id.clone(),
                    nodes: vec![node],
                });
            }
        }
        for id in &self.order {
            let (Some(at), Some((Some(near), root))) = (place(id), self.before(id)) else {
                continue;
            };
            if let Some(tab) = by_root.get(root).and_then(|tab| tabs.get_mut(*tab)) {
                tab.nodes.push(Node {
                    id: id.clone(),
                    at,
                    parent: place(near),
                });
            }
        }
        self.tabs = tabs;
    }

    pub fn build(&mut self, frame: &mut Frame) {
        let now = Instant::now();
        let passed = (self.drawn.replace(now)).map_or(0.0, |last| (now - last).as_secs_f32());
        // The mod counts frames; at sixty a second.
        let frames = (passed * 60.0).min(6.0);
        let window = Window::new(frame);
        let most = window.most_tabs();
        let pages = self.tabs.len().saturating_sub(1) / most;
        self.page = self.page.min(pages);
        let first = self.page * most;
        if pages > 0 {
            window.turn_pages(frame, &mut self.page, pages);
        }
        let chosen = |tab: &Tab| Some(&tab.root) == self.selected.as_ref();
        if !self.tabs.iter().any(chosen) {
            self.selected = self.tabs.first().map(|tab| tab.root.clone());
        }
        let shown = first..(first + most).min(self.tabs.len());
        let hovered = shown
            .clone()
            .find(|tab| self.tabs.len() > 1 && frame.hovers(window.tab(*tab).0));
        if let Some(tab) = hovered
            && frame.pointer.clicked
        {
            frame.pointer.clicked = false;
            self.selected = Some(self.tabs[tab].root.clone());
        }
        let selected = (self.tabs.iter()).position(|tab| Some(&tab.root) == self.selected.as_ref());
        let inside = window.inside();
        let mut over = None;
        match selected.and_then(|tab| self.tabs.get(tab)) {
            Some(tab) => {
                let scroll = self.scroll.entry(tab.root.clone());
                let scroll = scroll.or_insert_with(|| tab.middle(inside));
                let pointer = frame.pointer;
                if pointer.held {
                    if let Some(last) = self.dragged.replace(pointer.at) {
                        let moved = (pointer.at.0 - last.0, pointer.at.1 - last.1);
                        tab.scroll(scroll, moved, inside);
                    }
                } else {
                    self.dragged = None;
                }
                if pointer.scroll != 0.0 {
                    let turn = pointer.scroll * 16.0;
                    tab.scroll(scroll, (turn, turn), inside);
                }
                let at = (inside[0] + scroll.0.floor(), inside[1] + scroll.1.floor());
                let known = &self.known;
                frame.clipped(inside, |frame| tab.draw(frame, known, at, inside));
                over = tab.hovered(frame, known, at, inside);
                let shade = if over.is_some() {
                    (self.fade + 0.02 * frames).min(0.3)
                } else {
                    (self.fade - 0.04 * frames).max(0.0)
                };
                let shade = std::mem::replace(&mut self.fade, shade);
                window.draw(frame);
                let title = (self.known.get(&tab.root))
                    .and_then(|entry| entry.data.display.as_ref())
                    .map(|display| &display.title[..]);
                window.title(frame, title);
                if shade > 0.0 {
                    frame.rect(inside, [0.0, 0.0, 0.0, shade]);
                }
                over = over
                    .map(|(node, entry)| {
                        let at = (at.0 + node.at.0, at.1 + node.at.1);
                        (node, entry, at)
                    })
                    .map(|(node, entry, at)| {
                        hover(frame, &node.id, entry, at);
                        (node, entry)
                    });
            }
            None => {
                window.empty(frame);
                window.draw(frame);
                window.title(frame, None);
            }
        }
        if self.tabs.len() > 1 {
            for tab in shown {
                let entry = self.known.get(&self.tabs[tab].root);
                let icon = entry.and_then(|entry| entry.data.display.as_ref());
                window.draw_tab(frame, tab, Some(tab) == selected, icon);
            }
        }
        if let Some(tab) = hovered
            && over.is_none()
            && let Some(display) =
                (self.known.get(&self.tabs[tab].root)).and_then(|entry| entry.data.display.as_ref())
        {
            let color = display
                .title
                .first()
                .map_or(common::WHITE, |span| span.color);
            frame.tooltip(&[(&span_text(&display.title), color)]);
        }
    }
}

impl Tab {
    /// Left, top, right and bottom of the tree.
    fn edges(&self) -> [f32; 4] {
        let none = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        self.nodes.iter().fold(none, |[l, t, r, b], node| {
            let (x, y) = node.at;
            [l.min(x), t.min(y), r.max(x + 28.0), b.max(y + 27.0)]
        })
    }

    /// The scroll that puts the tree in the middle.
    fn middle(&self, [_, _, w, h]: [f32; 4]) -> (f32, f32) {
        let [l, t, r, b] = self.edges();
        (((w - (r + l)) / 2.0).trunc(), ((h - (b + t)) / 2.0).trunc())
    }

    fn scroll(&self, at: &mut (f32, f32), by: (f32, f32), [_, _, w, h]: [f32; 4]) {
        let [l, t, r, b] = self.edges();
        // As the mod has it, nine narrower than it is.
        let w = w - 9.0;
        if r - l > w {
            at.0 = (at.0 + by.0).max(w - r).min(-l);
        }
        if b - t > h {
            at.1 = (at.1 + by.1).max(h - b).min(-t);
        }
    }

    fn draw(
        &self,
        frame: &mut Frame,
        known: &HashMap<String, Entry>,
        (x, y): (f32, f32),
        inside: [f32; 4],
    ) {
        let back = (known.get(&self.root)).and_then(|entry| entry.data.display.as_ref());
        let back = back.and_then(|display| display.background.as_deref());
        tiles(frame, back.unwrap_or(MISSING), (x, y), inside);
        let middle = |(nx, ny): (f32, f32)| (x + nx + 13.0, y + ny + 13.0);
        for outline in [true, false] {
            let color = if outline {
                [0.0, 0.0, 0.0, 1.0]
            } else {
                common::WHITE
            };
            for node in &self.nodes {
                if let Some(parent) = node.parent {
                    connect(frame, middle(parent), middle(node.at), outline, color);
                }
            }
        }
        for node in &self.nodes {
            let (nx, ny) = (x + node.at.0, y + node.at.1);
            let near = nx > inside[0] - 32.0
                && nx < inside[0] + inside[2]
                && ny > inside[1] - 32.0
                && ny < inside[1] + inside[3];
            if let Some(entry) = known.get(&node.id).filter(|_| near)
                && let Some(display) = entry.shown()
            {
                plate(frame, display, entry.part() >= 1.0, (nx, ny));
            }
        }
    }

    fn hovered<'a>(
        &'a self,
        frame: &Frame,
        known: &'a HashMap<String, Entry>,
        (x, y): (f32, f32),
        inside: [f32; 4],
    ) -> Option<(&'a Node, &'a Entry)> {
        if !frame.hovers(inside) {
            return None;
        }
        self.nodes.iter().find_map(|node| {
            let rect = [x + node.at.0, y + node.at.1, 26.0, 26.0];
            let entry = known.get(&node.id)?;
            (frame.hovers(rect) && entry.shown().is_some()).then_some((node, entry))
        })
    }
}

/// The window's own parts and the tabs around it.
struct Window {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// Where a tab stands: above, on the right or on the left, as many as fit.
enum Side {
    Above,
    Right,
    Left,
}

impl Window {
    fn new(frame: &Frame) -> Self {
        Self {
            x: LEFT,
            y: TOP,
            w: (frame.w.ceil() - 2.0 * LEFT).max(80.0),
            h: (frame.h.ceil() - TOP - 30.0).max(60.0),
        }
    }

    fn inside(&self) -> [f32; 4] {
        [self.x + 9.0, self.y + 18.0, self.w - 18.0, self.h - 27.0]
    }

    fn above(&self) -> usize {
        ((self.w / 32.0) as usize).max(1)
    }

    fn beside(&self) -> usize {
        ((self.h / 32.0) as usize).max(1)
    }

    fn most_tabs(&self) -> usize {
        self.above() + 2 * self.beside()
    }

    /// Where tab `num` is, on which side, and whether it's its first.
    fn tab(&self, num: usize) -> ([f32; 4], Side, bool) {
        let on_page = num % self.most_tabs();
        if on_page < self.above() {
            let place = num % self.above();
            let x = self.x + 32.0 * place as f32;
            return ([x, self.y - 28.0, 28.0, 32.0], Side::Above, place == 0);
        }
        let place = num % self.beside();
        let y = self.y + 28.0 * place as f32;
        if on_page < self.above() + self.beside() {
            let x = self.x + self.w - 4.0;
            ([x, y, 32.0, 28.0], Side::Right, place == 0)
        } else {
            ([self.x - 28.0, y, 32.0, 28.0], Side::Left, place == 0)
        }
    }

    fn draw_tab(
        &self,
        frame: &mut Frame,
        num: usize,
        selected: bool,
        shows: Option<&AdvancementDisplay>,
    ) {
        let (rect, side, first) = self.tab(num);
        let [x, y, w, h] = rect;
        let ((u, v), (icon_x, icon_y)) = match side {
            Side::Above => ((0.0, 0.0), (6.0, 9.0)),
            Side::Right => ((96.0, 64.0), (6.0, 5.0)),
            Side::Left => ((0.0, 64.0), (10.0, 5.0)),
        };
        let u = if first { u } else { u + w };
        let v = if selected { v + h } else { v };
        part(frame, "tabs", rect, (u, v));
        if let Some(icon) = shows.and_then(|display| display.icon.as_ref()) {
            frame.icon(x + icon_x, y + icon_y, 16.0, icon);
        }
    }

    fn turn_pages(&self, frame: &mut Frame, page: &mut usize, last: usize) {
        let y = self.y + self.h + 4.0;
        if frame.button([self.x, y, 20.0, 20.0], "<", true) {
            *page = page.saturating_sub(1);
        }
        if frame.button([self.x + self.w - 20.0, y, 20.0, 20.0], ">", true) {
            *page = (*page + 1).min(last);
        }
        let text = format!("{} / {}", *page + 1, last + 1);
        let wide = width(frame, &text);
        let x = self.x + ((self.w + 60.0 - wide) / 2.0).floor() - wide;
        frame.line(x, y + 4.0, &text, common::WHITE, true);
    }

    fn draw(&self, frame: &mut Frame) {
        let (x, y) = (self.x, self.y);
        let (right, low) = (x + self.w - 30.0, y + self.h - 30.0);
        let (w, h) = (self.w - 60.0, self.h - 60.0);
        for (at, from) in [
            ((x, y), (0.0, 0.0)),
            ((right, y), (222.0, 0.0)),
            ((x, low), (0.0, 110.0)),
            ((right, low), (222.0, 110.0)),
        ] {
            part(frame, "window", [at.0, at.1, 30.0, 30.0], from);
        }
        let long = (192.0, 30.0);
        let tall = (30.0, 80.0);
        repeat(frame, "window", [x + 30.0, y, w, 30.0], (30.0, 0.0), long);
        repeat(frame, "window", [x, y + 30.0, 30.0, h], (0.0, 30.0), tall);
        repeat(
            frame,
            "window",
            [right, y + 30.0, 30.0, h],
            (222.0, 30.0),
            tall,
        );
        repeat(
            frame,
            "window",
            [x + 30.0, low, w, 30.0],
            (30.0, 110.0),
            long,
        );
    }

    fn title(&self, frame: &mut Frame, tab: Option<&[TextSpan]>) {
        let mut title = say("gui.advancements", "Advancements");
        title.push_str(if tab.is_some() { " - " } else { "" });
        let mut spans = vec![TextSpan::new(title, rgb(INK))];
        // A tab without a colour of its own is in the window's.
        spans.extend(tab.unwrap_or_default().iter().cloned().map(|mut span| {
            if span.color == common::WHITE {
                span.color = rgb(INK);
            }
            span
        }));
        flat(frame, self.x + 8.0, self.y + 6.0, spans);
    }

    fn empty(&self, frame: &mut Frame) {
        let inside = self.inside();
        let [x, y, w, h] = inside;
        frame.rect(inside, [0.0, 0.0, 0.0, 1.0]);
        let middle = y + (h / 2.0).floor();
        for (key, other, y) in [
            (
                "advancements.empty",
                "There doesn't seem to be anything here...",
                middle - 9.0,
            ),
            ("advancements.sad_label", ":(", middle + 9.0),
        ] {
            let text = say(key, other);
            let left = ((w - width(frame, &text)) / 2.0).floor();
            frame.line(x + left, y, &text, common::WHITE, true);
        }
    }
}

fn say(key: &str, other: &str) -> String {
    crate::lang::translate(key).unwrap_or(other).to_owned()
}

fn width(frame: &Frame, text: &str) -> f32 {
    let spans = [TextSpan::new(text.to_owned(), common::WHITE)];
    (frame.spans_width)(&spans, FONT_SIZE).ceil()
}

/// The images drawn here.
pub fn textures() -> impl Iterator<Item = crate::resources::ResourceId> {
    ["tabs", "widgets", "window"]
        .into_iter()
        .filter_map(|name| {
            let path = format!("textures/gui/{name}.png");
            crate::resources::ResourceId::from_parts("betteradvancements", &path).ok()
        })
}

/// The part of a sheet at `from`, as large as `rect`.
fn part(frame: &mut Frame, sheet: &str, rect: [f32; 4], (u, v): (f32, f32)) {
    let name = format!("betteradvancements:textures/gui/{sheet}.png");
    if let Some(sprite) = recorded_screen::texture(&name) {
        let uv = [u, v, u + rect[2], v + rect[3]].map(|edge| edge / SHEET);
        frame.picture(sprite, rect, uv);
    }
}

/// `rect` filled with the part of a sheet at `from`, of `size`.
fn repeat(
    frame: &mut Frame,
    sheet: &str,
    [x, y, w, h]: [f32; 4],
    from: (f32, f32),
    size: (f32, f32),
) {
    let mut across = 0.0;
    while across < w {
        let mut down = 0.0;
        while down < h {
            let wide = size.0.min(w - across);
            let high = size.1.min(h - down);
            part(frame, sheet, [x + across, y + down, wide, high], from);
            down += size.1;
        }
        across += size.0;
    }
}

/// The box behind a hovered one's words, from the 256 by 26 picture of it.
fn words_box(frame: &mut Frame, [x, y, w, h]: [f32; 4]) {
    const EDGE: f32 = 10.0;
    const V: f32 = 52.0;
    let (across, down) = (w - 2.0 * EDGE, h - 2.0 * EDGE);
    let (wide, high) = (SHEET - 2.0 * EDGE, 26.0 - 2.0 * EDGE);
    for (x, w, u, wide) in [
        (x, EDGE, 0.0, EDGE),
        (x + EDGE, across, EDGE, wide),
        (x + w - EDGE, EDGE, SHEET - EDGE, EDGE),
    ] {
        for (y, h, v, high) in [
            (y, EDGE, V, EDGE),
            (y + EDGE, down, V + EDGE, high),
            (y + h - EDGE, EDGE, V + 26.0 - EDGE, EDGE),
        ] {
            repeat(frame, "widgets", [x, y, w, h], (u, v), (wide, high));
        }
    }
}

/// `inside` laid with a picture of sixteen by sixteen, from `at`.
fn tiles(frame: &mut Frame, texture: &str, at: (f32, f32), inside: [f32; 4]) {
    let (namespace, path) = texture.split_once(':').unwrap_or(("minecraft", texture));
    // 1.20.1 names the file.
    let path = path.strip_prefix("textures/").unwrap_or(path);
    let texture = format!("{namespace}:{}", path.strip_suffix(".png").unwrap_or(path));
    const SIDE: f32 = 16.0;
    let [x, y, w, h] = inside;
    let from = ((at.0 - x).rem_euclid(SIDE), (at.1 - y).rem_euclid(SIDE));
    let mut tile = TextSpan::new("\u{FFFC}".to_owned(), common::WHITE);
    tile.inline_object = Some(InlineObject::Picture(Picture {
        texture,
        left: 0,
        advance: 9,
    }));
    // A picture in a line of text is nine units a side.
    let large = SIDE / 9.0;
    let row = vec![tile; (w / SIDE) as usize + 2];
    for down in 0..(h / SIDE) as usize + 2 {
        let top = y + from.1 + (down as f32 - 1.0) * SIDE;
        frame.elements.push(MenuElement::TextSpans {
            x: (x + from.0 - SIDE) * frame.gs,
            y: (top + large) * frame.gs,
            spans: row.clone(),
            scale: FONT_SIZE * large * frame.gs,
            centered: false,
        });
    }
}

/// The line from one's parent, whose middle is `from`, to its own.
fn connect(frame: &mut Frame, from: (f32, f32), to: (f32, f32), outline: bool, color: [f32; 4]) {
    let bend = from.0 + 19.0;
    let mut across = |x1: f32, x2: f32, y: f32| {
        let (left, right) = (x1.min(x2), x1.max(x2));
        frame.rect([left, y, right - left + 1.0, 1.0], color);
    };
    if outline {
        for (y, longer) in [(-1.0, 0.0), (0.0, 1.0), (1.0, 0.0)] {
            across(from.0, bend + longer, from.1 + y);
            across(bend - 1.0, to.0, to.1 + y);
        }
    } else {
        across(from.0, bend, from.1);
        across(bend, to.0, to.1);
    }
    let mut down = |x: f32| {
        let (top, low) = (from.1.min(to.1), from.1.max(to.1));
        if low - top > 1.0 {
            frame.rect([x, top + 1.0, 1.0, low - top - 1.0], color);
        }
    };
    if outline {
        down(bend - 1.0);
        down(bend + 1.0);
    } else {
        down(bend);
    }
}

/// An advancement's frame and its icon.
fn plate(frame: &mut Frame, display: &AdvancementDisplay, done: bool, (x, y): (f32, f32)) {
    let u = match display.frame {
        AdvancementFrame::Task => 0.0,
        AdvancementFrame::Challenge => 26.0,
        AdvancementFrame::Goal => 52.0,
    };
    let v = if done { 128.0 } else { 154.0 };
    part(frame, "widgets", [x + 3.0, y, 26.0, 26.0], (u, v));
    if let Some(icon) = &display.icon {
        frame.icon(x + 8.0, y + 5.0, 16.0, icon);
    }
}

/// The criteria one has of an advancement not done yet, in columns.
struct Criteria {
    /// Each with its width.
    columns: Vec<(Vec<Vec<TextSpan>>, f32)>,
    w: f32,
    h: f32,
}

/// What `name` is called among the criteria of `id`.
fn criterion_name(id: &str, name: &str) -> String {
    let namespace = id
        .split_once(':')
        .map_or("minecraft", |(namespace, _)| namespace);
    let full = match name.contains(':') {
        true => name.replace(':', "."),
        false => format!("{namespace}.{name}"),
    };
    let own = [
        full.clone(),
        format!("betteradvancements.criterion.{id}.{name}"),
    ];
    let kinds = ["biome", "item", "block", "entity"].map(|kind| format!("{kind}.{full}"));
    let known = own
        .iter()
        .chain(&kinds)
        .find_map(|key| crate::lang::translate(key));
    known.unwrap_or(name).to_owned()
}

impl Criteria {
    fn of(id: &str, entry: &Entry, frame: &Frame) -> Option<Self> {
        if entry.done() || entry.progress.len() <= 1 {
            return None;
        }
        let mut all: Vec<(&String, &bool)> = entry.progress.iter().collect();
        all.sort();
        as_java_goes(&mut all, |(name, _)| string_hash(name));
        let left = all.iter().filter(|(_, got)| !**got).count();
        let mut cells: Vec<Vec<TextSpan>> = (all.iter().filter(|(_, got)| **got))
            .map(|(name, _)| {
                vec![
                    TextSpan::new(" + ".to_owned(), rgb(0x55_FF55)),
                    TextSpan::new(criterion_name(id, name), common::WHITE),
                ]
            })
            .collect();
        let remaining = say("betteradvancements.remaining", "%d remaining");
        let mut remaining =
            TextSpan::new(remaining.replace("%d", &left.to_string()), common::WHITE);
        remaining.italic = true;
        cells.push(vec![
            TextSpan::new(" x ".to_owned(), rgb(0xAA_0000)),
            remaining,
        ]);
        let widths: Vec<f32> = (cells.iter())
            .map(|cell| (frame.spans_width)(cell, FONT_SIZE).ceil())
            .collect();
        Some(Self::laid_out(
            cells,
            &widths,
            (frame.w / 2.0, frame.h / 2.0),
        ))
    }

    /// As many columns as fit in `room`, and as few pages.
    fn laid_out(cells: Vec<Vec<TextSpan>>, widths: &[f32], room: (f32, f32)) -> Self {
        let wide = |rows: usize| -> f32 {
            let columns = widths.chunks(rows);
            columns
                .map(|column| column.iter().copied().fold(0.0, f32::max))
                .sum()
        };
        let count = cells.len();
        let rows = |columns: usize| count.div_ceil(columns).max(1);
        // No more than fit beside each other at one unit each.
        let most = count.clamp(1, 64);
        let columns = (1..=most).take_while(|n| *n == 1 || wide(rows(*n)) <= room.0);
        let columns = columns.last().unwrap_or(1);
        let a_page = ((room.1 / 9.0) as usize).max(1);
        let rows = rows(columns).min(a_page);
        let pages = count.div_ceil(rows * columns).max(1);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let page = now.map_or(0, |now| (now.as_millis() / 1000 / PAGE) as usize % pages);
        let shown = cells.into_iter().zip(widths.iter().copied());
        let shown: Vec<_> = shown
            .skip(page * rows * columns)
            .take(rows * columns)
            .collect();
        let columns: Vec<_> = (shown.chunks(rows))
            .map(|column| {
                let wide = column.iter().map(|cell| cell.1).fold(0.0, f32::max);
                (column.iter().map(|cell| cell.0.clone()).collect(), wide)
            })
            .collect();
        Self {
            w: columns.iter().map(|column: &(Vec<_>, f32)| column.1).sum(),
            h: rows as f32 * 9.0,
            columns,
        }
    }
}

/// The description's lines, in a box no narrower than `w`.
fn described(frame: &Frame, display: &AdvancementDisplay, mut w: f32) -> Vec<Vec<TextSpan>> {
    if span_text(&display.description).is_empty() {
        return Vec::new();
    }
    let wrap = |w: f32| {
        super::chat::wrap_spans(&display.description, w, &|spans| {
            (frame.spans_width)(spans, FONT_SIZE)
        })
    };
    let mut lines = wrap(w);
    if lines.len() > 1 {
        w = w.max((frame.w / 4.0).floor());
        lines = wrap(w);
    }
    while lines.len() > 5 && w < 384.0 && w < frame.w / 2.5 {
        w += (w / 4.0).floor().max(1.0);
        lines = wrap(w);
    }
    lines
}

/// What one hovered says, over the rest.
fn hover(frame: &mut Frame, id: &str, entry: &Entry, (x, y): (f32, f32)) {
    let Some(display) = entry.shown() else {
        return;
    };
    let title: String = span_text(&display.title).chars().take(163).collect();
    let (met, all) = entry.met();
    let count = (all > 1).then(|| format!("{met}/{all}"));
    let digits = all.to_string().len() as f32;
    let room = match all > 1 {
        true => width(frame, "  ") + width(frame, "0") * digits * 2.0 + width(frame, "/"),
        false => 0.0,
    };
    let wide = 29.0 + width(frame, &title) + room;
    let criteria = Criteria::of(id, entry, frame);
    let (grid_w, grid_h) = criteria
        .as_ref()
        .map_or((0.0, 0.0), |grid| (grid.w, grid.h));
    let wide = wide.max(grid_w);
    let lines = described(frame, display, wide);
    let longest = lines
        .iter()
        .map(|line| (frame.spans_width)(line, FONT_SIZE).ceil());
    let w = longest.fold(wide, f32::max) + 8.0;

    let to_left = x + w + 26.0 >= frame.w.ceil();
    let words_h = lines.len() as f32 * 9.0;
    let h = 32.0 + words_h + grid_h;
    let upward = grid_h < frame.h && y - 18.0 + words_h + grid_h + 50.0 >= frame.h;
    let left = if to_left { x - w + 32.0 } else { x };
    let box_y = if upward { y + 26.0 - h } else { y };
    if !lines.is_empty() {
        words_box(frame, [left, box_y, w, h]);
    }

    let part_done = entry.part();
    let far = (part_done * w).floor();
    let half = (w / 2.0).floor();
    let (far, started, ended) = match far {
        _ if part_done >= 1.0 => (half, true, true),
        far if far < 2.0 => (half, false, false),
        far if far > w - 2.0 => (half, true, true),
        far => (far, true, false),
    };
    let row = |lit: bool| if lit { 0.0 } else { 26.0 };
    let first = far.min(240.0);
    part(
        frame,
        "widgets",
        [left, y, first, 26.0],
        (0.0, row(started)),
    );
    if first < far {
        part(
            frame,
            "widgets",
            [left + first, y, far - first, 26.0],
            (16.0, row(started)),
        );
    }
    let rest = w - far;
    let last = rest.min(240.0);
    if last < rest {
        // The mod runs the picture on past its edge here; its middle does.
        let middle = [left + far, y, rest - last + 2.0, 26.0];
        repeat(frame, "widgets", middle, (16.0, row(ended)), (200.0, 26.0));
    }
    let ending = [left + w - last, y, last, 26.0];
    part(frame, "widgets", ending, (SHEET - last, row(ended)));
    plate(frame, display, part_done >= 1.0, (x, y));

    let (title_x, count_x) = match to_left {
        true => (left + 5.0, x),
        false => (x + 32.0, x + w - 5.0),
    };
    frame.line(title_x, y + 9.0, &title, common::WHITE, true);
    if let Some(count) = count {
        let count_x = count_x - width(frame, &count);
        frame.line(count_x, y + 9.0, &count, common::WHITE, true);
    }
    let mut words_y = if upward { box_y + 7.0 } else { y + 26.0 };
    for line in lines {
        flat(frame, left + 5.0, words_y, line);
        words_y += 9.0;
    }
    let mut column_x = left + 5.0;
    for (cells, wide) in criteria.into_iter().flat_map(|grid| grid.columns) {
        for (i, cell) in cells.into_iter().enumerate() {
            flat(frame, column_x, words_y + i as f32 * 9.0, cell);
        }
        column_x += wide;
    }
}

fn flat(frame: &mut Frame, x: f32, y: f32, spans: Vec<TextSpan>) {
    frame.elements.push(MenuElement::McText {
        x: x * frame.gs,
        y: y * frame.gs,
        spans,
        scale: FONT_SIZE * frame.gs,
        centered: false,
        shadow: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(parent: Option<&str>, at: (f32, f32), shown: bool) -> Arc<AdvancementData> {
        let words = |text: &str| vec![TextSpan::new(text.to_owned(), common::WHITE)];
        Arc::new(AdvancementData {
            parent: parent.map(str::to_owned),
            display: shown.then(|| AdvancementDisplay {
                title: words("Title"),
                description: words("Words"),
                frame: AdvancementFrame::Task,
                show_toast: false,
                hidden: false,
                icon_item: None,
                icon: None,
                background: None,
            }),
            requirements: vec![vec!["a".into()], vec!["b".into(), "c".into()]],
            at,
        })
    }

    fn sent(added: Vec<(&str, Arc<AdvancementData>)>) -> AdvancementsUpdate {
        AdvancementsUpdate {
            reset: false,
            added: added
                .into_iter()
                .map(|(id, data)| (id.to_owned(), data))
                .collect(),
            removed: Vec::new(),
            progress: Vec::new(),
            show_advancements: true,
        }
    }

    #[test]
    fn hashes_are_javas() {
        assert_eq!(string_hash("hello"), 99_162_322);
        assert_eq!(id_hash("a:b"), 97 * 31 + 98);
        let mut all = vec![6, 1, 9, 0];
        as_java_goes(&mut all, |n| *n);
        // Eight places: nine comes round to one.
        assert_eq!(all, [0, 1, 9, 6]);
    }

    #[test]
    fn a_tree_hangs_from_the_nearest_shown_parent() {
        let mut all = Advancements::default();
        all.apply(&sent(vec![
            ("m:leaf", data(Some("m:unseen"), (2.0, 1.5), true)),
            ("m:unseen", data(Some("m:root"), (1.0, 0.0), false)),
            ("m:root", data(None, (0.0, 0.0), true)),
            ("m:lost", data(Some("m:gone"), (0.0, 0.0), true)),
            ("m:plain_root", data(None, (0.0, 0.0), false)),
            ("m:loop", data(Some("m:loop"), (0.0, 0.0), true)),
        ]));
        assert_eq!(all.tabs.len(), 1);
        let nodes = &all.tabs[0].nodes;
        assert_eq!(nodes.len(), 2);
        assert_eq!(
            (nodes[1].at, nodes[1].parent),
            ((64.0, 40.0), Some((0.0, 0.0)))
        );
        let mut gone = sent(Vec::new());
        gone.removed = vec!["m:root".into()];
        all.apply(&gone);
        assert!(all.tabs.is_empty());
    }

    #[test]
    fn requirements_are_met_by_any_of_theirs() {
        let mut entry = Entry {
            data: data(None, (0.0, 0.0), true),
            progress: HashMap::from([("c".into(), true), ("a".into(), false)]),
        };
        assert_eq!(entry.met(), (1, 2));
        assert!(!entry.done());
        entry.progress.insert("a".into(), true);
        assert!(entry.done());
    }

    #[test]
    fn criteria_take_as_many_columns_as_fit() {
        let cells = vec![vec![TextSpan::new("x".into(), common::WHITE)]; 7];
        let grid = Criteria::laid_out(cells.clone(), &[30.0; 7], (100.0, 200.0));
        assert_eq!((grid.columns.len(), grid.w, grid.h), (3, 90.0, 27.0));
        let grid = Criteria::laid_out(cells, &[300.0; 7], (100.0, 20.0));
        assert_eq!((grid.columns.len(), grid.h), (1, 18.0));
    }
}
