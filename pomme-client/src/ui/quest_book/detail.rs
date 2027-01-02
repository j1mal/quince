//! One quest over the map, `QuestDetailScreen`.

use super::data::{Book, Quest, Reward, Task};
use super::map::{missing, owner, requirement};
use super::shapes::{Lit, Outlines, now_of};
use crate::ui::common::WHITE;
use crate::ui::mod_screens::Frame;
use crate::ui::quest_board::paint::{self, Face, GREEN, INK, RULE, Sign, hex};
use crate::ui::quest_board::{t, ui};
use crate::ui::text::TextSpan;

/// The height of a line of text, and of one the journal itself says.
const LINE: f32 = 11.0;
const OWN_LINE: f32 = 14.0;

#[derive(Default)]
pub struct Detail {
    scroll: f32,
}

pub enum Done {
    Back,
    Pin(bool),
    /// Ticks off the task with this id.
    Check(String),
    Claim,
    Open(String),
}

enum Part<'a> {
    Words(Vec<TextSpan>),
    Rule,
    Quest(&'a Quest),
    Task(&'a Task, Vec<Vec<TextSpan>>, bool),
    Reward(&'a Reward, Vec<Vec<TextSpan>>),
}

/// What there is to read, and where.
#[derive(Default)]
struct Parts<'a> {
    parts: Vec<(f32, Part<'a>)>,
    y: f32,
}

impl<'a> Parts<'a> {
    fn words(&mut self, lines: Vec<Vec<TextSpan>>, step: f32) {
        for line in lines {
            self.add(Part::Words(line), step);
        }
    }

    fn add(&mut self, part: Part<'a>, h: f32) {
        self.parts.push((self.y, part));
        self.y += h;
    }
}

fn wrapped(frame: &Frame, text: &str, color: [f32; 4], room: f32) -> Vec<Vec<TextSpan>> {
    let all = text.split('\n').flat_map(|line| {
        let spans = paint::spans(line, color);
        crate::ui::chat::wrap_spans(&spans, room, &|spans| paint::spans_width(frame, spans))
    });
    // What a server wrote may be far longer than anyone reads.
    all.take(2000).collect()
}

/// A tick is all that is missing.
fn last_tick(quest: &Quest) -> Option<&Task> {
    let mut open = quest.tasks.iter().filter(|task| !done(task, quest));
    let task = open.next()?;
    (task.checkmark && open.next().is_none() && quest.unlocked).then_some(task)
}

fn done(task: &Task, quest: &Quest) -> bool {
    quest.complete || task.progress >= task.count
}

fn parts<'a>(
    frame: &Frame,
    book: &'a Book,
    quest: &'a Quest,
    (w, foot): (f32, Option<&str>),
) -> Parts<'a> {
    let mut all = Parts {
        y: 5.0,
        ..Parts::default()
    };
    all.words(wrapped(frame, &owner(quest), INK, w), OWN_LINE);
    all.y += 2.0;
    if !quest.subtitle.trim().is_empty() {
        all.words(wrapped(frame, &quest.subtitle, INK, w), LINE);
        all.y += 4.0;
    }
    if book.claim_of(&quest.id).is_some() {
        all.words(
            wrapped(frame, &t("reward_status.available", &[]), INK, w),
            OWN_LINE,
        );
        all.y += 1.0;
    } else if quest.status == "review" {
        all.words(
            wrapped(frame, &t("reward_status.review", &[]), INK, w),
            OWN_LINE,
        );
        all.y += 1.0;
    } else if quest.complete {
        all.words(wrapped(frame, &t("completed", &[]), INK, w), OWN_LINE);
        all.y += 1.0;
    } else if !quest.unlocked {
        let red = hex(0xFFFF_5555);
        let words = ui("locked_complete_quests", "Locked - Complete Quests", &[]);
        all.words(wrapped(frame, &words, red, w), OWN_LINE);
        all.y += 2.0;
        if quest.needs.quests.len() != 1 {
            all.words(wrapped(frame, &requirement(quest), INK, w), OWN_LINE);
            all.y += 8.0;
        }
        for need in missing(book, quest) {
            all.add(Part::Quest(need), 24.0);
        }
    }
    all.add(Part::Rule, 7.0);
    if !quest.description.trim().is_empty() {
        all.words(wrapped(frame, &quest.description, INK, w), LINE);
        all.y += 7.0;
    }
    for task in &quest.tasks {
        if task.checkmark && task.count == 1 {
            let button = !done(task, quest) && foot != Some(task.id.as_str());
            let lines = wrapped(
                frame,
                &task.label,
                INK,
                w - if button { 90.0 } else { 24.0 },
            );
            let high = (5.0 + OWN_LINE * lines.len() as f32 + 4.0).max(24.0);
            all.add(Part::Task(task, lines, button), high);
        } else {
            let lines = wrapped(frame, &task.label, INK, w - 48.0);
            let high = 25.0 + OWN_LINE * lines.len() as f32 + 6.0;
            all.add(Part::Task(task, lines, false), high);
        }
    }
    all.y += 4.0;
    let title = match quest.rewards.is_empty() {
        true => t("no_rewards", &[]),
        false => t("rewards", &[]),
    };
    all.add(Part::Words(paint::spans(&title, INK)), 15.0);
    for reward in &quest.rewards {
        let lines = wrapped(frame, &reward.label, INK, w - 48.0);
        let high = (12.0 * lines.len() as f32 + 6.0).max(22.0) + 2.0;
        all.add(Part::Reward(reward, lines), high);
    }
    all
}

