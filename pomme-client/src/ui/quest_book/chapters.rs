//! The list of chapters beside the map, `ChapterSidebar`.

use std::collections::{HashMap, HashSet};

use super::data::{BOARD, Book, Chapter};
use crate::ui::common::WHITE;
use crate::ui::mod_screens::Frame;
use crate::ui::quest_board::paint::{self, RULE, hex};
use crate::ui::quest_board::ui;
use crate::ui::text::TextSpan;

/// What the pack's settings give it.
pub const WIDTH: f32 = 138.0;
/// The first row's place, and the room between two.
const START: f32 = 24.0;
const GAP: f32 = 4.0;

#[derive(Default)]
pub struct Sidebar {
    /// Headings whose chapters are hidden.
    folded: HashSet<String>,
    first: usize,
}

struct Row<'a> {
    id: &'a str,
    title: &'a str,
    under: bool,
    /// A heading, which folds.
    heading: bool,
    chapter: Option<&'a Chapter>,
}

/// Headings where their first chapter is; a finished tutorial goes last.
fn rows<'a>(book: &'a Book, folded: &HashSet<String>) -> Vec<Row<'a>> {
    let finished = |chapter: &Chapter| {
        let (done, count) = book.count(&chapter.id);
        chapter.title.contains("Tutorial") && count > 0 && done == count
    };
    let (last, mut order): (Vec<_>, Vec<_>) =
        book.chapters.iter().partition(|chapter| finished(chapter));
    order.extend(last);
    let mut under: HashMap<&str, Vec<&Chapter>> = HashMap::new();
    for chapter in &order {
        if let Some((group, _)) = &chapter.group {
            under.entry(group).or_default().push(chapter);
        }
    }
    let mut rows = Vec::new();
    for chapter in order {
        let Some((group, title)) = &chapter.group else {
            rows.push(Row {
                id: &chapter.id,
                title: &chapter.title,
                under: false,
                heading: false,
                chapter: Some(chapter),
            });
            continue;
        };
        // Later chapters of a group are with its first.
        let Some(chapters) = under.remove(group.as_str()) else {
            continue;
        };
        rows.push(Row {
            id: group,
            title,
            under: false,
            heading: true,
            chapter: None,
        });
        if folded.contains(group) {
            continue;
        }
        rows.extend(chapters.into_iter().map(|chapter| Row {
            id: &chapter.id,
            title: &chapter.title,
            under: true,
            heading: false,
            chapter: Some(chapter),
        }));
    }
    rows
}

/// How much of a heading or a chapter is done, if it has quests.
fn share(book: &Book, row: &Row) -> Option<f32> {
    if row.id == BOARD {
        return None;
    }
    let of_row = book.chapters.iter().filter(|chapter| match row.heading {
        true => chapter.group.as_ref().is_some_and(|(id, _)| id == row.id),
        false => chapter.id == row.id,
    });
    let (done, count) = of_row.fold((0, 0), |(done, count), chapter| {
        let more = book.count(&chapter.id);
        (done + more.0, count + more.1)
    });
    (count > 0).then(|| (100 * done / count) as f32 / 100.0)
}

impl Sidebar {
    /// Draws the list; the chapter that was clicked.
    pub fn build(
        &mut self,
        frame: &mut Frame,
        [x, y, w, h]: [f32; 4],
        book: &Book,
        open: &str,
    ) -> Option<String> {
        paint::line(
            frame,
            (x, y + 6.0),
            w,
            &ui("chapters", "Chapters", &[]),
            1.0,
            false,
        );
        frame.rect([x + w + 5.0, y, 1.0, h], RULE);
        let rows = rows(book, &self.folded);
        let wide = w - 5.0;
        let sized = |frame: &Frame, row: &Row| {
            let icon = row.chapter.is_some_and(|chapter| chapter.icon.is_some());
            let room =
                wide - 8.0 - 20.0 - if icon { 4.0 } else { 0.0 } - if icon { 5.0 } else { 0.0 };
            let words = paint::clear(row.title);
            let lines = crate::ui::chat::wrap_spans(&words, room, &|spans| {
                paint::spans_width(frame, spans)
            });
            let high = (6.0 + 9.0 * lines.len() as f32).max(24.0);
            (icon, lines, high)
        };
        let sizes: Vec<_> = rows.iter().map(|row| sized(frame, row)).collect();
        let room = h - START;
        // The first row from which the rest fits.
        let mut left = room + GAP;
        let fitting = (sizes.iter().rev())
            .take_while(|(_, _, high)| {
                left -= high + GAP;
                left >= 0.0
            })
            .count();
        let most = rows.len() - fitting.max(1).min(rows.len());
        if frame.hovers([x, y, w, h]) && frame.pointer.scroll != 0.0 {
            self.first = match frame.pointer.scroll > 0.0 {
                true => self.first.saturating_sub(1),
                false => self.first + 1,
            };
        }
        self.first = self.first.min(most);
        let (mut top, mut shown, mut clicked) = (y + START, 0, None);
        for (row, (icon, lines, high)) in rows.iter().zip(sizes).skip(self.first) {
            if top + high > y + h && shown > 0 {
                break;
            }
            shown += 1;
            let rect = [x, top, wide, high];
            let marks = Marks {
                chosen: row.id == open,
                folded: self.folded.contains(row.id),
                share: share(book, row),
            };
            draw(frame, rect, row, (icon, lines), marks);
            if frame.clicks(rect) {
                clicked = Some((row.id.to_owned(), row.heading));
            }
            top += high + GAP;
        }
        if most > 0 {
            let thumb = (room * shown as f32 / rows.len() as f32).floor();
            let thumb = thumb.max(10.0).min(room);
            let down = ((room - thumb) * self.first as f32 / most as f32).floor();
            frame.rect([x + w - 2.0, y + START, 2.0, room], hex(0xFF74_7B81));
            frame.rect([x + w - 2.0, y + START + down, 2.0, thumb], WHITE);
        }
        let (id, heading) = clicked?;
        if !heading {
            return Some(id);
        }
        if !self.folded.remove(&id) {
            self.folded.insert(id);
        }
        None
    }

