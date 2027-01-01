//! Books open in the hands or on a lectern: to read (`BookViewScreen`), and a
//! book and quill to write in and sign (`BookEditScreen`).
// TODO: clicking links in a page, and its hover texts.

use pomme_item::ItemStackData;
use pomme_protocol::serverbound::GamePacket;

use super::chat::wrap_spans;
use super::common::FONT_SIZE;
use super::mod_screens::{Action, Frame};
use super::recorded_screen;
use super::tag_tooltips::tag_of;
use super::text::{TextSpan, legacy_format_spans};
use super::text_edit::{MultilineField, SystemClipboard, TextFieldState};
use crate::renderer::pipelines::menu_overlay::MenuElement;

const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// The picture's size, and its text's width and lines.
const SIZE: f32 = 192.0;
const WIDTH: f32 = 114.0;
const LINES: usize = 14;
const LINE: f32 = 9.0;
/// `WritableBookItem`'s limits.
const MAX_PAGES: usize = 100;
const MAX_TEXT: usize = 1024;
const MAX_TITLE: usize = 15;
/// More than a server sends.
const MAX_READ: usize = 200;

pub struct Book {
    pages: Vec<Vec<TextSpan>>,
    page: usize,
    way: Way,
    pub leaving: bool,
    /// It was not drawn yet, so the mouse may still turn the player.
    pub new: bool,
}

enum Way {
    Read,
    /// A lectern's menu, whose server turns the pages.
    Lectern {
        menu: i32,
        of: Option<ItemStackData>,
    },
    Write(Box<Writing>),
}

struct Writing {
    /// The inventory slot it is in.
    slot: i32,
    pages: Vec<String>,
    field: MultilineField,
    /// The title being given.
    title: Option<TextFieldState>,
    /// The page the field has.
    loaded: Option<usize>,
}

/// The images drawn here.
pub fn textures() -> impl Iterator<Item = crate::resources::ResourceId> {
    let names = [
        "book",
        "sprites/widget/page_forward",
        "sprites/widget/page_backward",
    ];
    let lit = ["page_forward", "page_backward"];
    let lit = lit.map(|name| format!("sprites/widget/{name}_highlighted"));
    let names = names.map(str::to_owned).into_iter().chain(lit);
    names.filter_map(|name| {
        let path = format!("textures/gui/{name}.png");
        crate::resources::ResourceId::from_parts("minecraft", &path).ok()
    })
}

fn say(key: &str, other: &str) -> String {
    crate::lang::translate(key).unwrap_or(other).to_owned()
}

/// The pages of a signed book, each a text component, or of one being
/// written.
fn pages(stack: &ItemStackData) -> Vec<Vec<TextSpan>> {
    let tag = tag_of(stack).unwrap_or_default();
    let plain = stack.kind == pomme_registry::builtin::ItemKind::WritableBook;
    let pages = tag["pages"].as_array().map_or(&[][..], Vec::as_slice);
    let texts = pages.iter().take(MAX_READ).filter_map(|page| page.as_str());
    texts
        .map(|text| {
            let spans = match plain {
                true => None,
                false => super::ldlib_screen::line_in(text, BLACK),
            };
            let spans = spans.unwrap_or_else(|| vec![TextSpan::new(text.to_owned(), BLACK)]);
            legacy_format_spans(&spans, true)
        })
        .collect()
}

/// A page's lines: `spans` cut where they break, and where they are too wide.
fn lines(spans: &[TextSpan], width: &dyn Fn(&[TextSpan]) -> f32) -> Vec<Vec<TextSpan>> {
    let mut parts = vec![Vec::new()];
    for span in spans {
        for (at, text) in span.text.split('\n').enumerate() {
            if at > 0 {
                parts.push(Vec::new());
            }
            if let Some(last) = parts.last_mut().filter(|_| !text.is_empty()) {
                let mut span = span.clone();
                span.text = text.to_owned();
                last.push(span);
            }
        }
    }
    let wrap = |part: &Vec<TextSpan>| match part.is_empty() {
        true => vec![Vec::new()],
        false => wrap_spans(part, WIDTH, width),
    };
    parts.iter().flat_map(wrap).take(LINES).collect()
}