impl Detail {
    pub fn build(
        &mut self,
        frame: &mut Frame,
        book: &Book,
        quest: &Quest,
        outlines: &mut Outlines,
    ) -> Option<Done> {
        let (sw, sh) = (frame.w.ceil(), frame.h.ceil());
        frame.rect([0.0, 0.0, sw, sh], hex(0x4400_0000));
        let short = sh <= 300.0;
        let edge = if short { 5.0 } else { 12.0 };
        let w = (sw - 24.0).min(510.0);
        let (title_w, text_w) = (w - 96.0, w - 30.0);
        let mut title = crate::ui::chat::wrap_spans(
            &paint::spans(&quest.title, INK),
            (title_w / 2.0).floor(),
            &|spans| paint::spans_width(frame, spans),
        );
        title.truncate(2);
        let block = (22.0 * title.len().saturating_sub(1) as f32 + 18.0).max(32.0);
        let (head, foot) = (edge + 9.0 + block, if short { 28.0 } else { 44.0 });
        let claim = book.claim_of(&quest.id).is_some();
        let tick = last_tick(quest).filter(|_| !claim);
        let parts = parts(
            frame,
            book,
            quest,
            (text_w, tick.map(|task| task.id.as_str())),
        );
        let most = sh - 2.0 * if short { 4.0 } else { 12.0 };
        let h = (head + foot + parts.y.max(54.0)).min(most);
        let (left, top) = (((sw - w) / 2.0).floor(), ((sh - h) / 2.0).floor());
        paint::panel(frame, [left, top, w, h]);
        let (x, right) = (left + 12.0, left + w - 12.0);
        let mut told = None;

        let heading = top + edge + 3.0;
        let tile = (x + 3.0, heading + ((block - 32.0) / 2.0).floor());
        outlines.tile(frame, quest, tile, 32, Lit::default());
        let lines = 22.0 * title.len().saturating_sub(1) as f32 + 18.0;
        let mut y = heading + ((block - lines) / 2.0).floor();
        for line in title {
            paint::styled(frame, (x + 42.0, y), line, 2.0);
            y += 22.0;
        }
        if !quest.chapter.starts_with('@') {
            let pinned = book.pins.contains(&quest.id);
            let rect = [left + w - 32.0, top + edge, 20.0, 20.0];
            let sign = if pinned { Sign::Pinned } else { Sign::Pin };
            if paint::button(frame, rect, &ui("pin", "Pin", &[]), Face::Sign(sign), true) {
                told = Some(Done::Pin(!pinned));
            }
        }
        let inside = [left + 6.0, top + head, w - 12.0, (h - head - foot).max(1.0)];
        paint::rule(frame, [x, inside[1] - 3.0, w - 24.0, 1.0], RULE);
        let under = inside[1] + inside[3] + if short { 2.0 } else { 6.0 };
        paint::rule(frame, [x, under, w - 24.0, 1.0], RULE);

        let long = (parts.y - inside[3]).max(0.0);
        if frame.hovers(inside) {
            self.scroll -= frame.pointer.scroll * 28.0;
        }
        self.scroll = self.scroll.clamp(0.0, long).round();
        let start = inside[1] - self.scroll;
        frame.clipped(inside, |frame| {
            for (y, part) in parts.parts {
                let y = start + y;
                if y > inside[1] + inside[3] {
                    break;
                }
                if let Some(done) = draw(frame, (x, y, text_w), part, quest) {
                    told = Some(done);
                }
            }
        });
        if long > 0.0 {
            let track = [x + text_w + 3.0, inside[1], 2.0, inside[3]];
            let thumb = (track[3] * track[3] / parts.y)
                .floor()
                .max(16.0)
                .min(track[3]);
            let down = ((track[3] - thumb) * self.scroll / long).floor();
            frame.rect(track, RULE);
            frame.rect([track[0], track[1] + down, 2.0, thumb], WHITE);
        }

        let y = top + h - if short { 23.0 } else { 32.0 };
        let most = ((w - 28.0) / 2.0).floor();
        let back = ui("back", "Back", &[]);
        let wide = paint::button_width(frame, &back, most, false);
        if paint::button(frame, [x, y, wide, 20.0], &back, Face::Fitted, true) {
            told = Some(Done::Back);
        }
        if claim {
            let words = ui("claim_quest_now", "Claim", &[]);
            let wide = paint::button_width(frame, &words, most, false);
            if paint::button(
                frame,
                [right - wide, y, wide, 20.0],
                &words,
                Face::Gold,
                true,
            ) {
                told = Some(Done::Claim);
            }
        } else if let Some(task) = tick {
            let words = ui("mark_done", "Mark Done", &[]);
            let wide = paint::button_width(frame, &words, most, false);
            if paint::button(
                frame,
                [right - wide, y, wide, 20.0],
                &words,
                Face::Fitted,
                true,
            ) {
                told = Some(Done::Check(task.id.clone()));
            }
        }
        told
    }
}

