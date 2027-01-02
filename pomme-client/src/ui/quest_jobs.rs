//! Waybound's community window: the jobs players post for each other, one of
//! them, and posting one. Laid out as the mod's `CommunityScreen`; the server
//! decides everything.

use std::time::{Duration, Instant};

use pomme_item::ItemStackData;
use uuid::Uuid;

use super::common::WHITE;
use super::mod_screens::{Action, Frame};
use super::quest_board::paint::{
    self, Face, INK, RULE, Sign, button, button_width, colored, line, link, panel, rule, width,
};
use super::quest_board::t;
use super::quest_pick::{Picked, Picker};
use super::text_edit::TextFieldState;
use crate::net::waybound::jobs::{Goods, Job, Jobs};
use crate::net::waybound::request_action;
use crate::recipe_table::{item_named, old_name};

const EDGE: f32 = 12.0;
const ROW: f32 = 25.0;
/// A guess: the mod picks muted words by the panel's colour.
const MUTED: [f32; 4] = INK;
/// `BoardLayout.Actions.guard`.
const PAUSE: Duration = Duration::from_millis(400);
/// How long an answer may take: 50 ticks.
const PATIENCE: Duration = Duration::from_millis(2500);
const MAX_ID: usize = 68;
const MAX_COUNT: i64 = 64;
const TICKS: f32 = 20.0;

/// The lines of the form, in order; `Audience` is a button.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Wanted,
    Amount,
    Reward,
    Pay,
    Audience,
}

const LINES: [Line; 5] = [
    Line::Wanted,
    Line::Amount,
    Line::Reward,
    Line::Pay,
    Line::Audience,
];

impl Line {
    fn label(self) -> String {
        let key = match self {
            Self::Wanted => "job.wanted",
            Self::Amount => "job.amount",
            Self::Reward => "job.reward",
            Self::Pay => "job.pay",
            Self::Audience => "job.audience",
        };
        t(key, &[])
    }

    /// It names an item, which can be picked.
    fn picks(self) -> bool {
        matches!(self, Self::Wanted | Self::Reward)
    }
}

/// What is being posted.
struct Form {
    /// Wanted, amount, reward and pay.
    fields: [TextFieldState; 4],
    /// The one that has the keyboard.
    focus: Option<usize>,
    guild: bool,
}

impl Form {
    fn new() -> Self {
        let mut fields = [MAX_ID, 2, MAX_ID, 2].map(TextFieldState::new);
        for at in [1, 3] {
            set(&mut fields[at], "1");
        }
        Self {
            fields,
            focus: None,
            guild: false,
        }
    }

    fn is_valid(&self) -> bool {
        let [wanted, amount, reward, pay] = self.fields.each_ref().map(TextFieldState::value);
        valid(wanted, amount) && valid(reward, pay)
    }

    /// What `job_post` takes.
    fn words(&self) -> String {
        let fields = self.fields.each_ref().map(TextFieldState::value);
        let who = if self.guild { "guild" } else { "all" };
        format!("{},{who}", fields.join(","))
    }
}

fn set(field: &mut TextFieldState, value: &str) {
    field.set_value(value, f32::INFINITY, &|_| 0.0);
}

/// An item there is, and how many of it.
fn valid(item: &str, count: &str) -> bool {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_./-".contains(c);
    let named = item.split_once(':').is_some_and(|(space, path)| {
        let space_fits = |c: char| plain(c) && c != '/';
        !space.is_empty()
            && !path.is_empty()
            && space.chars().all(space_fits)
            && path.chars().all(plain)
    });
    let counted = !count.starts_with('0') && count.chars().all(|c| c.is_ascii_digit());
    let fits = counted && (count.parse()).is_ok_and(|count: i64| (1..=MAX_COUNT).contains(&count));
    named && fits && item.len() <= MAX_ID && item_named(item).is_some()
}

fn stack(goods: &Goods) -> Option<ItemStackData> {
    item_named(&goods.item).map(|kind| ItemStackData::new(kind, 1))
}

fn goods(goods: &Goods) -> String {
    let name = match item_named(&goods.item) {
        Some(kind) => crate::lang::item_display_name(kind),
        None => goods.item.clone(),
    };
    format!("{} × {name}", goods.count)
}