impl Book {
    pub fn read(stack: &ItemStackData) -> Self {
        Self {
            pages: pages(stack),
            page: 0,
            way: Way::Read,
            leaving: false,
            new: true,
        }
    }

    pub fn on_lectern(menu: i32) -> Self {
        Self {
            pages: Vec::new(),
            page: 0,
            way: Way::Lectern { menu, of: None },
            leaving: false,
            new: true,
        }
    }

    pub fn write(stack: &ItemStackData, slot: i32) -> Self {
        let tag = tag_of(stack).unwrap_or_default();
        let kept = tag["pages"].as_array().map_or(&[][..], Vec::as_slice);
        let kept = kept.iter().filter_map(|page| page.as_str());
        let mut kept: Vec<String> = kept.take(MAX_PAGES).map(str::to_owned).collect();
        if kept.is_empty() {
            kept.push(String::new());
        }
        Self {
            pages: Vec::new(),
            page: 0,
            way: Way::Write(Box::new(Writing {
                slot,
                pages: kept,
                field: MultilineField::new(MAX_TEXT, Some(LINES)),
                title: None,
                loaded: None,
            })),
            leaving: false,
            new: true,
        }
    }

    /// The menu of the lectern it is on.
    pub fn menu(&self) -> Option<i32> {
        match self.way {
            Way::Lectern { menu, .. } => Some(menu),
            _ => None,
        }
    }

    /// What the server has on the lectern.
    pub fn hear(&mut self, stack: Option<&ItemStackData>, page: i16) {
        let Way::Lectern { of, .. } = &mut self.way else {
            return;
        };
        if of.as_ref() != stack {
            *of = stack.cloned();
            self.pages = stack.map(pages).unwrap_or_default();
        }
        self.page = usize::try_from(page).unwrap_or(0);
    }

    pub fn wants_text(&self) -> bool {
        matches!(self.way, Way::Write(_))
    }

    /// False once it is closed.
    pub fn build(&mut self, frame: &mut Frame, actions: &mut Vec<Action>) -> bool {
        if self.leaving {
            if self.menu().is_some() {
                actions.push(Action::CloseMenu);
            }
            return false;
        }
        let x = ((frame.w - SIZE) / 2.0).floor();
        picture(frame, "book", [x, 2.0, SIZE, SIZE], [0.0, 0.0, 0.75, 0.75]);
        let open = match &mut self.way {
            Way::Write(writing) => writing.build(frame, x, &mut self.page, actions),
            _ => self.pages(frame, x, actions),
        };
        // Saved or not, whoever held it goes on.
        open || self.menu().is_some()
    }

    fn pages(&mut self, frame: &mut Frame, x: f32, actions: &mut Vec<Action>) -> bool {
        let count = self.pages.len();
        self.page = self.page.min(count.saturating_sub(1));
        number(frame, x, self.page, count);
        let width_of = frame.spans_width;
        if let Some(page) = self.pages.get(self.page) {
            let lines = lines(page, &|spans| width_of(spans, FONT_SIZE));
            for (at, line) in lines.iter().enumerate() {
                flat(frame, x + 36.0, 32.0 + at as f32 * LINE, line);
            }
        }
        let wheel = frame.pointer.scroll;
        let back = self.page > 0 && (turn(frame, x, false) || wheel > 0.0);
        let on = self.page + 1 < count && (turn(frame, x, true) || wheel < 0.0);
        if back || on {
            match self.menu() {
                Some(menu) => actions.push(press(menu, if back { 1 } else { 2 })),
                None if back => self.page -= 1,
                None => self.page += 1,
            }
            actions.push(Action::Sound("item.book.page_turn"));
        }
        let middle = (frame.w / 2.0).floor();
        let done = say("gui.done", "Done");
        let Some(menu) = self.menu() else {
            return !frame.button([middle - 100.0, 196.0, 200.0, 20.0], &done, true);
        };
        if frame.button([middle - 100.0, 196.0, 98.0, 20.0], &done, true) {
            self.leaving = true;
        }
        let take = say("lectern.take_book", "Take Book");
        if frame.button([middle + 2.0, 196.0, 98.0, 20.0], &take, true) {
            actions.push(press(menu, 3));
            self.leaving = true;
        }
        true
    }
}

fn press(menu: i32, button: i32) -> Action {
    Action::Send(GamePacket::ContainerButtonClick {
        container_id: menu,
        button_id: button,
    })
}