fn draw(frame: &mut Frame, (x, y, w): (f32, f32, f32), part: Part, quest: &Quest) -> Option<Done> {
    match part {
        Part::Words(line) => paint::styled(frame, (x, y), line, 1.0),
        Part::Rule => frame.rect([x, y, w, 1.0], RULE),
        Part::Quest(need) => {
            // Its colours would be the button's.
            let plain = paint::spans(&need.title, INK).into_iter();
            let words: String = plain.map(|span| span.text).collect();
            let wide = paint::button_width(frame, &words, w, false);
            if paint::button(frame, [x, y, wide, 20.0], &words, Face::Fitted, true) {
                return Some(Done::Open(need.id.clone()));
            }
        }
        Part::Task(task, lines, button) => {
            return self::task(frame, (x, y, w), task, (lines, button), quest);
        }
        Part::Reward(reward, lines) => {
            let high = (12.0 * lines.len() as f32 + 6.0).max(22.0);
            if let Some(icon) = &reward.icon {
                frame.item(x + 10.0, y + ((high - 16.0) / 2.0).floor(), icon);
            }
            for (at, line) in lines.into_iter().enumerate() {
                paint::styled(frame, (x + 36.0, y + 3.0 + 12.0 * at as f32), line, 1.0);
            }
        }
    }
    None
}

fn task(
    frame: &mut Frame,
    (x, y, w): (f32, f32, f32),
    task: &Task,
    (lines, button): (Vec<Vec<TextSpan>>, bool),
    quest: &Quest,
) -> Option<Done> {
    let finished = done(task, quest);
    let count = lines.len() as f32;
    if task.checkmark && task.count == 1 {
        if finished {
            Sign::Accept.draw(frame, x + 5.0, y + 4.0, GREEN);
        } else {
            outline(frame, [x + 5.0, y + 4.0, 12.0, 12.0]);
        }
        for (at, line) in lines.into_iter().enumerate() {
            paint::styled(frame, (x + 24.0, y + 5.0 + OWN_LINE * at as f32), line, 1.0);
        }
        if button {
            let words = ui("mark_done", "Mark Done", &[]);
            let wide = paint::button_width(frame, &words, 90.0, false);
            let rect = [x + w - wide, y, wide, 20.0];
            if paint::button(frame, rect, &words, Face::Fitted, quest.unlocked) {
                return Some(Done::Check(task.id.clone()));
            }
        }
        return None;
    }
    let high = 25.0 + OWN_LINE * count;
    if let Some(icon) = now_of(&task.icons) {
        frame.item(x + 10.0, y + ((high - 16.0) / 2.0).floor(), icon);
    }
    for (at, line) in lines.into_iter().enumerate() {
        paint::styled(frame, (x + 36.0, y + 3.0 + OWN_LINE * at as f32), line, 1.0);
    }
    let now = if finished {
        task.count
    } else {
        task.progress.clamp(0, task.count)
    };
    let words = format!("{now} / {}", task.count);
    let below = y + 3.0 + OWN_LINE * count;
    paint::line(frame, (x + 36.0, below), w - 48.0, &words, 1.0, false);
    let share = now as f32 / task.count as f32;
    paint::bar(frame, (x + 36.0, y + high - 7.0), w - 48.0, share);
    None
}

fn outline(frame: &mut Frame, rect: [f32; 4]) {
    super::find::outline(frame, rect);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::waybound::Journal;

    #[test]
    fn the_last_tick_has_its_button_below() {
        let value = serde_json::json!({
            "id": "q", "title": "Q", "unlocked": true,
            "objectives": [
                {"id": "a", "type": "waybound:have", "progress": 2,
                 "data": {"item": "minecraft:stone", "count": 2}},
                {"id": "b", "type": "waybound:checkmark", "data": {"count": 1}},
            ],
        });
        let quest = super::super::data::quest(&value, &Default::default());
        assert_eq!(last_tick(&quest).map(|task| task.id.as_str()), Some("b"));
        let locked = Quest {
            unlocked: false,
            ..quest
        };
        assert!(last_tick(&locked).is_none());
        let book = Book::read(&Journal::default(), &Default::default());
        assert!(book.claim_of("q").is_none() && book.chapters.is_empty());
    }
}