/// What is shown besides the list.
enum View {
    List,
    Post,
    /// The job as it was last seen, and whether cancelling it is asked about.
    Job(Box<Job>, bool),
}

pub struct Window {
    data: Jobs,
    seen: Instant,
    view: View,
    form: Form,
    picker: Option<Picker>,
    /// What was picked before, the last first.
    recent: Vec<String>,
    /// The line over the footer.
    status: String,
    /// What to say if the server agrees to the last action.
    success: String,
    /// An action was sent and not answered.
    pending: Option<Instant>,
    /// Clicks that matter wait for this.
    guard: Option<Instant>,
    page: usize,
    asked: bool,
    /// One step back is asked for.
    back: bool,
    leaving: bool,
}

/// What an answer does to the window.
#[derive(Debug, PartialEq)]
pub enum Told {
    Nothing,
    /// The visit ended.
    Over,
}

/// The window's place and its rows.
#[derive(Debug, PartialEq)]
struct Layout {
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    rows: usize,
}

impl Layout {
    fn new(sw: f32, sh: f32) -> Self {
        let (sw, sh) = (sw.ceil(), sh.ceil());
        let (w, h) = ((sw - 24.0).min(472.0), (sh - 24.0).min(304.0));
        Self {
            left: ((sw - w) / 2.0).floor(),
            top: ((sh - h) / 2.0).floor(),
            w,
            h,
            rows: ((h - 104.0) / ROW).floor().max(1.0) as usize,
        }
    }

    fn right(&self) -> f32 {
        self.left + self.w - EDGE
    }

    fn wide(&self) -> f32 {
        self.w - 2.0 * EDGE
    }

    fn row(&self, at: usize) -> f32 {
        self.top + 40.0 + ROW * at as f32
    }

    /// Where a control starts beside labels as long as `label`.
    fn control(&self, label: f32) -> f32 {
        self.left + EDGE + (self.wide() / 2.0).floor().min(label + 8.0)
    }
}

/// `BoardLayout.showJobResult`.
fn worth_saying(result: &str, listed: bool, enabled: bool) -> bool {
    match result {
        "" | "ok" => false,
        "disabled" if listed && !enabled => false,
        "review" if !listed => false,
        _ => true,
    }
}

fn kind(job: &Job) -> &'static str {
    match job {
        job if job.claim && job.refund => "refund",
        job if job.claim => "inbox",
        job if job.owner => "mine",
        job if job.worker => "accepted",
        job if job.guild => "guild",
        _ => "public",
    }
}

/// A row of the list: its label, its button's words, which goods it pictures
/// and its tooltip.
fn row(job: &Job) -> (String, String, &Goods, String) {
    // What lies ready for the player is what they worked for or paid.
    let paid = job.claim && (!job.owner || job.refund);
    let words = match job.claim {
        true if paid => goods(&job.reward),
        true => goods(&job.wanted),
        false => format!("{}  →  {}", goods(&job.wanted), goods(&job.reward)),
    };
    let state = if job.pending {
        t("job.pending", &[])
    } else if job.assigned && job.owner && !job.worker_name.is_empty() {
        t("job.assigned", &[&job.worker_name])
    } else {
        t(&format!("job.{}", kind(job)), &[])
    };
    let label = if job.owner || job.claim || job.pending {
        state.clone()
    } else if job.guild {
        format!("{} · {}", job.name, t("job.guild", &[]))
    } else if job.worker {
        format!("{} · {}", job.name, t("job.accepted", &[]))
    } else {
        job.name.clone()
    };
    let help = format!("{} · {state} · {words}", job.name);
    let picture = if paid { &job.reward } else { &job.wanted };
    (label, words, picture, help)
}

/// `BoardLayout.gameHours`: a started hour counts.
fn hours(ticks: i64) -> i64 {
    (ticks.max(0) + 999) / 1000
}

impl Window {
    /// `session` names the visit to the board.
    pub fn new(session: Uuid) -> Self {
        Self {
            data: Jobs {
                session,
                ..Default::default()
            },
            seen: Instant::now(),
            view: View::List,
            form: Form::new(),
            picker: None,
            recent: Vec::new(),
            status: String::new(),
            success: String::new(),
            pending: None,
            guard: None,
            page: 0,
            asked: false,
            back: false,
            leaving: false,
        }
    }

    pub fn session(&self) -> Uuid {
        self.data.session
    }

