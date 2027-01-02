//! Looking for a quest, `QuestBrowseScreen`.

use super::data::{BOARD, Book, Quest};
use super::shapes::{Lit, Outlines, marks};
use crate::ui::common::WHITE;
use crate::ui::mod_screens::Frame;
use crate::ui::quest_board::paint::{self, Face, INK, RULE};
use crate::ui::quest_board::{t, ui};
use crate::ui::text_edit::TextFieldState;

const MOST_LETTERS: usize = 128;
/// The name of each and its English, which is the server's word too; the
/// first takes any.
const DIFFICULTIES: [(&str, &str); 5] = [
    ("", ""),
    ("difficulty_easy", "Easy"),
    ("difficulty_moderate", "Moderate"),
    ("difficulty_hard", "Hard"),
    ("difficulty_expert", "Expert"),
];
const LENGTHS: [(&str, &str); 4] = [
    ("", ""),
    ("length_short", "Short"),
    ("length_medium", "Medium"),
    ("length_long", "Long"),
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Available,
    Completed,
    Tracked,
    Claimable,
}

impl Filter {
    const ALL: [(Self, &str); 5] = [
        (Self::All, "filter.all"),
        (Self::Available, "filter.available"),
        (Self::Completed, "filter.completed"),
        (Self::Tracked, "filter.tracked"),
        (Self::Claimable, "filter.claimable"),
    ];

    fn takes(self, book: &Book, quest: &Quest) -> bool {
        match self {
            Self::All => true,
            Self::Available => quest.unlocked && !quest.complete,
            Self::Completed => quest.complete,
            Self::Tracked => book.pins.contains(&quest.id),
            Self::Claimable => book.claim_of(&quest.id).is_some(),
        }
    }
}

pub struct Find {
    words: TextFieldState,
    filter: Filter,
    /// Places in [`DIFFICULTIES`] and [`LENGTHS`].
    difficulty: usize,
    length: usize,
    first: usize,
}

impl Default for Find {
    fn default() -> Self {
        Self {
            words: TextFieldState::new(MOST_LETTERS),
            filter: Filter::All,
            difficulty: 0,
            length: 0,
            first: 0,
        }
    }
}

/// What was clicked.
pub enum Chosen {
    Back,
    Quest(String),
}

/// A quest says any of `words` somewhere.
fn says(quest: &Quest, words: &str) -> bool {
    let has = |text: &str| text.to_lowercase().contains(words);
    words.is_empty()
        || has(&quest.title)
        || has(&quest.subtitle)
        || has(&quest.description)
        || quest.tasks.iter().any(|task| has(&task.label))
        || quest.rewards.iter().any(|reward| has(&reward.label))
}

fn state(book: &Book, quest: &Quest) -> String {
    match quest {
        quest if book.claim_of(&quest.id).is_some() => t("reward_status.available", &[]),
        quest if quest.complete => t("completed", &[]),
        quest if quest.unlocked => t("in_progress", &[]),
        _ => t("locked", &[]),
    }
}

