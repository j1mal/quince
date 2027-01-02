//! The rewards that wait, `RewardScreen`.

use std::collections::BTreeMap;

use super::data::{Book, Claim, Quest, Reward};
use super::find::outline;
use super::shapes::{Lit, Outlines};
use crate::ui::mod_screens::Frame;
use crate::ui::quest_board::paint::{self, Face, INK, RULE};
use crate::ui::quest_board::{t, ui};
use crate::ui::text::TextSpan;

/// The option taken of each reward that has a choice, by its id.
pub type Picks = BTreeMap<String, usize>;

#[derive(Default)]
pub struct Rewards {
    /// The claim that is open.
    pub open: Option<String>,
    page: usize,
    scroll: f32,
}

pub enum Done {
    Back,
    Claim(Vec<String>),
    Quest(String),
}

/// The options taken of `rewards` as the server reads them; `None` until each
/// choice has one.
pub fn choices(rewards: &[Reward], picks: &Picks) -> Option<String> {
    let open = rewards.iter().filter(|reward| !reward.choices.is_empty());
    let taken: Option<BTreeMap<&str, usize>> = open
        .map(|reward| Some((reward.id.as_str(), *picks.get(&reward.id)?)))
        .collect();
    serde_json::to_string(&taken?).ok()
}

fn wrapped(frame: &Frame, spans: Vec<TextSpan>, room: f32) -> Vec<Vec<TextSpan>> {
    crate::ui::chat::wrap_spans(&spans, room.max(16.0), &|spans| {
        paint::spans_width(frame, spans)
    })
}

