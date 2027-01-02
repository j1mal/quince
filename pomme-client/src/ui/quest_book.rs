//! The quest journal: Waybound's chapters, their quests on a map, a quest's
//! tasks and rewards, and the looking for one. The server decides everything;
//! this shows its journal and sends the clicks.

pub mod chapters;
pub mod data;
pub mod detail;
pub mod find;
pub mod map;
pub mod rewards;
pub mod shapes;
mod tracks;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use self::chapters::Sidebar;
use self::data::Book;
use self::shapes::Outlines;
use super::common::WHITE;
use super::mod_screens::{Action, Frame, Pointer};
use super::quest_board::paint::{self, Face, Sign, hex};
use super::quest_board::{active, t, ui};
use crate::net::waybound::{self, Journal};
use crate::recipe::ItemTags;
use crate::resources::{ResourceId, ResourceManager};

#[derive(Default)]
pub struct QuestBook {
    /// The journal version the rest was read from.
    version: u64,
    book: Book,
    page: Page,
    chapter: String,
    selected: Option<String>,
    narrow: bool,
    sidebar: Sidebar,
    map: map::Map,
    outlines: Outlines,
    detail: detail::Detail,
    rewards: rewards::Rewards,
    find: find::Find,
    /// The first request shown.
    requests: usize,
    picks: rewards::Picks,
    line: ClaimLine,
    /// The party window was asked for.
    pub to_party: bool,
}

/// What is open; the quest's own page is its id.
#[derive(Default, PartialEq, Eq)]
enum Page {
    #[default]
    Map,
    Quest(String),
    Rewards,
    Find,
    Requests,
}

/// The server pays out one claim at a time and turns the others away as
/// `busy`, so they wait here for their turn.
#[derive(Default)]
struct ClaimLine {
    waiting: VecDeque<String>,
    asked: Option<(String, Instant)>,
    /// A turned away claim is not asked again before this.
    rest: Option<Instant>,
}

impl ClaimLine {
    const REST: Duration = Duration::from_millis(300);
    /// How long an answer may take.
    const PATIENCE: Duration = Duration::from_secs(5);

    fn add(&mut self, id: &str) {
        let asked = self.asked.as_ref().is_some_and(|(asked, _)| asked == id);
        if !asked && !self.waiting.iter().any(|other| other == id) {
            self.waiting.push_back(id.to_owned());
        }
    }

    fn answered(&mut self, id: &str, result: &str, now: Instant) {
        if self.asked.take_if(|(asked, _)| asked == id).is_some() && result == "busy" {
            self.waiting.push_front(id.to_owned());
            self.rest = Some(now + Self::REST);
        }
    }

    /// The claim to ask for now.
    fn next(&mut self, now: Instant) -> Option<String> {
        self.asked
            .take_if(|(_, since)| now.duration_since(*since) > Self::PATIENCE);
        if self.asked.is_some() || self.rest.is_some_and(|until| now < until) {
            return None;
        }
        let id = self.waiting.pop_front()?;
        self.asked = Some((id.clone(), now));
        Some(id)
    }
}

/// The journal's window, for a screen of one size.
struct Window {
    rect: [f32; 4],
    controls: f32,
    footer: f32,
    /// The list's top and the map's, and their height.
    top: f32,
    h: f32,
}

impl Window {
    fn new(sw: f32, sh: f32) -> Self {
        let (sw, sh) = (sw.ceil(), sh.ceil());
        let short = sh <= 300.0;
        let side = if sw < 640.0 { 12.0 } else { 24.0 };
        let edge = match sh {
            _ if short => 4.0,
            sh if sh >= 350.0 => 20.0,
            _ => 12.0,
        };
        let (w, h) = ((sw - 2.0 * side).min(1120.0), (sh - 2.0 * edge).min(700.0));
        let (left, top) = (((sw - w) / 2.0).floor(), ((sh - h) / 2.0).floor());
        let (above, below) = if short { (28.0, 28.0) } else { (46.0, 40.0) };
        Self {
            rect: [left, top, w, h],
            controls: top + if short { 5.0 } else { 14.0 },
            footer: top + h - if short { 25.0 } else { 30.0 },
            top: top + above,
            h: (h - above - below).max(1.0),
        }
    }

    /// The map, beside the list where that is shown.
    fn map(&self, list: f32) -> [f32; 4] {
        let [left, _, w, _] = self.rect;
        let list = if list > 0.0 { list + 12.0 } else { 0.0 };
        let wide = (w - 32.0 - list).max(1.0);
        [left + 16.0 + list, self.top, wide, self.h]
    }
}