    pub fn wants_text(&self) -> bool {
        self.picker.is_some() || matches!(self.view, View::Post) && self.form.focus.is_some()
    }

    /// Whether the picker lies on top, which leaves the world as it is.
    pub fn picks(&self) -> bool {
        self.picker.is_some()
    }

    /// The items the player carries, for the picker.
    pub fn see(&mut self, carried: impl FnOnce() -> Vec<ItemStackData>) {
        if let Some(picker) = &mut self.picker {
            picker.carried = carried();
        }
    }

    /// `CommunityScreen.receive`.
    pub fn hear(&mut self, data: Jobs) -> Told {
        if data.of != self.data.session {
            return Told::Nothing;
        }
        if data.closed {
            return Told::Over;
        }
        let (live, result) = (data.live, data.result.clone());
        let accepted = data.accepted.clone();
        self.data = data;
        self.seen = Instant::now();
        if live {
            self.follow();
            return Told::Nothing;
        }
        self.pending = None;
        self.page = 0;
        let now = Some(self.seen + PAUSE);
        // What was typed is kept for another try.
        let again = ["missing", "invalid", "limit", "denied"].contains(&&*result);
        if matches!(self.view, View::Post) && self.data.enabled && again {
            self.status = t(&format!("job.{result}"), &[]);
            self.guard = now;
            return Told::Nothing;
        }
        self.show(View::List);
        self.picker = None;
        self.form = Form::new();
        let success = std::mem::take(&mut self.success);
        if result == "ok" && !success.is_empty() {
            self.status = success;
        } else if worth_saying(&result, self.data.jobs.is_some(), self.data.enabled) {
            self.status = t(&format!("job.{result}"), &[]);
        }
        if let Some(accepted) = accepted {
            self.guard = now;
            if let Some(job) = self.data.find(&accepted).cloned() {
                self.status = t("job.accepted_help", &[&goods(&job.wanted)]);
                self.view = View::Job(Box::new(job), false);
            }
        }
        Told::Nothing
    }

    /// Shows the same job after a change.
    fn follow(&mut self) {
        let View::Job(job, asking) = &mut self.view else {
            return;
        };
        match self.data.find(&job.reference) {
            Some(new) if !*asking || new.reference == job.reference => **job = new.clone(),
            _ => {
                self.show(View::List);
                self.status = t("job.changed", &[]);
            }
        }
    }

    fn show(&mut self, view: View) {
        self.view = view;
        self.page = 0;
        self.status.clear();
    }

    /// Escape: one step back.
    pub fn back(&mut self) {
        self.back = true;
    }

    fn step_back(&mut self, actions: &mut Vec<Action>) {
        if self.picker.take().is_some() {
            return;
        }
        if self.pending.is_some() || self.data.jobs.is_none() {
            self.leaving = true;
            return;
        }
        match &mut self.view {
            View::Job(_, asking) if *asking => {
                *asking = false;
                self.status.clear();
            }
            View::List => self.send("job_back", "", actions),
            _ => self.show(View::List),
        }
    }

    fn send(&mut self, operation: &str, what: &str, actions: &mut Vec<Action>) {
        if self.pending.is_some() {
            return;
        }
        self.success = self.promise(operation);
        self.pending = Some(Instant::now());
        actions.push(Action::Send(request_action(
            self.data.session,
            operation,
            what,
        )));
    }

    /// What to say once the server has done it.
    fn promise(&self, operation: &str) -> String {
        let View::Job(job, _) = &self.view else {
            return String::new();
        };
        match operation {
            "job_collect" => {
                let what = match job.owner && !job.refund {
                    true => &job.wanted,
                    false => &job.reward,
                };
                t("job.collected", &[&goods(what)])
            }
            "job_cancel" if job.assigned && !job.pending => t("job.requested", &[]),
            "job_cancel" if job.owner => t("job.cancelled_owner", &[]),
            "job_cancel" | "job_end" => t("job.cancelled", &[]),
            _ => String::new(),
        }
    }

    fn ready(&self) -> bool {
        self.guard.is_none_or(|until| Instant::now() >= until)
    }

    /// Does something to the job that is shown.
    fn submit(&mut self, operation: &str, actions: &mut Vec<Action>) {
        if let View::Job(job, _) = &self.view
            && self.ready()
        {
            let reference = job.reference.clone();
            self.send(operation, &reference, actions);
        }
    }

