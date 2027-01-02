//! How Waybound draws: a window cut from the pack's inventory, its buttons,
//! and lines of text on them.

use pomme_item::ItemStackData;

use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId};
use crate::ui::common::{FONT_SIZE, WHITE};
use crate::ui::mod_screens::Frame;
use crate::ui::text::TextSpan;

pub type Rect = [f32; 4];

/// Measured beside the real client with Better MC's look.
pub const INK: [f32; 4] = [0.988, 0.988, 0.988, 1.0];
pub const RULE: [f32; 4] = [0.647, 0.667, 0.682, 1.0];
const DANGER: [f32; 4] = [0.494, 0.125, 0.18, 1.0];
const DANGER_OVER: [f32; 4] = [0.62, 0.165, 0.227, 1.0];
pub const GREEN: [f32; 4] = [0.502, 0.859, 0.408, 1.0];
const GOLD: [f32; 4] = [1.0, 0.8, 0.3, 1.0];
const OFF: [f32; 4] = [0.627, 0.627, 0.627, 1.0];

/// The narrowest button that has its words beside its picture.
const WITH_WORDS: f32 = 44.0;

/// The small signs on buttons, drawn here as plain shapes.
#[derive(Clone, Copy, PartialEq)]
pub enum Sign {
    Back,
    Cancel,
    Accept,
    Add,
    Pin,
    Pinned,
    Earlier,
    Later,
    Lock,
    Edit,
    /// What Waybound gives a button it has no other sign for.
    Next,
    /// [`Self::Accept`] without its colour.
    Check,
}

impl Sign {
    fn shape(self) -> &'static [&'static str] {
        match self {
            Self::Back => &[
                "    #      ",
                "   ##      ",
                "  ##       ",
                " ##        ",
                "###########",
                "###########",
                " ##        ",
                "  ##       ",
                "   ##      ",
                "    #      ",
            ],
            Self::Cancel => &[
                "#        #",
                "##      ##",
                " ##    ## ",
                "  ##  ##  ",
                "   ####   ",
                "   ####   ",
                "  ##  ##  ",
                " ##    ## ",
                "##      ##",
                "#        #",
            ],
            Self::Next => &[
                "      #    ",
                "      ##   ",
                "       ##  ",
                "        ## ",
                "###########",
                "###########",
                "        ## ",
                "       ##  ",
                "      ##   ",
                "      #    ",
            ],
            Self::Accept | Self::Check => &[
                "            ##",
                "           ## ",
                "          ##  ",
                "#        ##   ",
                "##      ##    ",
                " ##    ##     ",
                "  ##  ##      ",
                "   ####       ",
                "    ##        ",
            ],
            Self::Add => &[
                "   ##   ", "   ##   ", "   ##   ", "########", "########", "   ##   ", "   ##   ",
                "   ##   ",
            ],
            Self::Pin => &[
                " ######## ",
                " #      # ",
                "  ######  ",
                "   #  #   ",
                "   #  #   ",
                "  #    #  ",
                " #      # ",
                "##########",
                "    ##    ",
                "    ##    ",
                "    #     ",
                "    #     ",
            ],
            Self::Pinned => &[
                " ######## ",
                " ######## ",
                "  ######  ",
                "   ####   ",
                "   ####   ",
                "  ######  ",
                " ######## ",
                "##########",
                "    ##    ",
                "    ##    ",
                "    #     ",
                "    #     ",
            ],
            Self::Earlier => &[
                "    #", "   # ", "  #  ", " #   ", "#    ", " #   ", "  #  ", "   # ", "    #",
            ],
            Self::Lock => &[
                " #### ", " #  # ", " #  # ", "######", "## ###", "## ###", "######",
            ],
            Self::Edit => &[
                "          ##  ",
                "         #### ",
                "        ######",
                "       ###### ",
                "      ######  ",
                "     ######   ",
                "    ######    ",
                "   ######     ",
                "  ######      ",
                " ######       ",
                " #####        ",
                " ####         ",
                " ###          ",
                "##            ",
            ],
            Self::Later => &[
                "#    ", " #   ", "  #  ", "   # ", "    #", "   # ", "  #  ", " #   ", "#    ",
            ],
        }
    }

    fn size(self) -> (f32, f32) {
        let shape = self.shape();
        (shape[0].len() as f32, shape.len() as f32)
    }

    fn color(self) -> [f32; 4] {
        match self {
            Self::Accept | Self::Add => GREEN,
            Self::Pinned => GOLD,
            _ => WHITE,
        }
    }

    pub fn draw(self, frame: &mut Frame, x: f32, y: f32, color: [f32; 4]) {
        for (row, line) in self.shape().iter().enumerate() {
            let mut from = 0;
            for run in line.split_inclusive(' ') {
                let long = run.trim_end().len();
                if long > 0 {
                    frame.rect([x + from as f32, y + row as f32, long as f32, 1.0], color);
                }
                from += run.len();
            }
        }
    }
}