impl QuestBook {
    /// Reads the journal again after it changed.
    pub fn refresh(&mut self, journal: &Journal, tags: &ItemTags, resources: &dyn ResourceManager) {
        if self.version == journal.version {
            return;
        }
        self.version = journal.version;
        self.book = Book::read(journal, tags);
        // A picture of a mod the pack is without is left out.
        let there = |id: &ResourceId| matches!(resources.get_resource(id), Ok(Some(_)));
        for chapter in &mut self.book.chapters {
            (chapter.images).retain(|image| image.file().is_some_and(|id| there(&id)));
        }
        if !self.book.chapters.iter().any(|c| c.id == self.chapter) {
            let first = self.book.chapters.first();
            let first = first.map(|chapter| chapter.id.clone());
            self.show_chapter(first.unwrap_or_default());
        }
    }

    fn show_chapter(&mut self, id: String) {
        let first = self.book.preferred(&id);
        self.selected = first.map(|quest| quest.id.clone());
        self.chapter = id;
    }

    /// Opens a quest in its chapter.
    fn show(&mut self, id: String) {
        let Some(quest) = self.book.quest(&id) else {
            return;
        };
        let chapter = quest.chapter.clone();
        if chapter != self.chapter {
            self.sidebar.reveal(&self.book, &chapter);
            self.show_chapter(chapter);
        }
        self.selected = Some(id.clone());
        self.detail = detail::Detail::default();
        self.page = Page::Quest(id);
    }

    /// Escape; false when that leaves the journal.
    pub fn back(&mut self) -> bool {
        if self.page == Page::Rewards && self.rewards.open.take().is_some() {
            return true;
        }
        std::mem::take(&mut self.page) != Page::Map
    }

    /// Whether typing goes to it.
    pub fn wants_text(&self) -> bool {
        self.page == Page::Find
    }

    /// Whether the map is there, which is over the world itself.
    pub fn has_map(&self) -> bool {
        matches!(self.page, Page::Map | Page::Quest(_))
    }

    /// Sends the next claim in line.
    fn ask(&mut self, journal: &mut Journal, actions: &mut Vec<Action>) {
        let now = Instant::now();
        for (id, result) in journal.answers.drain(..) {
            self.line.answered(&id, &result, now);
        }
        let Some(id) = self.line.next(now) else {
            return;
        };
        let claim = self.book.claims.iter().find(|claim| claim.id == id);
        let ready =
            claim.and_then(|claim| Some((claim, rewards::choices(&claim.rewards, &self.picks)?)));
        match ready {
            Some((claim, choices)) => {
                let claim = waybound::claim(&claim.id, claim.revision, &choices);
                actions.push(Action::Send(claim));
            }
            // Nothing to ask, so no answer to wait for.
            None => self.line.asked = None,
        }
    }

    /// Claims what a quest has ready, or asks what to take of it.
    fn claim(&mut self, quest: &str) {
        let Some(claim) = self.book.claim_of(quest) else {
            return;
        };
        if rewards::choices(&claim.rewards, &self.picks).is_some() {
            self.line.add(&claim.id);
        } else {
            self.rewards.open = Some(claim.id.clone());
            self.page = Page::Rewards;
        }
    }

    /// False when the journal was left.
    pub fn build(
        &mut self,
        frame: &mut Frame,
        journal: &mut Journal,
        actions: &mut Vec<Action>,
    ) -> bool {
        self.ask(journal, actions);
        if let Page::Quest(id) = &self.page
            && self.book.quest(id).is_none()
        {
            self.page = Page::Map;
        }
        match &self.page {
            Page::Map => return self.journal(frame, journal),
            Page::Quest(id) => {
                let id = id.clone();
                // What lies under the window doesn't hear the mouse.
                let pointer = std::mem::replace(
                    &mut frame.pointer,
                    Pointer {
                        at: (-1000.0, -1000.0),
                        ..Pointer::default()
                    },
                );
                self.journal(frame, journal);
                frame.pointer = pointer;
                self.quest(frame, &id, actions);
            }
            Page::Rewards => {
                let (book, outlines) = (&self.book, &mut self.outlines);
                match self.rewards.build(frame, book, &mut self.picks, outlines) {
                    Some(rewards::Done::Back) => {
                        self.back();
                    }
                    Some(rewards::Done::Claim(ids)) => {
                        ids.iter().for_each(|id| self.line.add(id));
                    }
                    Some(rewards::Done::Quest(id)) => self.show(id),
                    None => {}
                }
            }
            Page::Find => match self.find.build(frame, &self.book, &mut self.outlines) {
                Some(find::Chosen::Back) => self.page = Page::Map,
                Some(find::Chosen::Quest(id)) => self.show(id),
                None => {}
            },
            Page::Requests => {
                if !active::build(frame, &journal.requests, &mut self.requests) {
                    self.page = Page::Map;
                }
            }
        }
        true
    }