impl Rewards {
    pub fn build(
        &mut self,
        frame: &mut Frame,
        book: &Book,
        picks: &mut Picks,
        outlines: &mut Outlines,
    ) -> Option<Done> {
        let open = self.open.take();
        let claim = open.and_then(|id| book.claims.iter().find(|claim| claim.id == id));
        self.open = claim.map(|claim| claim.id.clone());
        let (sw, sh) = (frame.w.ceil(), frame.h.ceil());
        let several = claim.is_none() && book.claims.len() > 1;
        let w = (sw - 24.0).min(if several { 492.0 } else { 344.0 });
        let most = (sh - 20.0).min(410.0);
        let subtitle = match claim {
            Some(claim) => paint::clear(&claim.title),
            None if book.claims.is_empty() => paint::spans(&t("rewards_empty", &[]), INK),
            None => paint::spans(&t("reward_quests", &[]), INK),
        };
        let mut lines = wrapped(frame, subtitle, w - 64.0);
        lines.truncate(3);
        let head = 45.0 + 11.0 * lines.len() as f32;
        let columns = if several && w >= 432.0 { 2 } else { 1 };
        let room = most - head - 44.0;
        let rows = ((room / ROW).floor() as usize).max(1);
        let pages = book.claims.len().div_ceil(rows * columns).max(1);
        self.page = self.page.min(pages - 1);
        let list = claim.map(|claim| self.lines(frame, claim, w - 72.0));
        let tall = match &list {
            Some(list) => list.iter().map(|line| line.h + GAP).sum::<f32>(),
            None => {
                let here = book.claims.len() - (self.page * rows * columns).min(book.claims.len());
                here.min(rows * columns).div_ceil(columns) as f32 * ROW
            }
        };
        let h = (head + 44.0 + tall.max(24.0)).min(most);
        let (left, top) = (((sw - w) / 2.0).floor(), ((sh - h) / 2.0).floor());
        paint::panel(frame, [left, top, w, h]);
        let (x, right) = (left + 14.0, left + w - 14.0);

        let quest = claim.and_then(|claim| book.quest(&claim.quest));
        match quest {
            Some(quest) => outlines.tile(frame, quest, (x, top + 8.0), 26, Lit::default()),
            None => {
                if let Some(chest) = paint::stack_of("minecraft:chest") {
                    frame.icon(x + 1.0, top + 13.0, 24.0, &chest);
                }
            }
        }
        let title = t("rewards", &[]);
        let title_y = paint::words_y(top + 8.0, 20.0);
        paint::line(frame, (left + 50.0, title_y), w - 64.0, &title, 1.0, false);
        for (at, line) in lines.into_iter().enumerate() {
            paint::styled(
                frame,
                (left + 50.0, top + 32.0 + 11.0 * at as f32),
                line,
                1.0,
            );
        }
        let (start, end) = (top + head, top + h - 38.0);
        paint::rule(frame, [x, start - 5.0, w - 28.0, 1.0], RULE);
        paint::rule(frame, [x, end, w - 28.0, 1.0], RULE);

        let mut told = None;
        if let Some(quest) = quest {
            let words = ui("reward_open", "Open Quest", &[]);
            let most = ((w - 72.0) / 2.0).floor();
            let wide = paint::button_width(frame, &words, most, false);
            let rect = [right - wide, top + 8.0, wide, 20.0];
            if paint::button(frame, rect, &words, Face::Fitted, true) {
                told = Some(Done::Quest(quest.id.clone()));
            }
        } else if pages > 1 {
            self.pages(frame, (right, top + 8.0), pages);
        }
        let area = [x, start, w - 28.0, (end - start).max(1.0)];
        match list {
            Some(list) => self.contents(frame, area, (list, tall), picks),
            None => {
                let wide = ((w - 28.0 - 12.0 * (columns - 1) as f32) / columns as f32).floor();
                let first = self.page * rows * columns;
                let shown = book.claims.iter().skip(first).take(rows * columns);
                let lines = shown.len().div_ceil(columns);
                let high = (ROW * lines as f32 - 3.0).max(0.0);
                // In the middle of the room between the two rules.
                let down = ((end - start + 4.0 - high).max(0.0) / 2.0).floor();
                let start = start - 4.0 + down;
                for (at, claim) in shown.enumerate() {
                    let rect = [
                        x + (at % columns) as f32 * (wide + 12.0),
                        start + (at / columns) as f32 * ROW,
                        wide,
                        ROW - 3.0,
                    ];
                    row(frame, rect, claim, book.quest(&claim.quest), outlines);
                    if at / columns + 1 < lines && !frame.hovers(rect) {
                        frame.rect([rect[0], rect[1] + rect[3], wide, 1.0], RULE);
                    }
                    if frame.clicks(rect) {
                        self.open = Some(claim.id.clone());
                        self.scroll = 0.0;
                    }
                }
            }
        }

        let y = top + h - 32.0;
        let back = ui("back", "Back", &[]);
        let wide = paint::button_width(frame, &back, 90.0, false);
        if paint::button(frame, [x, y, wide, 20.0], &back, Face::Fitted, true) {
            told = Some(Done::Back);
        }
        let ready: Vec<String> = (book.claims.iter())
            .filter(|other| claim.is_none_or(|claim| claim.id == other.id))
            .filter(|claim| choices(&claim.rewards, picks).is_some())
            .map(|claim| claim.id.clone())
            .collect();
        let words = match claim {
            Some(_) => ui("claim", "Claim", &[]),
            None => t("claim_all", &[]),
        };
        let wide = paint::button_width(frame, &words, w - 140.0, false);
        let rect = [right - wide, y, wide, 20.0];
        if paint::button(frame, rect, &words, Face::Fitted, !ready.is_empty()) {
            told = Some(Done::Claim(ready));
        }
        told
    }

    fn pages(&mut self, frame: &mut Frame, (right, y): (f32, f32), pages: usize) {
        let before = [right - 44.0, y, 20.0, 20.0];
        if paint::button(frame, before, "<", Face::Words, self.page > 0) {
            self.page -= 1;
        }
        let after = [right - 20.0, y, 20.0, 20.0];
        if paint::button(frame, after, ">", Face::Words, self.page + 1 < pages) {
            self.page += 1;
        }
        let words = format!("{} / {pages}", self.page + 1);
        let long = paint::width(frame, &words);
        let at = (right - 52.0 - long, paint::words_y(y, 20.0));
        paint::line(frame, at, long + 1.0, &words, 1.0, false);
    }

