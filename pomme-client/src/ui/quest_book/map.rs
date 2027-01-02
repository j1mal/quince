//! A chapter's quests on a map that can be dragged and zoomed,
//! `TreeJournalScreen`'s middle.

use std::collections::{HashMap, HashSet};

use super::data::{BOARD, Book, Chapter, Image, Quest};
use super::shapes::{Lit, Outlines, marks, millis};
use super::tracks::{Point, connect, route};
use crate::renderer::pipelines::menu_overlay::SpriteId;
use crate::ui::common::{FONT_SIZE, WHITE};
use crate::ui::mod_screens::Frame;
use crate::ui::quest_board::paint::{self, GREEN, INK, RULE, hex};
use crate::ui::quest_board::{t, ui};
use crate::ui::text::{InlineObject, Picture, TextSpan};

const ZOOM: f32 = 0.68;
const MOST_ZOOM: f32 = 1.6;
const LEAST_ZOOM: f32 = 0.001;
/// From here down lines are thin and share their way.
const FAR: f32 = 0.34;
/// A tile's side and its quest's place in it, in the map's own units.
const TILE: f32 = 48.0;
const MIDDLE: f32 = 16.0;
const SQUARE: f32 = 24.0;
/// The map's paper, which the world shows through: a slot's colour in the
/// pack, as measured on the real client.
const WASH: [f32; 4] = [0.271, 0.286, 0.329, 0.682];

type Rect = [f32; 4];

#[derive(Clone, Copy)]
struct Camera {
    zoom: f32,
    /// Where the map's own start is, from the canvas's corner.
    pan: (f32, f32),
    /// The canvas's size that is for.
    canvas: (f32, f32),
}

#[derive(Default)]
pub struct Map {
    cameras: HashMap<String, Camera>,
    dragged: Option<(f32, f32)>,
    outlines: Outlines,
    /// What to say of the quest that is pointed at, over everything else.
    words: Option<Words>,
}

/// A quest's id, the tiles around its own, which is first, and the lines
/// that belong to it.
struct Words {
    quest: String,
    tiles: Vec<Rect>,
    lines: Vec<Rect>,
}

/// A quest's tile where it is now.
struct Node<'a> {
    quest: &'a Quest,
    middle: Point,
    x: f32,
    y: f32,
    size: usize,
}

impl Node<'_> {
    fn rect(&self) -> Rect {
        let side = self.size as f32;
        [self.x, self.y, side, side]
    }
}

/// How far apart a chapter's places are. Those from other quest mods are
/// closer together.
fn spacing(chapter: &str) -> f32 {
    if chapter.starts_with("ftb:") {
        4.0 / 3.0
    } else if chapter.starts_with("boundless_import:chapter/") {
        1.6
    } else {
        1.0
    }
}

/// Large ones grow less than they say.
fn grown(size: f32) -> f32 {
    if size <= 1.0 { size } else { 2.0 - 1.0 / size }
}

fn side(size: f32, zoom: f32) -> usize {
    let side = (TILE * grown(size) * zoom).round() as usize;
    side.max(if zoom > FAR { 10 } else { 8 })
}

/// The box around all tiles, in the map's units at `zoom`.
fn bounds(quests: &[&Quest], zoom: f32, spacing: f32) -> Option<Rect> {
    let boxes = quests.iter().map(|quest| {
        let half = side(quest.size, zoom) as f32 / 2.0 / (zoom * spacing);
        let (x, y) = (quest.at.0 + MIDDLE, quest.at.1 + MIDDLE);
        [x - half, y - half, x + half, y + half]
    });
    boxes.reduce(|a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    })
}

/// The zoom at which everything fits.
fn fit(quests: &[&Quest], (w, h): (f32, f32), spacing: f32) -> f32 {
    let mut zoom = ZOOM;
    for _ in 0..4 {
        let Some([left, top, right, bottom]) = bounds(quests, zoom, spacing) else {
            return ZOOM;
        };
        let wide = (w - SQUARE) / ((right - left) * spacing).max(1.0);
        let high = (h - SQUARE) / ((bottom - top) * spacing).max(1.0);
        zoom = wide.min(high).clamp(LEAST_ZOOM, ZOOM);
    }
    zoom
}