    /// Brings a chapter into sight where its heading is folded.
    pub fn reveal(&mut self, book: &Book, chapter: &str) {
        let mut all = book.chapters.iter();
        let found = all.find(|other| other.id == chapter);
        if let Some((group, _)) = found.and_then(|chapter| chapter.group.as_ref()) {
            self.folded.remove(group);
        }
    }
}

struct Marks {
    chosen: bool,
    folded: bool,
    share: Option<f32>,
}

fn draw(
    frame: &mut Frame,
    rect: [f32; 4],
    row: &Row,
    (icon, lines): (bool, Vec<Vec<TextSpan>>),
    marks: Marks,
) {
    let [x, y, w, h] = rect;
    if frame.hovers(rect) {
        for edge in [
            [x, y, w, 1.0],
            [x, y + h - 1.0, w, 1.0],
            [x, y + 1.0, 1.0, h - 2.0],
            [x + w - 1.0, y + 1.0, 1.0, h - 2.0],
        ] {
            frame.rect(edge, WHITE);
        }
        frame.tooltip(&[(row.title, WHITE)]);
    }
    if marks.chosen {
        frame.rect([x + 2.0, y + 2.0, 2.0, h - 4.0], WHITE);
    } else if row.under {
        frame.rect([x + 2.0, y + 2.0, 1.0, h - 4.0], RULE);
    }
    let middle = y + (h / 2.0).floor();
    if row.heading {
        let left = x + w - 13.0;
        for at in 0..3 {
            let at = at as f32;
            let part = match marks.folded {
                true => [left + at, middle - 3.0 + at, 1.0, 7.0 - 2.0 * at],
                false => [left + at, middle - 1.0 + at, 7.0 - 2.0 * at, 1.0],
            };
            frame.rect(part, WHITE);
        }
    }
    let mut left = x + 8.0;
    let picture = row.chapter.and_then(|chapter| chapter.icon.as_ref());
    if let Some(picture) = picture {
        frame.icon(left, middle - 8.0, 16.0, picture);
    }
    if icon {
        left += 20.0;
    }
    let mut top = y + ((h - 9.0 * lines.len() as f32) / 2.0).floor();
    for line in lines {
        paint::styled(frame, (left, top), line, 1.0);
        top += 9.0;
    }
    if let Some(share) = marks.share {
        let right = x + w - if row.heading { 20.0 } else { 4.0 };
        let long = (right - left).max(0.0);
        frame.rect([left, y + h - 2.0, long, 1.0], RULE);
        frame.rect([left, y + h - 2.0, (long * share).floor(), 1.0], WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(id: &str, group: Option<&str>) -> Chapter {
        Chapter {
            id: id.to_owned(),
            title: id.to_owned(),
            group: group.map(|group| (group.to_owned(), group.to_uppercase())),
            icon: None,
            images: Vec::new(),
        }
    }

    #[test]
    fn chapters_are_listed_under_their_heading() {
        let book = Book {
            chapters: vec![
                chapter("a", None),
                chapter("b", Some("g")),
                chapter("c", None),
                chapter("d", Some("g")),
            ],
            ..Book::default()
        };
        let ids = |folded: &[&str]| -> Vec<String> {
            let folded = folded.iter().map(|id| id.to_string()).collect();
            let rows = rows(&book, &folded).into_iter();
            rows.map(|row| row.id.to_owned()).collect()
        };
        assert_eq!(ids(&[]), ["a", "g", "b", "d", "c"]);
        assert_eq!(ids(&["g"]), ["a", "g", "c"]);
    }
}