    /// What one quest gives, line by line.
    fn lines<'a>(&self, frame: &Frame, claim: &'a Claim, room: f32) -> Vec<Line<'a>> {
        let mut all = Vec::new();
        for reward in &claim.rewards {
            let words = wrapped(frame, paint::spans(&reward.label, INK), room);
            all.push(Line {
                h: (OWN_LINE * words.len() as f32 + 16.0).max(30.0),
                reward,
                choice: None,
                words,
            });
            for (at, (label, _)) in reward.choices.iter().enumerate() {
                let words = wrapped(frame, paint::spans(label, INK), room - 12.0);
                all.push(Line {
                    h: 20.0,
                    reward,
                    choice: Some(at),
                    words,
                });
            }
        }
        all
    }

    fn contents(
        &mut self,
        frame: &mut Frame,
        area: [f32; 4],
        (list, tall): (Vec<Line>, f32),
        picks: &mut Picks,
    ) {
        let [x, y, w, h] = area;
        if frame.hovers(area) {
            self.scroll -= frame.pointer.scroll * 28.0;
        }
        self.scroll = self.scroll.clamp(0.0, (tall - h).max(0.0)).round();
        let mut top = y - self.scroll;
        frame.clipped(area, |frame| {
            for line in list {
                let rect = [x, top, w, line.h];
                top += line.h + GAP;
                let middle = rect[1] + ((line.h - 16.0) / 2.0).floor();
                let Some(at) = line.choice else {
                    if let Some(icon) = &line.reward.icon {
                        frame.item(x + 24.0, middle, icon);
                    }
                    for (at, words) in line.words.into_iter().enumerate() {
                        let down = rect[1] + 8.0 + OWN_LINE * at as f32;
                        paint::styled(frame, (x + 48.0, down), words, 1.0);
                    }
                    continue;
                };
                let taken = picks.get(&line.reward.id) == Some(&at);
                let button = [x + 24.0, rect[1], w - 28.0, line.h];
                let look = if taken { Face::Chosen } else { Face::Plain };
                let (label, icon) = &line.reward.choices[at];
                // Room for the picture before the words.
                let clicked = paint::button(frame, button, "", look, true);
                if let Some(icon) = icon {
                    frame.icon(button[0] + 4.0, middle, 16.0, icon);
                }
                let words = (button[0] + 24.0, paint::words_y(button[1], line.h));
                paint::line(frame, words, button[2] - 30.0, label, 1.0, true);
                if clicked {
                    picks.insert(line.reward.id.clone(), at);
                }
            }
        });
    }
}

/// From one row to the next, and between what one quest gives.
const ROW: f32 = 38.0;
const GAP: f32 = 4.0;
const OWN_LINE: f32 = 14.0;

struct Line<'a> {
    h: f32,
    reward: &'a Reward,
    /// One of its options.
    choice: Option<usize>,
    words: Vec<Vec<TextSpan>>,
}

fn row(
    frame: &mut Frame,
    rect: [f32; 4],
    claim: &Claim,
    quest: Option<&Quest>,
    outlines: &mut Outlines,
) {
    let [x, y, w, h] = rect;
    if frame.hovers(rect) {
        outline(frame, rect);
    }
    if let Some(quest) = quest {
        outlines.tile(frame, quest, (x + 3.0, y + 5.0), 24, Lit::default());
    }
    paint::cut(
        frame,
        (x + 35.0, y + 5.0),
        w - 52.0,
        paint::clear(&claim.title),
    );
    if let Some(first) = claim.rewards.first() {
        if let Some(icon) = &first.icon {
            frame.icon(x + 35.0, y + 18.0, 12.0, icon);
        }
        let others = match claim.rewards.len() {
            1 => String::new(),
            count => format!("+{}", count - 1),
        };
        let long = paint::width(frame, &others);
        let at = (x + 50.0, y + 20.0);
        paint::cut(frame, at, w - 70.0 - long, paint::spans(&first.label, INK));
        let at = (x + w - 16.0 - long, y + 20.0);
        paint::line(frame, at, long + 1.0, &others, 1.0, false);
    }
    let middle = y + (h / 2.0).floor();
    for at in 0..4 {
        let at = at as f32;
        let left = x + w - 9.0 + at;
        frame.rect([left, middle - 3.0 + at, 1.0, 1.0], INK);
        frame.rect([left, middle + 3.0 - at, 1.0, 1.0], INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_waits_for_the_player() {
        let reward = |id: &str, options: usize| Reward {
            id: id.to_owned(),
            label: String::new(),
            icon: None,
            choices: vec![(String::new(), None); options],
        };
        let rewards = [reward("a", 0), reward("b", 2)];
        let mut picks = Picks::new();
        assert_eq!(choices(&rewards[..1], &picks).as_deref(), Some("{}"));
        assert_eq!(choices(&rewards, &picks), None);
        picks.insert("b".to_owned(), 1);
        assert_eq!(choices(&rewards, &picks).as_deref(), Some(r#"{"b":1}"#));
    }
}