    fn post(&mut self, actions: &mut Vec<Action>) {
        if self.pending.is_some() || !self.ready() {
            return;
        }
        if self.form.is_valid() {
            self.send("job_post", &self.form.words(), actions);
        } else {
            self.status = t("job.invalid", &[]);
        }
    }

    /// False once it is left for the game.
    pub fn build(&mut self, frame: &mut Frame, actions: &mut Vec<Action>) -> bool {
        if std::mem::take(&mut self.back) {
            self.step_back(actions);
        }
        if self.leaving {
            return false;
        }
        if !self.asked {
            self.asked = true;
            self.send("job_list", "0", actions);
        }
        if self.pending.is_some_and(|since| since.elapsed() > PATIENCE) {
            self.pending = None;
            self.status = t("job.reopen", &[]);
        }
        if let Some(picker) = &mut self.picker {
            match picker.build(frame, &self.recent) {
                Picked::Nothing => {}
                Picked::Left => self.picker = None,
                Picked::Item(name) => self.picked(name),
            }
            return true;
        }
        let layout = Layout::new(frame.w, frame.h);
        panel(frame, [layout.left, layout.top, layout.w, layout.h]);
        let pages = match &self.view {
            View::List => self.list(frame, &layout),
            View::Post => self.form(frame, &layout),
            View::Job(job, asking) => {
                let (job, asking) = (job.clone(), *asking);
                self.job(frame, &layout, &job, asking);
                1
            }
        };
        self.header(frame, &layout, pages, actions);
        self.footer(frame, &layout, actions);
        !self.leaving
    }

    fn picked(&mut self, name: String) {
        self.recent.retain(|other| *other != name);
        self.recent.insert(0, name.clone());
        self.recent.truncate(64);
        let field = match self.picker.take() {
            Some(picker) if picker.reward => 2,
            _ => 0,
        };
        let name = old_name(&name);
        set(&mut self.form.fields[field], &name);
    }

    /// The jobs on this page; how many pages they take.
    fn list(&mut self, frame: &mut Frame, layout: &Layout) -> usize {
        let Some(jobs) = &self.data.jobs else {
            let words = match self.data.result == "review" {
                true => t("job.review", &[]),
                false => t("job.loading", &[]),
            };
            note(frame, layout, 0, &words);
            return 1;
        };
        if jobs.is_empty() {
            note(frame, layout, 0, &t("job.empty", &[]));
        }
        let pages = jobs.len().div_ceil(layout.rows).max(1);
        self.page = self.page.min(pages - 1);
        let rows: Vec<_> = jobs.iter().map(row).collect();
        let long = rows.iter().map(|(label, ..)| width(frame, label));
        let x = layout.control(long.fold(0.0, f32::max));
        let mut opened = None;
        let shown = rows.iter().enumerate().skip(self.page * layout.rows);
        for (at, (label, words, picture, help)) in shown.take(layout.rows) {
            let y = layout.row(at % layout.rows);
            let start = layout.left + EDGE;
            line(frame, (start, y + 6.0), x - start - 4.0, label, 1.0, false);
            let long = button_width(frame, words, layout.right() - x, true);
            let rect = [x, y, long, 20.0];
            // An item we don't know leaves its place empty.
            if button(frame, rect, words, Face::Item(""), true) {
                opened = Some(jobs[at].clone());
            }
            if let Some(stack) = stack(picture) {
                frame.icon(x + 6.0, y + 2.0, 16.0, &stack);
            }
            if frame.hovers(rect) {
                frame.tooltip(&[(help, WHITE)]);
            }
        }
        if let Some(job) = opened {
            self.show(View::Job(Box::new(job), false));
        }
        pages
    }