/// The camera that has everything in the middle.
fn centred(quests: &[&Quest], (w, h): (f32, f32), spacing: f32) -> Camera {
    let zoom = fit(quests, (w, h), spacing);
    let [left, top, right, bottom] = bounds(quests, zoom, spacing).unwrap_or_default();
    let scale = zoom * spacing;
    let pan = (
        w / 2.0 - (left + right) / 2.0 * scale,
        h / 2.0 - (top + bottom) / 2.0 * scale,
    );
    Camera {
        zoom,
        pan,
        canvas: (w, h),
    }
}

impl Camera {
    /// Keeps some of the map in sight.
    fn hold(&mut self, quests: &[&Quest], (w, h): (f32, f32), spacing: f32) {
        let scale = self.zoom * spacing;
        let [left, top, right, bottom] = bounds(quests, self.zoom, spacing).unwrap_or_default();
        let within = |at: f32, low: f32, high: f32| at.min(high.max(low)).max(low);
        self.pan.0 = within(self.pan.0, -(right + 64.0) * scale, w - 32.0 - left * scale);
        self.pan.1 = within(
            self.pan.1,
            -(bottom + 64.0) * scale,
            (h - 48.0).max(0.0) - top * scale,
        );
    }
}

/// What is pointed at and what leads to it.
struct Traced<'a> {
    over: &'a str,
    /// Its own needs, theirs, and so on.
    before: HashSet<&'a str>,
}