impl Writing {
    /// Whether it stays open.
    fn build(
        &mut self,
        frame: &mut Frame,
        x: f32,
        page: &mut usize,
        actions: &mut Vec<Action>,
    ) -> bool {
        let middle = (frame.w / 2.0).floor();
        let (left, right) = (
            [middle - 100.0, 196.0, 98.0, 20.0],
            [middle + 2.0, 196.0, 98.0, 20.0],
        );
        if self.title.is_some() {
            return self.sign(frame, x, left, right, actions);
        }
        let width_of = frame.spans_width;
        let width = |text: &str| width_of(&[TextSpan::new(text.to_owned(), BLACK)], FONT_SIZE);
        self.field.set_width(WIDTH, &width);
        if self.loaded != Some(*page) {
            self.loaded = Some(*page);
            let text = self.pages.get(*page).map_or("", String::as_str);
            self.field.set_value(text, &width);
        }
        for event in frame.typed {
            self.field.handle(event, &mut SystemClipboard, &width);
        }
        let area = [x + 36.0, 32.0, WIDTH, LINES as f32 * LINE];
        if frame.pointer.clicked && frame.hovers(area) {
            let (px, py) = frame.pointer.at;
            self.field.set_selecting(false);
            self.field
                .seek_cursor_to_point(px - area[0], py - area[1], LINE, &width);
        }
        if let Some(kept) = self.pages.get_mut(*page) {
            self.field.value().clone_into(kept);
        }
        number(frame, x, *page, self.pages.len());
        self.text(frame, area, &width);
        let more = *page + 1 < self.pages.len() || self.pages.len() < MAX_PAGES;
        if *page > 0 && turn(frame, x, false) {
            *page -= 1;
            actions.push(Action::Sound("item.book.page_turn"));
        } else if more && turn(frame, x, true) {
            *page += 1;
            if *page == self.pages.len() {
                self.pages.push(String::new());
            }
            actions.push(Action::Sound("item.book.page_turn"));
        }
        if frame.button(left, &say("book.signButton", "Sign"), true) {
            self.title = Some(TextFieldState::new(MAX_TITLE));
        }
        if frame.button(right, &say("gui.done", "Done"), true) {
            actions.push(self.save(None));
            return false;
        }
        true
    }

    fn text(&self, frame: &mut Frame, [x, y, ..]: [f32; 4], width: &dyn Fn(&str) -> f32) {
        let value = self.field.value();
        let (from, to) = self.field.selection();
        for (at, &(begin, end)) in self.field.lines().iter().enumerate() {
            let y = y + at as f32 * LINE;
            let (from, to) = (from.max(begin), to.min(end));
            if from < to {
                let x = x + width(&value[begin..from]);
                let chosen = [x, y, width(&value[from..to]), LINE];
                frame.rect(chosen, [0.6, 0.7, 1.0, 1.0]);
            }
            let line = [TextSpan::new(value[begin..end].to_owned(), BLACK)];
            flat(frame, x, y, &line);
        }
        if self.field.caret_visible() {
            let line = self.field.line_at_cursor();
            let begin = self.field.lines()[line].0;
            let at = width(&value[begin..self.field.cursor()]);
            frame.rect([x + at, y + line as f32 * LINE - 1.0, 1.0, LINE], BLACK);
        }
    }

    fn sign(
        &mut self,
        frame: &mut Frame,
        x: f32,
        left: [f32; 4],
        right: [f32; 4],
        actions: &mut Vec<Action>,
    ) -> bool {
        let Some(title) = &mut self.title else {
            return true;
        };
        let width_of = frame.spans_width;
        let width = |text: &str| width_of(&[TextSpan::new(text.to_owned(), BLACK)], FONT_SIZE);
        for event in frame.typed {
            title.handle(event, &mut SystemClipboard, WIDTH, &width);
        }
        let value = title.value().trim().to_owned();
        let shown = format!("{}_", title.value());
        let mut centred = |y: f32, text: &str| {
            let at = x + 36.0 + ((WIDTH - width(text)) / 2.0).floor();
            flat(frame, at, y, &[TextSpan::new(text.to_owned(), BLACK)]);
        };
        centred(34.0, &say("book.editTitle", "Enter Book Title:"));
        centred(50.0, &shown);
        let warning = say(
            "book.finalizeWarning",
            "Note! When you sign the book, it will no longer be editable.",
        );
        let warning = [TextSpan::new(warning, BLACK)];
        let warning = lines(&warning, &|spans| width_of(spans, FONT_SIZE));
        for (at, line) in warning.iter().enumerate() {
            flat(frame, x + 36.0, 82.0 + at as f32 * LINE, line);
        }
        let label = say("book.finalizeButton", "Sign and Close");
        if frame.button(left, &label, !value.is_empty()) {
            actions.push(self.save(Some(value)));
            return false;
        }
        if frame.button(right, &say("gui.cancel", "Cancel"), true) {
            self.title = None;
        }
        true
    }