    fn job(&mut self, frame: &mut Frame, layout: &Layout, job: &Job, asking: bool) {
        // What for what.
        let y = layout.row(0) + 2.0;
        let half = ((layout.w - 44.0) / 2.0).floor();
        let mut x = layout.left + EDGE;
        for (at, side) in [&job.wanted, &job.reward].into_iter().enumerate() {
            if let Some(stack) = stack(side) {
                frame.icon(x, y, 16.0, &stack);
            }
            let words = goods(side);
            line(frame, (x + 20.0, y + 4.0), half - 20.0, &words, 1.0, false);
            if at == 0 {
                let place = (x + half + 6.0, y + 4.0);
                colored(frame, place, 14.0, "→", (MUTED, 1.0, false));
            }
            x += half + 20.0;
        }
        let audience = if job.guild { "job.guild" } else { "job.public" };
        let mut who = format!("{} · {}", job.name, t(audience, &[]));
        if !job.worker_name.is_empty() {
            who += &format!(" · {}", t("job.assigned", &[&job.worker_name]));
        }
        note(frame, layout, 1, &who);
        if job.claim {
            let key = if job.refund {
                "job.refund"
            } else {
                "job.inbox"
            };
            self.status = t(key, &[]);
            return;
        }
        let gone = (self.seen.elapsed().as_secs_f32() * TICKS) as i64;
        let hours = hours(job.left - gone);
        let (days, rest) = ((hours / 24).to_string(), (hours % 24).to_string());
        let words = t("job.game_time", &[&days, &rest]);
        if layout.rows > 2 {
            let at = (layout.left + EDGE, layout.row(2) + 6.0);
            line(frame, at, layout.wide(), &words, 1.0, false);
        }
        if job.pending && !job.cancel {
            self.status = t("job.waiting", &[]);
        }
        if job.moderate {
            self.status = t("job.admin", &[]);
        }
        if asking {
            self.status = match job.assigned && !job.pending && !job.moderate {
                true => t("job.confirm_ask", &[]),
                false => t("job.confirm_refund", &[&goods(&job.reward)]),
            };
        }
    }

    /// The form for a new job; how many pages it takes.
    fn form(&mut self, frame: &mut Frame, layout: &Layout) -> usize {
        let lines = if self.data.member {
            &LINES[..]
        } else {
            &LINES[..4]
        };
        let pages = lines.len().div_ceil(layout.rows);
        self.page = self.page.min(pages - 1);
        let long = lines.iter().map(|line| width(frame, &line.label()));
        let x = layout.control(long.fold(0.0, f32::max));
        let start = layout.left + EDGE;
        let clicked = frame.pointer.clicked;
        let mut focus = None;
        let first = self.page * layout.rows;
        for (at, field) in lines.iter().enumerate().skip(first).take(layout.rows) {
            let y = layout.row(at - first);
            let label = field.label();
            line(frame, (start, y + 6.0), x - start - 4.0, &label, 1.0, false);
            let mut room = layout.right() - x;
            if *field == Line::Audience {
                let key = match self.form.guild {
                    true => "job.guild",
                    false => "job.public",
                };
                let words = t(key, &[]);
                let long = button_width(frame, &words, room, false);
                if button(frame, [x, y, long, 20.0], &words, Face::Plain, true) {
                    self.form.guild = !self.form.guild;
                    self.status.clear();
                }
                continue;
            }
            if field.picks() {
                room = (room - 24.0).max(12.0);
                let pick = [x + room + 4.0, y, 20.0, 20.0];
                let look = Face::Sign(Sign::Edit);
                if button(frame, pick, &t("job.pick", &[]), look, true) {
                    let reward = *field == Line::Reward;
                    self.picker = Some(Picker::new(reward));
                }
            }
            let rect = [x, y, room, 20.0];
            if frame.clicks(rect) {
                focus = Some(at);
            }
            let has = self.form.focus == Some(at);
            let before = self.form.fields[at].value().len();
            super::waystones::field_of(frame, rect, &mut self.form.fields[at], "", has);
            if has && self.form.fields[at].value().len() != before {
                self.status.clear();
            }
            if frame.hovers(rect) {
                let key = match field.picks() {
                    true => "job.pick",
                    false => "job.quantity",
                };
                frame.tooltip(&[(&t(key, &[]), WHITE)]);
            }
        }
        if clicked {
            self.form.focus = focus;
        }
        pages
    }

    fn can_turn(&self, step: i64, pages: usize) -> bool {
        let list = matches!(self.view, View::List);
        let (here, server) = (self.page as i64 + step, self.data.page);
        if here < 0 {
            return list && server > 0;
        }
        here < pages as i64 || list && self.data.more
    }