    fn quest(&mut self, frame: &mut Frame, id: &str, actions: &mut Vec<Action>) {
        let Some(quest) = self.book.quest(id) else {
            return;
        };
        let outlines = &mut self.outlines;
        match self.detail.build(frame, &self.book, quest, outlines) {
            Some(detail::Done::Back) => self.page = Page::Map,
            Some(detail::Done::Pin(pinned)) => {
                let pin = waybound::pin(&self.book.pack, id, pinned);
                actions.push(Action::Send(pin));
            }
            Some(detail::Done::Check(task)) => {
                let (revision, cycle) = (self.book.revision, quest.cycle);
                let check = waybound::checkmark(id, &task, revision, cycle);
                actions.push(Action::Send(check));
            }
            Some(detail::Done::Claim) => self.claim(id),
            Some(detail::Done::Open(other)) => self.show(other),
            None => {}
        }
    }

    /// The window with the chapters and the map; false when it was left.
    fn journal(&mut self, frame: &mut Frame, journal: &Journal) -> bool {
        let window = Window::new(frame.w, frame.h);
        let list = if self.narrow { 0.0 } else { chapters::WIDTH };
        let area = window.map(list);
        let dark = hex(0xA800_0000);
        around(frame, [0.0, 0.0, frame.w, frame.h], window.rect, |frame| {
            frame.rect([0.0, 0.0, frame.w, frame.h], dark);
        });
        around(frame, window.rect, area, |frame| {
            paint::panel(frame, window.rect);
        });
        let told = match self.book.chapters.iter().find(|c| c.id == self.chapter) {
            Some(chapter) => {
                let selected = self.selected.as_deref();
                self.map.build(frame, area, &self.book, chapter, selected)
            }
            None => {
                let words = t("no_quests", &[]);
                paint::line(
                    frame,
                    (area[0] + 8.0, area[1] + 8.0),
                    area[2] - 16.0,
                    &words,
                    1.0,
                    false,
                );
                map::Told::default()
            }
        };
        if !self.narrow {
            let side = [window.rect[0] + 16.0, window.top, list, window.h];
            if let Some(id) = self.sidebar.build(frame, side, &self.book, &self.chapter) {
                self.show_chapter(id);
            }
        }
        self.header(frame, &window, journal);
        let stays = self.footer(frame, &window);
        // Its edge lies over the buttons'.
        paint::edges(frame, window.rect);
        self.map.tooltip(frame, &self.book);
        if let Some(id) = told.claims {
            self.claim(&id);
        } else if let Some(id) = told.clicked {
            match id.starts_with(data::BOARD) {
                true => {
                    self.selected = Some(id);
                    self.page = Page::Requests;
                }
                false => self.show(id),
            }
        }
        stays
    }