    /// `saveChanges`: empty pages at the end are left out.
    fn save(&mut self, title: Option<String>) -> Action {
        while self.pages.last().is_some_and(String::is_empty) {
            self.pages.pop();
        }
        Action::Send(GamePacket::EditBook {
            slot: self.slot,
            pages: std::mem::take(&mut self.pages),
            title,
        })
    }
}

/// Where the reader is, at the top right.
fn number(frame: &mut Frame, x: f32, page: usize, count: usize) {
    let text = say("book.pageIndicator", "Page %1$s of %2$s");
    let text = text
        .replace("%1$s", &(page + 1).to_string())
        .replace("%2$s", &count.max(1).to_string());
    let span = [TextSpan::new(text, BLACK)];
    let width = (frame.spans_width)(&span, FONT_SIZE);
    flat(frame, x + SIZE - 44.0 - width, 18.0, &span);
}

/// An arrow at the bottom of the page; whether it was pressed.
fn turn(frame: &mut Frame, x: f32, on: bool) -> bool {
    let rect = [x + if on { 116.0 } else { 43.0 }, 159.0, 23.0, 13.0];
    let over = frame.hovers(rect);
    let name = if on { "page_forward" } else { "page_backward" };
    let lit = if over { "_highlighted" } else { "" };
    let name = format!("sprites/widget/{name}{lit}");
    picture(frame, &name, rect, [0.0, 0.0, 1.0, 1.0]);
    over && std::mem::take(&mut frame.pointer.clicked)
}

fn picture(frame: &mut Frame, name: &str, rect: [f32; 4], src_rect: [f32; 4]) {
    let name = format!("minecraft:textures/gui/{name}.png");
    let Some(sprite) = recorded_screen::texture(&name) else {
        return;
    };
    let [x, y, w, h] = rect.map(|edge| edge * frame.gs);
    frame.elements.push(MenuElement::SubImage {
        x,
        y,
        w,
        h,
        sprite,
        src_rect,
        tint: [1.0; 4],
    });
}

/// Text without a shadow, as on paper.
fn flat(frame: &mut Frame, x: f32, y: f32, spans: &[TextSpan]) {
    let plain = |span: &TextSpan| TextSpan {
        shadow_color: Some([0.0; 4]),
        ..span.clone()
    };
    frame.spans(x, y, spans.iter().map(plain).collect());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(spans: &[TextSpan]) -> f32 {
        spans.iter().map(|span| span.text.len() as f32 * 6.0).sum()
    }

    #[test]
    fn a_page_breaks_at_its_own_breaks_and_at_its_width() {
        let page = TextSpan::new("One\n\ntwo words that do not fit".to_owned(), BLACK);
        let lines = lines(&[page], &width);
        assert_eq!(lines[0][0].text, "One");
        assert!(lines[1].is_empty());
        assert!(lines.len() > 3);
        assert!(lines.iter().all(|line| width(line) <= WIDTH));
    }

    #[test]
    fn empty_pages_at_the_end_are_not_kept() {
        let stack = ItemStackData::new(pomme_registry::builtin::ItemKind::WritableBook, 1);
        let mut book = Book::write(&stack, 3);
        let Way::Write(writing) = &mut book.way else {
            panic!("not one to write in");
        };
        writing.pages = vec!["a".into(), String::new(), "b".into(), String::new()];
        let Action::Send(GamePacket::EditBook { pages, slot, .. }) = writing.save(None) else {
            panic!("nothing to send");
        };
        assert_eq!((slot, pages.len()), (3, 3));
    }
}