    fn turn(&mut self, step: i64, pages: usize, actions: &mut Vec<Action>) {
        if self.pending.is_some() || !self.can_turn(step, pages) {
            return;
        }
        match usize::try_from(self.page as i64 + step) {
            Ok(page) if page < pages => {
                self.page = page;
                self.form.focus = None;
            }
            _ => {
                let page = (self.data.page + step).to_string();
                self.send("job_list", &page, actions);
            }
        }
    }

    fn header(
        &mut self,
        frame: &mut Frame,
        layout: &Layout,
        pages: usize,
        actions: &mut Vec<Action>,
    ) {
        let (left, top) = (layout.left, layout.top);
        let list = matches!(self.view, View::List);
        let before = self.can_turn(-1, pages);
        let after = self.can_turn(1, pages);
        let paged = before || after;
        let mut right = layout.right();
        if list && self.data.jobs.is_some() {
            let taken = if paged { 98.0 } else { 0.0 };
            let most = (layout.w - 24.0 - 82.0 - 6.0 - taken).clamp(32.0, 104.0);
            let (at, label) = ((right, top + 6.0), t("job.refresh", &[]));
            let (next, clicked) = link(frame, at, most, &label, Face::Plain, true);
            right = next - 2.0;
            if clicked {
                let page = self.data.page.to_string();
                self.send("job_list", &page, actions);
            }
        }
        if paged {
            let (x, y) = (right - 92.0, top + 6.0);
            let look = Face::Sign(Sign::Earlier);
            let mut turn = 0;
            if button(frame, [x, y, 20.0, 20.0], &t("job.prev", &[]), look, before) {
                turn = -1;
            }
            let look = Face::Sign(Sign::Later);
            let next = [right - 20.0, y, 20.0, 20.0];
            if button(frame, next, &t("job.next", &[]), look, after) {
                turn = 1;
            }
            let area = [left, top, layout.w, layout.h];
            if frame.pointer.scroll != 0.0 && frame.hovers(area) {
                turn = if frame.pointer.scroll > 0.0 { -1 } else { 1 };
            }
            let whole = if list { self.data.page } else { 0 } * pages as i64;
            let more = if list && self.data.more { "+" } else { "" };
            let here = whole + self.page as i64 + 1;
            let words = format!("{here}/{}{more}", whole + pages as i64);
            let at = right - 46.0 - (width(frame, &words) / 2.0).floor();
            line(frame, (at, top + 12.0), 48.0, &words, 1.0, false);
            if turn != 0 {
                self.turn(turn, pages, actions);
            }
        }
        let taken = layout.right() - right + if paged { 98.0 } else { 0.0 };
        paint::item(frame, left + EDGE, top + 7.0, "minecraft:writable_book");
        let room = layout.wide() - taken - 24.0;
        let title = t("job.title", &[]);
        line(
            frame,
            (left + EDGE + 24.0, top + 11.0),
            room,
            &title,
            1.0,
            false,
        );
        let wide = layout.wide();
        rule(frame, [left + EDGE, top + 30.0, wide, 1.0], RULE);
        rule(frame, [left + EDGE, top + layout.h - 38.0, wide, 1.0], RULE);
    }