impl<'a> Traced<'a> {
    fn new(over: &'a Quest, places: &HashMap<&'a str, usize>, nodes: &[Node<'a>]) -> Self {
        let mut before = HashSet::new();
        let mut next = vec![over];
        while let Some(quest) = next.pop() {
            for need in &quest.needs.quests {
                if let Some(at) = places.get(need.as_str())
                    && before.insert(need.as_str())
                {
                    next.push(nodes[*at].quest);
                }
            }
        }
        let over = over.id.as_str();
        Self { over, before }
    }

    fn holds(&self, from: &str, to: &str) -> bool {
        from == self.over
            || self.before.contains(from) && (to == self.over || self.before.contains(to))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    Locked,
    Finished,
    Available,
    Over,
}

struct Edge {
    state: State,
    color: [f32; 4],
    path: Vec<Point>,
}

/// What the map was told to do.
#[derive(Default)]
pub struct Told {
    pub clicked: Option<String>,
    /// Claim this quest's rewards.
    pub claims: Option<String>,
}

impl Map {
    pub fn centre(&mut self, chapter: &str) {
        self.cameras.remove(chapter);
    }

    pub fn build(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        book: &Book,
        chapter: &Chapter,
        selected: Option<&str>,
    ) -> Told {
        let [left, top, w, h] = area;
        let inside = [left + 4.0, top + 4.0, w - 8.0, h - 8.0];
        let quests: Vec<&Quest> = book.of_chapter(&chapter.id).collect();
        let apart = spacing(&chapter.id);
        let camera = self.moved(frame, area, &chapter.id, &quests);
        let scale = camera.zoom * apart;
        // Whole units from a start that is itself on the screen's own.
        let pan = |pan: f32| (pan * frame.gs).round() / frame.gs;
        let pan = (pan(camera.pan.0), pan(camera.pan.1));
        let shift = (pan.0 - pan.0.round(), pan.1 - pan.1.round());
        let place =
            |at: f32, from: f32, pan: f32| from + pan.round() + ((at + MIDDLE) * scale).round();
        let nodes: Vec<Node> = quests
            .iter()
            .map(|quest| {
                let size = side(quest.size, camera.zoom);
                let x = place(quest.at.0, left, pan.0);
                let y = place(quest.at.1, top, pan.1);
                let half = (size / 2) as f32;
                Node {
                    quest,
                    middle: (x as i32, y as i32),
                    x: x - half + shift.0,
                    y: y - half + shift.1,
                    size,
                }
            })
            .collect();
        let places: HashMap<&str, usize> = (nodes.iter().enumerate())
            .map(|(at, node)| (node.quest.id.as_str(), at))
            .collect();
        let over = match self.dragged {
            None if frame.hovers(inside) => {
                nodes.iter().rposition(|node| frame.hovers(node.rect()))
            }
            _ => None,
        };
        let traced = over.map(|at| Traced::new(nodes[at].quest, &places, &nodes));
        let edges = edges(&nodes, &places, traced.as_ref(), camera.zoom);
        let mut told = Told::default();
        frame.rect(area, WASH);
        frame.clipped(inside, |frame| {
            for image in &chapter.images {
                let corner = (left + pan.0, top + pan.1);
                picture(frame, image, corner, scale);
            }
            grid(frame, area, pan);
            for edge in &edges {
                edge.draw(frame, inside, shift, camera.zoom);
            }
            for (at, node) in nodes.iter().enumerate() {
                let lit = Lit {
                    chosen: selected == Some(node.quest.id.as_str()),
                    over: over == Some(at),
                };
                let (mut corner, mut size) = ((node.x, node.y), node.size);
                if !seen(node.rect(), inside) {
                    continue;
                }
                if lit.over {
                    let more = ((size as f32 * 0.07).round() as usize).clamp(1, 2);
                    size += 2 * more;
                    corner = (corner.0 - more as f32, corner.1 - more as f32);
                }
                self.outlines.tile(frame, node.quest, corner, size, lit);
                let ready = book.claim_of(&node.quest.id).is_some();
                let pinned = book.pins.contains(&node.quest.id);
                marks(frame, node.quest, corner, size, (ready, pinned));
            }
        });
        border(frame, area);
        if let Some(at) = over {
            let node = &nodes[at];
            if frame.clicks(node.rect()) {
                let id = Some(node.quest.id.clone());
                if frame.pointer.shift && book.claim_of(&node.quest.id).is_some() {
                    told.claims = id;
                } else {
                    told.clicked = id;
                }
            }
            let mut tiles: Vec<Rect> = nodes.iter().map(Node::rect).collect();
            tiles.swap(0, at);
            self.words = Some(Words {
                quest: node.quest.id.clone(),
                tiles,
                lines: hot(&edges),
            });
        }
        let grabs = frame.pointer.clicked && frame.hovers(inside);
        let holds = frame.pointer.held && (self.dragged.is_some() || grabs);
        self.dragged = holds.then_some(frame.pointer.at);
        told
    }

    pub fn tooltip(&mut self, frame: &mut Frame, book: &Book) {
        if let Some(words) = self.words.take()
            && let Some(quest) = book.quest(&words.quest)
        {
            tooltip(frame, book, quest, &words);
        }
    }

    /// The chapter's camera after what the mouse did.
    fn moved(&mut self, frame: &Frame, area: Rect, chapter: &str, quests: &[&Quest]) -> Camera {
        let [left, top, w, h] = area;
        let apart = spacing(chapter);
        let first = || centred(quests, (w, h), apart);
        let camera = self.cameras.entry(chapter.to_owned()).or_insert_with(first);
        // What was in the middle stays there when the canvas changes.
        camera.pan.0 += (w - camera.canvas.0) / 2.0;
        camera.pan.1 += (h - camera.canvas.1) / 2.0;
        camera.canvas = (w, h);
        let at = frame.pointer.at;
        if let Some(from) = self.dragged {
            camera.pan.0 += at.0 - from.0;
            camera.pan.1 += at.1 - from.1;
        }
        if frame.hovers(area) && frame.pointer.scroll != 0.0 {
            let least = (fit(quests, (w, h), apart) / 2.0).clamp(LEAST_ZOOM, MOST_ZOOM);
            let wanted = camera.zoom * 1.2_f32.powf(frame.pointer.scroll.clamp(-20.0, 20.0));
            let zoom = wanted.clamp(least, MOST_ZOOM);
            let by = zoom / camera.zoom;
            let under = (at.0 - left, at.1 - top);
            camera.pan.0 = under.0 - (under.0 - camera.pan.0) * by;
            camera.pan.1 = under.1 - (under.1 - camera.pan.1) * by;
            camera.zoom = zoom;
        }
        camera.hold(quests, (w, h), apart);
        *camera
    }
}

/// Any of `rect`, with its marks, is in `area`.
fn seen([x, y, w, h]: Rect, area: Rect) -> bool {
    const MARKS: f32 = 6.0;
    x + w + MARKS > area[0]
        && y + h + MARKS > area[1]
        && x - MARKS < area[0] + area[2]
        && y - MARKS < area[1] + area[3]
}

fn grid(frame: &mut Frame, [x, y, w, h]: Rect, pan: (f32, f32)) {
    let color = [RULE[0], RULE[1], RULE[2], 0x25 as f32 / 255.0];
    let mut at = pan.0.round().rem_euclid(SQUARE);
    while at < w {
        frame.rect([x + at, y, 1.0, h], color);
        at += SQUARE;
    }
    let mut at = pan.1.round().rem_euclid(SQUARE);
    while at < h {
        frame.rect([x, y + at, w, 1.0], color);
        at += SQUARE;
    }
}

/// The edge of the survival inventory's picture of the player.
fn border(frame: &mut Frame, [x, y, w, h]: Rect) {
    const EDGE: f32 = 4.0;
    // Where its parts are in the picture, and how large.
    let columns = [
        (x, EDGE, 24.0, EDGE),
        (x + EDGE, w - 2.0 * EDGE, 50.0, 1.0),
        (x + w - EDGE, EDGE, 73.0, EDGE),
    ];
    let rows = [
        (y, EDGE, 6.0, EDGE),
        (y + EDGE, h - 2.0 * EDGE, 40.0, 1.0),
        (y + h - EDGE, EDGE, 76.0, EDGE),
    ];
    for (row, (top, tall, v, rows)) in rows.into_iter().enumerate() {
        for (column, (left, wide, u, columns)) in columns.into_iter().enumerate() {
            if (row, column) == (1, 1) {
                continue;
            }
            let part = [
                u / 176.0,
                v / 166.0,
                (u + columns) / 176.0,
                (v + rows) / 166.0,
            ];
            frame.picture(SpriteId::InventoryBackground, [left, top, wide, tall], part);
        }
    }
}

fn picture(frame: &mut Frame, image: &Image, corner: (f32, f32), scale: f32) {
    let (namespace, path) = image
        .texture
        .split_once(':')
        .unwrap_or(("minecraft", &image.texture));
    // 1.20.1 names the file.
    let path = path.strip_prefix("textures/").unwrap_or(path);
    let mut tile = TextSpan::new("\u{FFFC}".to_owned(), WHITE);
    tile.inline_object = Some(InlineObject::Picture(Picture {
        texture: format!("{namespace}:{}", path.strip_suffix(".png").unwrap_or(path)),
        left: 0,
        up: 1,
        size: 9,
        advance: 9,
    }));
    let [x, y, w, h] = image.rect;
    // A picture in a line of text is nine units a side.
    let large = w.min(h) * scale / 9.0;
    frame.elements.push(
        crate::renderer::pipelines::menu_overlay::MenuElement::TextSpans {
            x: (corner.0 + x * scale) * frame.gs,
            y: (corner.1 + y * scale + large) * frame.gs,
            spans: vec![tile],
            scale: FONT_SIZE * large * frame.gs,
            centered: false,
        },
    );
}

/// `QuestLineStyle`: the lines that are shown, those on top last.
fn edges(
    nodes: &[Node],
    places: &HashMap<&str, usize>,
    traced: Option<&Traced>,
    zoom: f32,
) -> Vec<Edge> {
    let pulse = (millis() as f32 * std::f32::consts::PI / 1250.0).cos();
    let pulse = (12.0 - 12.0 * pulse) / 100.0;
    let bright = |part: f32| part + (1.0 - part) * pulse;
    let done = [bright(GREEN[0]), bright(GREEN[1]), bright(GREEN[2]), 1.0];
    let mut edges = Vec::new();
    let mut paths = Vec::new();
    for child in nodes {
        for need in &child.quest.needs.quests {
            let Some(parent) = places.get(need.as_str()).map(|at| &nodes[*at]) else {
                continue;
            };
            let over = |id: &str| traced.is_some_and(|traced| traced.over == id);
            let on_trace =
                traced.is_some_and(|traced| traced.holds(&parent.quest.id, &child.quest.id));
            if child.quest.hides_needs && !over(&child.quest.id)
                || parent.quest.hides_unlocks && !on_trace
            {
                continue;
            }
            let state = match (parent.quest.complete, child.quest.complete) {
                _ if on_trace => State::Over,
                (false, _) => State::Locked,
                (true, true) => State::Finished,
                (true, false) => State::Available,
            };
            let color = match state {
                State::Over if over(&parent.quest.id) => hex(0xFF83_D56C),
                State::Over => hex(0xFFEF_A545),
                State::Locked => [INK[0], INK[1], INK[2], 0.86],
                _ => done,
            };
            paths.push(connect(parent.middle, child.middle));
            edges.push(Edge {
                state,
                color,
                path: Vec::new(),
            });
        }
    }
    if zoom > FAR {
        route(&mut paths, 4);
    }
    for (edge, path) in edges.iter_mut().zip(paths) {
        edge.path = path;
    }
    edges.sort_by_key(|edge| edge.state);
    edges
}

impl Edge {
    fn draw(&self, frame: &mut Frame, area: Rect, shift: (f32, f32), zoom: f32) {
        let area = [area[0] - shift.0, area[1] - shift.1, area[2], area[3]];
        let fill = |frame: &mut Frame, [x, y, w, h]: Rect, color: [f32; 4]| {
            frame.rect([x + shift.0, y + shift.1, w, h], color);
        };
        let thin = zoom <= FAR;
        let (wide, before) = if thin { (1.0, 0.0) } else { (3.0, 1.0) };
        let part = |ends: &[Point]| {
            let low = (
                ends[0].0.min(ends[1].0) as f32,
                ends[0].1.min(ends[1].1) as f32,
            );
            let high = (
                ends[0].0.max(ends[1].0) as f32,
                ends[0].1.max(ends[1].1) as f32,
            );
            let rect = [
                low.0 - before,
                low.1 - before,
                high.0 - low.0 + wide,
                high.1 - low.1 + wide,
            ];
            cut(rect, area)
        };
        if !thin {
            for ends in self.path.windows(2) {
                let [x, y, w, h] = part(ends);
                if w > 0.0 && h > 0.0 {
                    let down = ends[0].0 == ends[1].0;
                    let shade = match down {
                        true => [x + w, y, 1.0, h],
                        false => [x, y + h, w, 1.0],
                    };
                    fill(frame, shade, hex(0x7300_0000));
                }
            }
        }
        // Once each, for the corners of a clear line.
        let mut drawn: Option<Rect> = None;
        for ends in self.path.windows(2) {
            let mut rect = part(ends);
            if let Some(last) = drawn
                && !thin
            {
                let down = ends[0].0 == ends[1].0;
                let corner = cut(last, rect);
                if corner[2] > 0.0 && corner[3] > 0.0 {
                    let side = usize::from(down);
                    if corner[side] <= rect[side] {
                        rect[side] += corner[side + 2];
                    }
                    rect[side + 2] = (rect[side + 2] - corner[side + 2]).max(0.0);
                }
            }
            drawn = Some(part(ends));
            if rect[2] > 0.0 && rect[3] > 0.0 {
                fill(frame, rect, self.color);
            }
        }
        if !thin && matches!(self.state, State::Available | State::Over) {
            self.dashes(frame, area, &fill);
        }
    }

    /// Short marks that run along the line.
    fn dashes(&self, frame: &mut Frame, area: Rect, fill: &impl Fn(&mut Frame, Rect, [f32; 4])) {
        const STEP: i32 = 8;
        const LONG: i32 = 2;
        let dark = self.color.map(|part| part * 0.45);
        let dark = [dark[0], dark[1], dark[2], 1.0];
        let phase = (millis() / 104 % STEP as u64) as i32;
        let mut before = 0;
        for ends in self.path.windows(2) {
            let (a, b) = (ends[0], ends[1]);
            let down = a.0 == b.0;
            let (from, to) = if down { (a.1, b.1) } else { (a.0, b.0) };
            let way = (to - from).signum();
            let long = (to - from).abs();
            // Only those in sight: a line may be far longer than the screen.
            let (low, high) = match down {
                true => (area[1] as i32, (area[1] + area[3]) as i32),
                false => (area[0] as i32, (area[0] + area[2]) as i32),
            };
            let (near, far) = match way > 0 {
                true => (low - from, high - from),
                false => (from - high, from - low),
            };
            let first = (phase - before).rem_euclid(STEP) - STEP;
            let skipped = (near - first).div_euclid(STEP).max(0) * STEP;
            let mut at = first + skipped;
            while at < long.min(far.max(0)) {
                let (start, end) = (at.max(0), (at + LONG).min(long));
                if start < end {
                    let (one, other) = (from + way * start, from + way * end);
                    let (low, size) = (one.min(other) as f32, (end - start) as f32);
                    let rect = match down {
                        true => [a.0 as f32, low, 1.0, size],
                        false => [low, a.1 as f32, size, 1.0],
                    };
                    fill(frame, rect, dark);
                }
                at += STEP;
            }
            before += long;
        }
    }
}

/// What two boxes have in common.
fn cut([x, y, w, h]: Rect, other: Rect) -> Rect {
    let (left, top) = (x.max(other[0]), y.max(other[1]));
    let right = (x + w).min(other[0] + other[2]);
    let bottom = (y + h).min(other[1] + other[3]);
    [left, top, (right - left).max(0.0), (bottom - top).max(0.0)]
}

/// The word for whose progress counts.
pub fn owner(quest: &Quest) -> String {
    match quest.ownership.as_str() {
        "personal" | "player" => ui("ownership_player", "Player", &[]),
        "community" | "global" => ui("ownership_community", "Community", &[]),
        _ => ui("ownership_party", "Party", &[]),
    }
}

/// The quests this one still waits for.
pub fn missing<'a>(book: &'a Book, quest: &Quest) -> Vec<&'a Quest> {
    let needs = quest.needs.quests.iter();
    needs
        .filter_map(|id| book.quest(id))
        .filter(|quest| !quest.complete)
        .collect()
}