/// What a button has before its words.
#[derive(Clone, Copy)]
pub enum Face<'a> {
    Item(&'a str),
    /// The item and the words in the button's middle.
    CenteredItem(&'a str),
    Sign(Sign),
    /// The same, for what can't be undone.
    Danger(Sign),
    Words,
    /// Words from the left edge on.
    Plain,
    PlainDanger,
    /// The same on the tab that is open, which looks as if pointed at.
    Chosen,
}

pub fn width(frame: &Frame, text: &str) -> f32 {
    let spans = [TextSpan::new(text.to_owned(), INK)];
    (frame.spans_width)(&spans, FONT_SIZE).ceil()
}

/// One line, `scale` times its size, cut off with dots at `most`.
pub fn line(
    frame: &mut Frame,
    (x, y): (f32, f32),
    most: f32,
    text: &str,
    scale: f32,
    shadow: bool,
) {
    colored(frame, (x, y), most, text, (INK, scale, shadow));
}

pub fn colored(
    frame: &mut Frame,
    (x, y): (f32, f32),
    most: f32,
    text: &str,
    (color, scale, shadow): ([f32; 4], f32, bool),
) {
    let most = most / scale;
    let mut shown = text.to_owned();
    if width(frame, text) > most {
        let dots = width(frame, "...");
        while !shown.is_empty() && width(frame, &shown) + dots > most {
            shown.pop();
        }
        shown.truncate(shown.trim_end().len());
        shown.push_str("...");
    }
    let gs = frame.gs;
    frame.elements.push(MenuElement::McText {
        x: x * gs,
        y: y * gs,
        spans: vec![TextSpan::new(shown, color)],
        scale: FONT_SIZE * gs * scale,
        centered: false,
        shadow,
    });
}

/// `NativeMenu.panel`: the edges of the inventory's picture, the rest in the
/// colour beside its slots.
pub fn panel(frame: &mut Frame, [x, y, w, h]: Rect) {
    const EDGE: f32 = 6.0;
    let (right, bottom) = (170.0, 160.0);
    let columns = [
        [x, EDGE, 0.0, EDGE],
        [x + EDGE, w - 2.0 * EDGE, 80.0, 1.0],
        [x + w - EDGE, EDGE, right, EDGE],
    ];
    let rows = [
        [y, EDGE, 0.0, EDGE],
        [y + EDGE, h - 2.0 * EDGE, 80.0, 1.0],
        [y + h - EDGE, EDGE, bottom, EDGE],
    ];
    for (row, [top, tall, v, rows]) in rows.into_iter().enumerate() {
        for (column, [left, wide, u, columns]) in columns.into_iter().enumerate() {
            let v = if (row, column) == (1, 1) { 5.0 } else { v };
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

/// A line across, or down.
pub fn rule(frame: &mut Frame, rect: Rect, color: [f32; 4]) {
    frame.rect(rect, color);
}

/// The button's own picture; true under the pointer.
pub fn face(frame: &mut Frame, rect: Rect, enabled: bool) -> bool {
    let over = enabled && frame.hovers(rect);
    sprite(frame, rect, enabled, over);
    over
}

fn sprite(frame: &mut Frame, rect: Rect, enabled: bool, over: bool) {
    let sprite = match (enabled, over) {
        (false, _) => SpriteId::ButtonDisabled,
        (true, true) => SpriteId::ButtonHover,
        (true, false) => SpriteId::ButtonNormal,
    };
    let [x, y, w, h] = rect.map(|side| side * frame.gs);
    frame.elements.push(MenuElement::NineSlice {
        x,
        y,
        w,
        h,
        sprite,
        border: if enabled { 3.0 } else { 1.0 } * frame.gs,
        tint: WHITE,
    });
}

/// Where the words on a button as high as `h` lie.
pub fn words_y(y: f32, h: f32) -> f32 {
    y + ((h - 9.0) / 2.0).floor() + 1.0
}

/// How wide a button with `label` gets where there is room for `most`.
pub fn button_width(frame: &Frame, label: &str, most: f32, pictured: bool) -> f32 {
    let words = width(frame, label);
    let wanted = if pictured {
        (28.0 + words + 5.0).max(WITH_WORDS)
    } else {
        (7.0 + words + 5.0).max(20.0)
    };
    wanted.min(most).max(1.0)
}

/// A button; true when clicked. One too narrow for words says them in a
/// tooltip.
pub fn button(frame: &mut Frame, rect: Rect, label: &str, look: Face, enabled: bool) -> bool {
    let [x, y, w, h] = rect;
    #[cfg(feature = "test-harness")]
    crate::harness::buttons::note(label, rect.map(|side| side * frame.gs));
    let over = enabled && frame.hovers(rect);
    sprite(frame, rect, enabled, over || matches!(look, Face::Chosen));
    let ink = if enabled { WHITE } else { OFF };
    let wide = w >= WITH_WORDS;
    let item_y = y + ((h - 16.0) / 2.0).floor();
    let mut words = (x + 28.0, w - 33.0);
    if enabled && matches!(look, Face::Danger(_) | Face::PlainDanger) {
        let red = if over { DANGER_OVER } else { DANGER };
        frame.rect([x + 2.0, y + 2.0, w - 4.0, h - 4.0], red);
    }
    match look {
        Face::Item(name) => {
            let at = if wide {
                6.0
            } else {
                ((w - 16.0) / 2.0).floor()
            };
            item(frame, x + at, item_y, name);
        }
        Face::CenteredItem(name) => {
            let room = if wide { w - 28.0 } else { 0.0 };
            let long = width(frame, label).min(room);
            let all = if long > 0.0 { 18.0 + long } else { 16.0 };
            let left = x + ((w - all) / 2.0).floor();
            item(frame, left, item_y, name);
            words = (left + 18.0, long);
        }
        Face::Sign(sign) | Face::Danger(sign) => {
            let (wide_sign, tall) = sign.size();
            let middle = if wide { 14.0 } else { (w / 2.0).floor() };
            let at = (
                x + middle - (wide_sign / 2.0).floor(),
                y + ((h - tall) / 2.0).floor(),
            );
            let color = if enabled { sign.color() } else { OFF };
            sign.draw(frame, at.0, at.1, color);
        }
        Face::Words => {
            words = (
                x + ((w - width(frame, label)) / 2.0).floor().max(5.0),
                w - 10.0,
            )
        }
        Face::Plain | Face::PlainDanger | Face::Chosen => words = (x + 7.0, w - 12.0),
    }
    let only_words = matches!(
        look,
        Face::Words | Face::Plain | Face::PlainDanger | Face::Chosen
    );
    if (wide || only_words) && words.1 > 0.0 {
        let at = (words.0, words_y(y, h));
        colored(frame, at, words.1 + 1.0, label, (ink, 1.0, true));
    } else if frame.hovers(rect) {
        frame.tooltip(&[(label, WHITE)]);
    }
    enabled && frame.clicks(rect)
}

/// A button as wide as its words that ends at `right`: where the next one
/// ends, and whether it was clicked.
pub fn link(
    frame: &mut Frame,
    (right, y): (f32, f32),
    most: f32,
    label: &str,
    look: Face,
    enabled: bool,
) -> (f32, bool) {
    let long = button_width(
        frame,
        label,
        most,
        !matches!(look, Face::Plain | Face::PlainDanger),
    );
    let rect = [right - long, y, long, 20.0];
    let clicked = button(frame, rect, label, look, enabled);
    (rect[0] - 4.0, clicked)
}

/// `WayboundConfirmScreen`: a window with a title, what it means and two
/// answers; true for `yes`.
pub fn question(
    frame: &mut Frame,
    title: &str,
    help: &str,
    yes: (&str, Face),
    no: (&str, Face),
) -> Option<bool> {
    let (sw, sh) = (frame.w.ceil(), frame.h.ceil());
    let w = (sw - 32.0).min(400.0);
    let lines = frame.broken(help, w - 32.0);
    let h = (94.0 + 11.0 * lines.len() as f32).min(sh - 32.0);
    let (left, top) = (((sw - w) / 2.0).floor(), ((sh - h) / 2.0).floor());
    panel(frame, [left, top, w, h]);
    let (x, room) = (left + 16.0, w - 32.0);
    line(frame, (x, top + 16.0), room, title, 1.0, false);
    rule(frame, [x, top + 32.0, room, 1.0], RULE);
    for (at, part) in lines.iter().enumerate() {
        let y = top + 42.0 + 11.0 * at as f32;
        line(frame, (x, y), room + 8.0, part, 1.0, false);
    }
    rule(frame, [x, top + h - 44.0, room, 1.0], RULE);
    let y = top + h - 36.0;
    let most = ((w - 36.0) / 2.0).floor();
    let right = left + w - 16.0;
    let (right, sure) = link(frame, (right, y), most, yes.0, yes.1, true);
    let (_, unsure) = link(frame, (right, y), most, no.0, no.1, true);
    (sure || unsure).then_some(sure)
}

/// An item's picture, without its tooltip.
pub fn item(frame: &mut Frame, x: f32, y: f32, name: &str) {
    if let Some(stack) = stack_of(name) {
        frame.icon(x, y, 16.0, &stack);
    }
}

pub fn stack_of(name: &str) -> Option<ItemStackData> {
    crate::ui::mod_screens::stack(name, 1)
}

/// `JournalUi.bar`: the experience bar at any width, its middle repeated.
pub fn bar(frame: &mut Frame, (x, y): (f32, f32), w: f32, done: f32) {
    strip(frame, SpriteId::ExperienceBarBackground, (x, y), w, w);
    let done = (w * done.clamp(0.0, 1.0)).floor();
    strip(frame, SpriteId::ExperienceBarProgress, (x, y), w, done);
}

fn strip(frame: &mut Frame, sprite: SpriteId, (x, y): (f32, f32), w: f32, shown: f32) {
    const LONG: f32 = 182.0;
    const END: f32 = 2.0;
    if w < 2.0 * END {
        return;
    }
    let mut part = |from: f32, long: f32, u: f32| {
        let long = long.min(shown - from);
        if long > 0.0 {
            let uv = [u / LONG, 0.0, (u + long) / LONG, 1.0];
            frame.picture(sprite, [x + from, y, long, 5.0], uv);
        }
    };
    part(0.0, END, 0.0);
    let mut from = END;
    while from < w - END {
        let long = (LONG - 2.0 * END).min(w - END - from);
        part(from, long, END);
        from += long;
    }
    part(w - END, END, LONG - END);
}