    fn footer(&mut self, frame: &mut Frame, layout: &Layout, actions: &mut Vec<Action>) {
        let (left, y) = (layout.left + EDGE, layout.top + layout.h - 32.0);
        self.words(frame, layout);
        let look = Face::Sign(Sign::Back);
        if button(frame, [left, y, 20.0, 20.0], &t("ui.back", &[]), look, true) {
            self.back();
            return;
        }
        let most = ((layout.w - 24.0 - 24.0 - 4.0) / 2.0).floor().max(20.0);
        let mut right = layout.right();
        // One of the buttons at the right, beside those before it.
        let mut press = |frame: &mut Frame, label: &str| {
            let most = most.min(right - left - 24.0);
            // Its plain buttons have no sign, unlike those of one job.
            let look = match label {
                "job.deposit" | "job.post" => Face::Plain,
                "job.accept" => Face::Sign(Sign::Check),
                _ => Face::Sign(Sign::Next),
            };
            let (next, clicked) = link(frame, (right, y), most, &t(label, &[]), look, true);
            right = next;
            clicked
        };
        match &self.view {
            View::Post => {
                if press(frame, "job.deposit") {
                    self.post(actions);
                }
            }
            View::List => {
                let open = self.data.jobs.is_some() && self.data.enabled;
                if open && press(frame, "job.post") && self.pending.is_none() {
                    self.show(View::Post);
                    self.guard = Some(Instant::now() + PAUSE);
                }
            }
            View::Job(job, asking) => {
                let ending = if job.moderate {
                    "job_end"
                } else {
                    "job_cancel"
                };
                let mut ask = false;
                let mut action = None;
                if *asking {
                    if press(frame, "job.confirm") {
                        action = Some(ending);
                    }
                } else if job.claim {
                    if press(frame, "job.collect") {
                        action = Some("job_collect");
                    }
                } else {
                    if job.accept && press(frame, "job.accept") {
                        action = Some("job_accept");
                    }
                    if job.worker && press(frame, "job.deliver") {
                        action = Some("job_deliver");
                    }
                    if job.cancel {
                        let label = match (job.pending, job.assigned) {
                            (true, _) => "job.agree",
                            (_, true) => "job.ask",
                            _ => "job.cancel",
                        };
                        ask = press(frame, label);
                    } else if job.moderate {
                        ask = press(frame, "job.cancel");
                    }
                }
                if let Some(action) = action {
                    self.submit(action, actions);
                } else if ask && self.pending.is_none() && self.ready() {
                    self.guard = Some(Instant::now() + PAUSE);
                    if let View::Job(_, asking) = &mut self.view {
                        *asking = true;
                    }
                }
            }
        }
    }

    /// The line over the footer.
    fn words(&self, frame: &mut Frame, layout: &Layout) {
        let y = layout.top + layout.h - 50.0;
        let look = (MUTED, 1.0, false);
        if !self.status.is_empty() {
            let at = (layout.left + EDGE, y);
            colored(frame, at, layout.wide(), &self.status, look);
            return;
        }
        let days = self.data.days;
        let words = match self.view {
            View::Post if days == 1 => t("job.terms_one", &["1"]),
            View::Post => t("job.terms", &[&days.to_string()]),
            View::List if self.data.jobs.is_some() && !self.data.enabled => t("job.disabled", &[]),
            _ => return,
        };
        let x = ((layout.w - width(frame, &words)) / 2.0).floor().max(EDGE);
        let at = (layout.left + x, y);
        colored(frame, at, layout.w - x - EDGE, &words, look);
    }
}