    fn header(&mut self, frame: &mut Frame, window: &Window, journal: &Journal) {
        let [left, _, w, _] = window.rect;
        let y = window.controls;
        let label = match self.narrow {
            true => ui("show_chapters", "Show Chapters", &[]),
            false => ui("hide_chapters", "Hide chapters", &[]),
        };
        let mut sign = |x: f32, label: &str, sign: Sign, enabled: bool| {
            paint::button(frame, [x, y, 20.0, 20.0], label, Face::Sign(sign), enabled)
        };
        self.narrow ^= sign(left + 16.0, &label, Sign::Menu, true);
        let mut x = left + w - 36.0;
        // Waybound's own settings aren't ours to change.
        sign(
            x,
            &ui("open_settings", "Settings", &[]),
            Sign::Settings,
            false,
        );
        x -= 24.0;
        if sign(x, &t("find", &[]), Sign::Find, true) {
            self.find = find::Find::default();
            self.page = Page::Find;
        }
        x -= 24.0;
        let invitations = journal.parties.invitations(Instant::now());
        let count = invitations.to_string();
        let label = match invitations {
            0 => ui("party", "Party", &[]),
            _ => ui("party_invitation_count", "Party (%s)", &[&count]),
        };
        self.to_party = sign(x, &label, Sign::People, true);
        let party = x;
        x -= 24.0;
        let active = journal.requests.active.len();
        let label = match active {
            0 => t("request.tab", &[]),
            _ => t("request.tab_count", &[&active.to_string()]),
        };
        if sign(x, &label, Sign::List, true) {
            self.requests = 0;
            self.page = Page::Requests;
        }
        if invitations > 0 {
            let long = paint::width(frame, &count) + 4.0;
            let badge = [party + 22.0 - long, y - 3.0, long, 10.0];
            frame.rect(badge, hex(0xFFB3_312C));
            paint::line(frame, (badge[0] + 2.0, y - 2.0), long, &count, 1.0, false);
        }
        x -= 27.0;
        Sign::Book.draw(frame, x, y + 4.0, WHITE);
        if frame.hovers([x, y, 12.0, 20.0]) {
            let quests = self.book.quests.iter();
            let quests = quests.filter(|quest| quest.chapter != data::BOARD);
            let (done, all) = quests.fold((0, 0), |(done, all), quest| {
                (done + usize::from(quest.complete), all + 1)
            });
            let words = format!("{}: {done} / {all}", t("completed", &[]));
            frame.tooltip(&[(&words, WHITE)]);
        }
        let heading = ui("quest_journal", "Quest Journal", &[]);
        let room = x - left - 50.0;
        paint::line(frame, (left + 42.0, y + 6.0), room, &heading, 1.0, false);
    }

    fn footer(&mut self, frame: &mut Frame, window: &Window) -> bool {
        let [left, _, w, _] = window.rect;
        let y = window.footer;
        let most = ((w - 32.0) / 4.0).floor();
        let words = ui("fit_chapter", "Centre", &[]);
        let long = paint::button_width(frame, &words, most, false);
        if paint::button(
            frame,
            [left + 16.0, y, long, 20.0],
            &words,
            Face::Fitted,
            true,
        ) {
            self.map.centre(&self.chapter);
        }
        let words = ui("done", "Done", &[]);
        let right = (left + w - 16.0, y);
        let (next, done) = paint::link(frame, right, most, &words, Face::Fitted, true);
        let count = self.book.claims.len();
        let words = ui("rewards", "Rewards", &[]);
        let face = if count > 0 { Face::Gold } else { Face::Fitted };
        let long = paint::button_width(frame, &words, most, false);
        let rect = [next - long, y, long, 20.0];
        if paint::button(frame, rect, &words, face, true) {
            self.rewards = rewards::Rewards::default();
            self.page = Page::Rewards;
        }
        if count > 0 && frame.hovers(rect) {
            frame.tooltip(&[(&format!("{words} ({count})"), WHITE)]);
        }
        !done
    }
}

/// Draws only in what `outer` has beside `inner`.
fn around(frame: &mut Frame, outer: [f32; 4], inner: [f32; 4], draw: impl Fn(&mut Frame)) {
    let [x, y, w, h] = outer;
    let (right, bottom) = (inner[0] + inner[2], inner[1] + inner[3]);
    for part in [
        [x, y, w, inner[1] - y],
        [x, bottom, w, y + h - bottom],
        [x, inner[1], inner[0] - x, inner[3]],
        [right, inner[1], x + w - right, inner[3]],
    ] {
        if part[2] > 0.0 && part[3] > 0.0 {
            frame.clipped(part, &draw);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_wait_their_turn() {
        let mut line = ClaimLine::default();
        let start = Instant::now();
        for id in ["a", "b", "a"] {
            line.add(id);
        }
        assert_eq!(line.next(start).as_deref(), Some("a"));
        assert_eq!(line.next(start), None);
        line.answered("a", "busy", start);
        assert_eq!(line.next(start), None);
        let later = start + ClaimLine::REST;
        assert_eq!(line.next(later).as_deref(), Some("a"));
        line.answered("a", "claimed", later);
        assert_eq!(line.next(later).as_deref(), Some("b"));
        let forgotten = later + ClaimLine::PATIENCE * 2;
        assert_eq!(line.next(forgotten), None);
        line.add("b");
        assert_eq!(line.next(forgotten).as_deref(), Some("b"));
    }

    #[test]
    fn the_window_is_where_the_mod_has_it() {
        let window = Window::new(1280.0 / 3.0, 240.0);
        assert_eq!(window.rect, [12.0, 4.0, 403.0, 232.0]);
        assert_eq!(window.map(chapters::WIDTH), [178.0, 32.0, 221.0, 176.0]);
        assert!(Window::new(20.0, 10.0).h >= 1.0);
    }
}