/// `QuestLinks.requirement`.
pub fn requirement(quest: &Quest) -> String {
    let needs = &quest.needs;
    match needs.mode.as_str() {
        _ if needs.undisclosed => t("links.undisclosed", &[]),
        "at_least" => t("links.at_least", &[&needs.least.to_string()]),
        "any" => t("links.any", &[]),
        _ => t("links.all", &[]),
    }
}

/// What a quest says when pointed at, where it hides the least.
fn tooltip(frame: &mut Frame, book: &Book, quest: &Quest, words: &Words) {
    let (sw, sh) = (frame.w.ceil(), frame.h.ceil());
    let room = (sw / 2.0 - 20.0).clamp(40.0, 230.0);
    let wrapped = |frame: &Frame, spans: Vec<TextSpan>, room: f32| {
        crate::ui::chat::wrap_spans(&spans, room, &|spans| paint::spans_width(frame, spans))
    };
    let title = wrapped(frame, paint::spans(&quest.title, INK), (room / 1.5).floor());
    let mut below = Vec::new();
    if !quest.subtitle.trim().is_empty() && quest.subtitle != quest.title {
        below.push(paint::spans(&quest.subtitle, INK));
    }
    if quest.chapter != BOARD {
        below.push(paint::spans(&owner(quest), INK));
    }
    if !quest.unlocked && !quest.complete {
        let missing = missing(book, quest);
        let words = match &missing[..] {
            [] => requirement(quest),
            [one] => ui("finish_first", "Finish %s", &[&one.title]),
            several => {
                let titles: Vec<_> = several.iter().map(|quest| quest.title.as_str()).collect();
                let all = requirement(quest);
                format!("{}: {}", all.trim_end_matches('.'), titles.join(", "))
            }
        };
        below.push(paint::spans(&words, INK));
    }
    if book.claim_of(&quest.id).is_some() {
        let words = ui("node_shift_claim", "Shift-click to claim", &[]);
        below.push(paint::spans(&words, INK));
    }
    let lines: Vec<_> = below
        .into_iter()
        .flat_map(|spans| wrapped(frame, spans, room))
        .collect();
    let long = |lines: &[Vec<TextSpan>], scale: f32| {
        let long = lines.iter().map(|line| paint::spans_width(frame, line));
        (long.fold(0.0, f32::max) * scale).ceil()
    };
    let w = 16.0 + long(&title, 1.5).max(long(&lines, 1.0));
    let h = 14.0 + 17.0 * title.len() as f32 + 11.0 * lines.len() as f32;
    let (x, y) = placed(frame.pointer.at, (sw, sh), (w, h), words);
    paint::panel(frame, [x, y, w, h]);
    let mut top = y + 8.0;
    for line in title {
        paint::styled(frame, (x + 8.0, top), line, 1.5);
        top += 17.0;
    }
    for line in lines {
        paint::styled(frame, (x + 8.0, top), line, 1.0);
        top += 11.0;
    }
}