/// A row that only says something, in two lines at most.
fn note(frame: &mut Frame, layout: &Layout, at: usize, words: &str) {
    let y = layout.row(at) + 3.0;
    for (at, part) in frame
        .broken(words, layout.wide())
        .iter()
        .take(2)
        .enumerate()
    {
        let place = (layout.left + EDGE, y + 10.0 * at as f32);
        let wide = layout.wide() + 8.0;
        colored(frame, place, wide, part, (MUTED, 1.0, false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(reference: &str) -> Job {
        let goods = |item: &str| Goods {
            item: item.to_owned(),
            count: 2,
        };
        Job {
            reference: reference.to_owned(),
            name: "Ann".to_owned(),
            wanted: goods("minecraft:stone"),
            reward: goods("minecraft:emerald"),
            ..Default::default()
        }
    }

    fn window(jobs: Vec<Job>) -> Window {
        let mut window = Window::new(Uuid::from_u128(1));
        window.data.jobs = Some(jobs);
        window.data.enabled = true;
        window
    }

    fn answer(jobs: Vec<Job>, result: &str) -> Jobs {
        Jobs {
            session: Uuid::from_u128(2),
            of: Uuid::from_u128(1),
            result: result.to_owned(),
            jobs: Some(jobs),
            enabled: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_form_needs_items_and_counts() {
        assert!(valid("minecraft:stone", "1") && valid("minecraft:grass", "64"));
        for (item, count) in [
            ("stone", "1"),
            ("minecraft:air", "1"),
            ("minecraft:no_such_item", "1"),
            ("minecraft:Stone", "1"),
            ("minecraft:stone", "0"),
            ("minecraft:stone", "65"),
            ("minecraft:stone", "+1"),
            ("minecraft:stone", ""),
        ] {
            assert!(!valid(item, count), "{item} {count}");
        }
        let mut form = Form::new();
        set(&mut form.fields[0], "minecraft:stone");
        set(&mut form.fields[2], "minecraft:emerald");
        assert!(form.is_valid());
        assert_eq!(form.words(), "minecraft:stone,1,minecraft:emerald,1,all");
    }

    #[test]
    fn only_answers_to_this_visit_count() {
        let mut window = window(Vec::new());
        let mut other = answer(vec![job("a/1")], "ok");
        other.of = Uuid::from_u128(9);
        assert_eq!(window.hear(other), Told::Nothing);
        assert_eq!(window.session(), Uuid::from_u128(1));
        window.hear(answer(vec![job("a/1")], "ok"));
        assert_eq!(window.session(), Uuid::from_u128(2));
        let mut over = answer(Vec::new(), "");
        (over.of, over.closed) = (Uuid::from_u128(2), true);
        assert_eq!(window.hear(over), Told::Over);
    }

    #[test]
    fn a_refused_post_keeps_what_was_typed() {
        let mut window = window(Vec::new());
        window.view = View::Post;
        set(&mut window.form.fields[0], "minecraft:stone");
        window.hear(answer(Vec::new(), "missing"));
        assert!(matches!(window.view, View::Post));
        assert_eq!(window.form.fields[0].value(), "minecraft:stone");
        let mut done = answer(Vec::new(), "ok");
        done.of = Uuid::from_u128(2);
        window.hear(done);
        assert!(matches!(window.view, View::List));
        assert_eq!(window.form.fields[0].value(), "");
    }

    #[test]
    fn a_change_keeps_the_job_unless_it_is_being_cancelled() {
        let live = |reference| Jobs {
            live: true,
            session: Uuid::from_u128(1),
            ..answer(vec![job(reference)], "")
        };
        let mut window = window(vec![job("a/1")]);
        window.view = View::Job(Box::new(job("a/1")), false);
        window.hear(live("a/2"));
        assert!(matches!(&window.view, View::Job(job, false) if job.reference == "a/2"));
        window.view = View::Job(Box::new(job("a/2")), true);
        window.hear(live("a/3"));
        assert!(matches!(window.view, View::List));
        window.view = View::Job(Box::new(job("a/3")), false);
        window.hear(live("b/1"));
        assert!(matches!(window.view, View::List));
    }

    #[test]
    fn rows_say_what_matters_to_the_player() {
        let plain = job("a/1");
        let (label, words, picture, _) = row(&plain);
        assert_eq!((&*label, picture), ("Ann", &plain.wanted));
        assert!(words.contains('→'));
        // A worker's pay, a poster's goods, and a poster's refund.
        for (owner, refund, reward) in [
            (false, false, true),
            (true, false, false),
            (true, true, true),
        ] {
            let job = Job {
                claim: true,
                owner,
                refund,
                ..job("a/1")
            };
            let (_, words, picture, _) = row(&job);
            let own = if reward { &job.reward } else { &job.wanted };
            assert_eq!(picture, own);
            assert!(!words.contains('→'));
        }
    }

    #[test]
    fn pages_go_on_at_the_server() {
        let mut window = window((0..7).map(|at| job(&format!("{at}/1"))).collect());
        assert!(!window.can_turn(-1, 2) && window.can_turn(1, 2));
        window.page = 1;
        assert!(window.can_turn(-1, 2) && !window.can_turn(1, 2));
        window.data.more = true;
        assert!(window.can_turn(1, 2));
        let mut actions = Vec::new();
        window.turn(1, 2, &mut actions);
        assert_eq!(actions.len(), 1);
        // One at a time.
        window.turn(1, 2, &mut actions);
        assert_eq!(actions.len(), 1);
    }

    #[test]
    fn four_rows_fit_a_small_window() {
        let layout = Layout::new(426.7, 240.0);
        assert_eq!((layout.w, layout.h, layout.rows), (403.0, 216.0, 4));
        assert_eq!(Layout::new(900.0, 600.0).rows, 8);
        assert_eq!((hours(0), hours(1), hours(1000), hours(1001)), (0, 1, 1, 2));
    }

    #[test]
    fn a_result_is_said_once_it_says_something() {
        assert!(!worth_saying("ok", true, true) && !worth_saying("", false, false));
        assert!(!worth_saying("disabled", true, false) && worth_saying("disabled", true, true));
        assert!(!worth_saying("review", false, true) && worth_saying("stale", true, true));
    }
}