impl Find {
    pub fn build(
        &mut self,
        frame: &mut Frame,
        book: &Book,
        outlines: &mut Outlines,
    ) -> Option<Chosen> {
        let (sw, sh) = (frame.w.ceil(), frame.h.ceil());
        let (w, h) = ((sw - 24.0).min(540.0), (sh - 24.0).min(380.0));
        let (left, top) = (((sw - w) / 2.0).floor(), ((sh - h) / 2.0).floor());
        let small = h < 250.0;
        paint::panel(frame, [left, top, w, h]);
        let (x, room) = (left + 14.0, w - 28.0);
        let title_y = top + if small { 8.0 } else { 12.0 };
        let title = t("find_quest", &[]);
        paint::line(frame, (x, title_y), room, &title, 1.0, false);
        let y = top + if small { 25.0 } else { 36.0 };
        let before = self.words.value().to_owned();
        let field = [x, y, room, 20.0];
        crate::ui::waystones::field_of(frame, field, &mut self.words, &title, true);
        if before != self.words.value() {
            self.first = 0;
        }
        let (_, words) = Filter::ALL[self.filter as usize];
        let most = ((w - 36.0) / 3.0).floor();
        let long = paint::button_width(frame, &t(words, &[]), most, false);
        if paint::button(
            frame,
            [x, y + 24.0, long, 20.0],
            &t(words, &[]),
            Face::Fitted,
            true,
        ) {
            let next = (self.filter as usize + 1) % Filter::ALL.len();
            self.filter = Filter::ALL[next].0;
            self.first = 0;
        }
        // Two more to choose from, which narrow by what the quests say of
        // themselves.
        for (at, (words, choices, now)) in [
            ("difficulty", &DIFFICULTIES[..], &mut self.difficulty),
            ("quest_length", &LENGTHS, &mut self.length),
        ]
        .into_iter()
        .enumerate()
        {
            let label = match choices[*now] {
                (_, "") if at == 0 => ui(words, "Difficulty", &[]),
                (_, "") => ui(words, "Length", &[]),
                (key, english) => ui(key, english, &[]),
            };
            let long = paint::button_width(frame, &label, most, false);
            let rect = [x + (at + 1) as f32 * (most + 4.0), y + 24.0, long, 20.0];
            if paint::button(frame, rect, &label, Face::Fitted, true) {
                *now = (*now + 1) % choices.len();
                self.first = 0;
            }
        }
        let (difficulty, length) = (DIFFICULTIES[self.difficulty].1, LENGTHS[self.length].1);
        let advised = |quest: &Quest| {
            let is =
                |own: &str, wanted: &str| wanted.is_empty() || own.eq_ignore_ascii_case(wanted);
            is(&quest.difficulty, difficulty) && is(&quest.length, length)
        };
        let (list, bottom) = (y + 51.0, top + h - 37.0);
        let step = if small { 28.0 } else { 34.0 };
        let shown = (((bottom - list) / step).floor() as usize).max(1);
        let wanted = self.words.value().trim().to_lowercase();
        let found: Vec<&Quest> = (book.quests.iter())
            .filter(|quest| quest.chapter != BOARD)
            .filter(|quest| self.filter.takes(book, quest) && advised(quest))
            .filter(|quest| says(quest, &wanted))
            .collect();
        let most = found.len().saturating_sub(shown);
        if frame.hovers([x, list, room, bottom - list]) && frame.pointer.scroll != 0.0 {
            self.first = match frame.pointer.scroll > 0.0 {
                true => self.first.saturating_sub(1),
                false => self.first + 1,
            };
        }
        self.first = self.first.min(most);
        let mut chosen = None;
        let wide = room - if most > 0 { 9.0 } else { 0.0 };
        for (at, quest) in found.iter().skip(self.first).take(shown).enumerate() {
            let rect = [x, list + at as f32 * step, wide, step - 2.0];
            self.row(frame, rect, book, quest, outlines);
            if frame.clicks(rect) {
                chosen = Some(Chosen::Quest(quest.id.clone()));
            }
        }
        if found.is_empty() {
            let words = t("search_empty", &[]);
            paint::line(frame, (x, list + 6.0), room, &words, 1.0, false);
        }
        if most > 0 {
            let track = [left + w - 19.0, list, 4.0, shown as f32 * step - 2.0];
            let thumb = (track[3] * shown as f32 / found.len() as f32).floor();
            let thumb = thumb.clamp(10.0_f32.min(track[3]), track[3]);
            let down = (track[3] - thumb) * self.first as f32 / most as f32;
            frame.rect(track, RULE);
            frame.rect([track[0], list + down.floor(), 4.0, thumb], WHITE);
        }
        paint::rule(frame, [x, top + h - 36.0, room, 1.0], RULE);
        let back = t("ui.back", &[]);
        let long = paint::button_width(frame, &back, 90.0, false);
        if paint::button(
            frame,
            [x, top + h - 30.0, long, 20.0],
            &back,
            Face::Fitted,
            true,
        ) {
            chosen = Some(Chosen::Back);
        }
        chosen
    }

    fn row(
        &self,
        frame: &mut Frame,
        rect: [f32; 4],
        book: &Book,
        quest: &Quest,
        outlines: &mut Outlines,
    ) {
        let [x, y, w, h] = rect;
        if frame.hovers(rect) {
            outline(frame, rect);
        }
        let side = (h - 4.0).min(20.0);
        let at = (x + 4.0, y + ((h - side) / 2.0).floor());
        outlines.tile(frame, quest, at, side as usize, Lit::default());
        let ready = book.claim_of(&quest.id).is_some();
        let pinned = book.pins.contains(&quest.id);
        marks(frame, quest, at, side as usize, (ready, pinned));
        let (left, room) = (x + side + 11.0, w - side - 16.0);
        let top = y + ((h - 20.0) / 2.0).floor();
        paint::cut(frame, (left, top), room, paint::clear(&quest.title));
        let chapter = book.title_of(&quest.chapter);
        let mut below = paint::clear(chapter);
        below.extend(paint::spans(
            &format!(" \u{b7} {}", state(book, quest)),
            INK,
        ));
        paint::cut(frame, (left, top + 11.0), room, below);
    }
}

/// A white line around what is pointed at.
pub fn outline(frame: &mut Frame, [x, y, w, h]: [f32; 4]) {
    for edge in [
        [x, y, w, 1.0],
        [x, y + h - 1.0, w, 1.0],
        [x, y + 1.0, 1.0, h - 2.0],
        [x + w - 1.0, y + 1.0, 1.0, h - 2.0],
    ] {
        frame.rect(edge, WHITE);
    }
}