/// Where a tooltip would hide the lines of the quest it is about.
fn hot(edges: &[Edge]) -> Vec<Rect> {
    let over = edges.iter().filter(|edge| edge.state == State::Over);
    let parts = over.flat_map(|edge| edge.path.windows(2));
    parts
        .map(|ends| {
            let (a, b) = (ends[0], ends[1]);
            let (x, y) = (a.0.min(b.0) as f32, a.1.min(b.1) as f32);
            let (wide, high) = (a.0.abs_diff(b.0) as f32, a.1.abs_diff(b.1) as f32);
            [x - 5.0, y - 5.0, wide + 10.0, high + 10.0]
        })
        .collect()
}

fn touch(a: Rect, b: Rect) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn placed(
    pointer: (f32, f32),
    (sw, sh): (f32, f32),
    (w, h): (f32, f32),
    words: &Words,
) -> (f32, f32) {
    const GAP: f32 = 9.0;
    const AWAY: f32 = 3.0;
    let [x, y, side, _] = words.tiles.first().copied().unwrap_or_default();
    let own = [x - AWAY, y - AWAY, side + 2.0 * AWAY, side + 2.0 * AWAY];
    let (across, down) = (
        (x + side / 2.0 - w / 2.0).floor(),
        (y + side / 2.0 - h / 2.0).floor(),
    );
    let held = |(x, y): (f32, f32)| {
        (
            x.min(sw - w - AWAY).max(AWAY),
            y.min(sh - h - AWAY).max(AWAY),
        )
    };
    let cost = |(x, y): (f32, f32)| {
        let rect = [x, y, w, h];
        let others = words
            .tiles
            .iter()
            .filter(|tile| touch(rect, **tile))
            .count() as u64;
        let point = [pointer.0 - AWAY, pointer.1 - AWAY, 2.0 * AWAY, 2.0 * AWAY];
        others
            + u64::from(words.lines.iter().any(|line| touch(rect, *line))) * 100_000
            + u64::from(touch(rect, own)) * 1_000_000
            + u64::from(touch(rect, point)) * 10_000_000
    };
    let around = [
        (x + side + GAP, down),
        (x - GAP - w, down),
        (across, y + side + GAP),
        (across, y - GAP - h),
        (x + side + GAP, y + side + GAP),
        (x - GAP - w, y + side + GAP),
        (x + side + GAP, y - GAP - h),
        (x - GAP - w, y - GAP - h),
    ];
    let best = around
        .map(held)
        .into_iter()
        .map(|at| (cost(at), at))
        .reduce(|a, b| if b.0 < a.0 { b } else { a });
    let (least, mut best) = best.unwrap_or((0, (AWAY, AWAY)));
    if least >= 100_000 {
        // The nearest place that hides none of it.
        let steps = ((w / 5.0).floor().max(8.0), (h / 3.0).floor().max(8.0));
        let mut nearest = f32::MAX;
        let mut left = AWAY;
        while left + w <= sw - AWAY {
            let mut top = AWAY;
            while top + h <= sh - AWAY {
                let far = (left - across).abs() + (top - down).abs();
                if far < nearest && cost((left, top)) < 100_000 {
                    (nearest, best) = (far, (left, top));
                }
                top += steps.1;
            }
            left += steps.0;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_share_what_both_cover() {
        let a = [0.0, 0.0, 10.0, 10.0];
        assert_eq!(cut(a, [5.0, 6.0, 10.0, 10.0]), [5.0, 6.0, 5.0, 4.0]);
        assert_eq!(cut(a, [20.0, 0.0, 1.0, 1.0])[2], 0.0);
        assert!(!touch(a, [10.0, 0.0, 5.0, 5.0]));
    }

    #[test]
    fn a_camera_has_no_trouble_with_an_empty_chapter() {
        let mut camera = centred(&[], (10.0, 10.0), 1.0);
        camera.hold(&[], (10.0, 10.0), 1.0);
        assert!(camera.zoom > 0.0 && camera.pan.0.is_finite());
    }

    #[test]
    fn large_tiles_grow_less_than_they_say() {
        assert_eq!(side(1.0, ZOOM), 33);
        assert_eq!(side(2.0, ZOOM), 49);
        assert_eq!(side(1.0, 0.01), 8);
    }
}
