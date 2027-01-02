//! Waybound's Quest Board: what the villagers ask for, what the player has
//! taken on, and handing it in. Laid out as the mod's own screen; the server
//! decides everything.

use std::time::{Duration, Instant};

use uuid::Uuid;

use super::common::WHITE;
use super::mod_screens::{Action, Frame, stack};
use crate::net::waybound::requests::{Notice, Payment, Request, Requests, Station};
use crate::net::waybound::{Journal, request_action};

mod paint;

use paint::{Face, INK, RULE, Rect, Sign, bar, button, button_width, line, rule, width, words_y};

const ROW: f32 = 26.0;
const GROUP: f32 = 14.0;
const DIVIDER: f32 = 9.0;
const LIST_Y: f32 = 36.0;
const EDGE: f32 = 12.0;
/// `BoardLayout.Actions.guard`: between two clicks that ask for something.
const PAUSE: Duration = Duration::from_millis(400);
/// A visit is renewed this often, and asked for again after `RETRY`.
const RENEW: Duration = Duration::from_secs(50);
const RETRY: Duration = Duration::from_secs(3);
/// After this long without an answer it isn't asked again.
const GIVE_UP: Duration = Duration::from_secs(60);
/// The standing each step of a friendship starts at.
const STANDINGS: [i64; 5] = [0, 25, 75, 150, 300];

pub struct Board {
    station: Station,
    opened: Instant,
    asked: Option<Instant>,
    /// No other click counts before this.
    rest: Option<Instant>,
    selected: String,
    /// The selected one fills a window too small for both.
    detail: bool,
    offset: usize,
    /// The request that may be given up.
    giving_up: Option<String>,
    /// The offers that came with the last renewal.
    new: Vec<String>,
    help: Option<String>,
    pub leaving: bool,
}

/// One line of the list.
#[derive(Clone, Copy)]
struct Row<'a> {
    request: &'a Request,
}

impl Row<'_> {
    fn taken(&self) -> bool {
        self.request.progress.is_some()
    }
}

/// Where everything is, for a window of one size.
struct Layout {
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    small: bool,
    column: f32,
}

impl Layout {
    fn new(w: f32, h: f32) -> Self {
        let (w, h) = (w.ceil(), h.ceil());
        let (mut own, tall) = ((w - 16.0).min(560.0), (h - 16.0).min(334.0));
        let small = own < 470.0 || tall < 263.0;
        if small {
            own = own.min(320.0);
        }
        Self {
            left: ((w - own) / 2.0).floor(),
            top: ((h - tall) / 2.0).floor(),
            w: own,
            h: tall,
            small,
            column: if small {
                own - 2.0 * EDGE
            } else {
                ((own - 40.0) / 2.0).floor().min(256.0)
            },
        }
    }

    fn start(&self) -> f32 {
        self.left + EDGE
    }

    fn right(&self) -> f32 {
        self.left + self.w - EDGE
    }

    fn foot(&self) -> f32 {
        self.top + self.h - 31.0
    }

    fn detail(&self) -> f32 {
        match self.small {
            true => self.start(),
            false => self.left + self.column + 26.0,
        }
    }

    /// The rows that fit, `grouped` when some are taken on.
    fn capacity(&self, grouped: bool) -> usize {
        let groups = if grouped { GROUP + DIVIDER } else { 0.0 };
        ((self.h - 51.0 - LIST_Y - groups) / ROW).floor().max(1.0) as usize
    }

    fn wants_y(&self) -> f32 {
        match self.h {
            h if h >= 265.0 => 102.0,
            h if h >= 215.0 => 80.0,
            h if h >= 164.0 => 60.0,
            _ => 50.0,
        }
    }

    /// The height of one of the three facts.
    fn step(&self) -> f32 {
        let room = ((self.h - self.wants_y() - 81.0) * 2.0 / 5.0).floor();
        room.clamp(11.0, 32.0)
    }

    fn action_y(&self) -> f32 {
        let under = self.wants_y() + (5.0 * self.step() / 2.0).floor() + 25.0;
        self.top + (self.h - 60.0).min(under)
    }

    /// Whether the progress has its own line.
    fn own_progress(&self) -> bool {
        self.action_y() - self.top - self.wants_y() - 2.0 * self.step() >= 23.0
    }
}

impl Board {
    pub fn new(station: Station) -> Self {
        Self {
            detail: station.thanks.is_some(),
            station,
            opened: Instant::now(),
            asked: None,
            rest: None,
            selected: String::new(),
            offset: 0,
            giving_up: None,
            new: Vec::new(),
            help: None,
            leaving: false,
        }
    }

    pub fn session(&self) -> Uuid {
        self.station.session
    }

    /// Takes what the server sent in answer to a click or for a renewal.
    /// False for a renewal of a visit that isn't this one.
    pub fn renew(&mut self, station: Station) -> bool {
        match station.refresh_of {
            Some(old) if old != self.station.session => return false,
            Some(_) => self.new = added(&self.station.offers, &station.offers),
            None => self.new.clear(),
        }
        self.detail &= !self.selected.is_empty();
        self.station = station;
        self.opened = Instant::now();
        self.asked = None;
        true
    }

    /// Escape: back to the list, or out.
    pub fn back(&mut self) {
        let small = self.detail && self.station.thanks.is_none();
        if self.giving_up.take().is_some() {
        } else if small {
            self.detail = false;
        } else {
            self.leaving = true;
        }
    }

    /// Asks for the visit again in time, for the offers to stay what they are
    /// on the server.
    fn keep_up(&mut self, now: Instant, actions: &mut Vec<Action>) {
        let Some(refresh) = self.station.refresh else {
            return;
        };
        let open = now.duration_since(self.opened);
        let due = open >= RENEW || open > ticks(refresh);
        let waiting = (self.asked).is_some_and(|asked| now.duration_since(asked) < RETRY);
        if due && !waiting && open < GIVE_UP + RENEW {
            self.asked = Some(now);
            actions.push(self.ask("refresh", ""));
        }
    }

    fn ask(&self, operation: &str, id: &str) -> Action {
        Action::Send(request_action(self.station.session, operation, id))
    }

    /// Sends a click's request, unless the last was just now.
    fn act(&mut self, operation: &str, id: &str, actions: &mut Vec<Action>) {
        let now = Instant::now();
        if self.rest.is_some_and(|rest| now < rest) {
            return;
        }
        self.rest = Some(now + PAUSE);
        actions.push(self.ask(operation, id));
        self.leaving |= self.station.thanks.is_some();
    }

    /// Whether it can be handed in here.
    fn can_pay(&self, request: &Request) -> bool {
        !request.community && (self.station.board || !request.board_only)
    }

    fn rows<'a>(&self, station: &'a Station, requests: &'a Requests) -> Vec<Row<'a>> {
        let here = |request: &&Request| match station.thanks {
            Some(villager) => {
                self.can_pay(request) && request.villager == villager && request.ready
            }
            None => true,
        };
        let active = requests.active.iter().filter(here);
        let all = active.chain(&station.offers);
        all.map(|request| Row { request }).collect()
    }

    /// False once it is left.
    pub fn build(
        &mut self,
        frame: &mut Frame,
        journal: &Journal,
        actions: &mut Vec<Action>,
    ) -> bool {
        if self.leaving {
            return false;
        }
        self.keep_up(Instant::now(), actions);
        if let Some(id) = self.giving_up.take() {
            self.ask_to_give_up(frame, id, actions);
            return true;
        }
        self.help = None;
        let layout = Layout::new(frame.w, frame.h);
        paint::panel(frame, [layout.left, layout.top, layout.w, layout.h]);
        let station = self.station.clone();
        let requests = &journal.requests;
        let rows = self.rows(&station, requests);
        let chosen = rows.iter().find(|row| row.request.id == self.selected);
        let ready = |row: &&Row| row.request.ready && self.can_pay(row.request);
        let chosen = match chosen {
            Some(row) => Some(row.request),
            None => {
                let row = rows.iter().find(ready).or(rows.first());
                self.detail &= self.selected.is_empty();
                row.map(|row| row.request)
            }
        };
        self.header(frame, &layout, requests);
        let line = [layout.start(), layout.top + 30.0, layout.w - 24.0, 1.0];
        rule(frame, line, RULE);
        let grouped = rows.first().is_some_and(Row::taken);
        let shown = layout.capacity(grouped);
        self.offset = self.offset.min(rows.len().saturating_sub(shown));
        let list = !layout.small || !self.detail;
        let Some(request) = chosen else {
            let (x, y) = (layout.start(), layout.top + 57.0);
            frame.paragraph(x, y, layout.w - 24.0, &t("request.empty_board", &[]), INK);
            self.footer(frame, &layout, (None, requests), (0, 1, false), actions);
            return !self.leaving;
        };
        if list {
            self.list(frame, &layout, &rows, request, shown);
        }
        if !layout.small {
            let x = layout.left + layout.column + 19.0;
            let tall = layout.foot() - 11.0 - layout.top - LIST_Y;
            rule(frame, [x, layout.top + LIST_Y, 1.0, tall], RULE);
        }
        if !layout.small || self.detail {
            self.facts(frame, &layout, request, requests);
            self.controls(frame, &layout, request, requests, actions);
        }
        let pages = list && rows.len() > shown;
        let paged = (rows.len(), shown, pages);
        self.footer(frame, &layout, (Some(request), requests), paged, actions);
        if list && pages && frame.pointer.scroll != 0.0 {
            let up = frame.pointer.scroll > 0.0;
            let most = rows.len() - shown;
            self.offset = if up {
                self.offset.saturating_sub(1)
            } else {
                (self.offset + 1).min(most)
            };
        }
        if let Some(help) = &self.help {
            let lines: Vec<_> = help.split('\n').map(|line| (line, WHITE)).collect();
            frame.tooltip(&lines);
        }
        !self.leaving
    }

    fn say(&mut self, frame: &Frame, rect: Rect, help: impl FnOnce() -> String) {
        if frame.hovers(rect) {
            self.help = Some(help());
        }
    }

    fn header(&mut self, frame: &mut Frame, layout: &Layout, requests: &Requests) {
        let title = t("request.board", &[]);
        let slots = format!("{}/{}", requests.count(), requests.limit);
        let standing = self.station.standing.map(standing_name).unwrap_or_default();
        let (long, slots_w) = (width(frame, &title), width(frame, &slots));
        let y = layout.top + 6.0;
        let links = [
            (
                self.station.community,
                "job.title",
                110.0_f32,
                "writable_book",
            ),
            (self.station.guild, "guild.card", 108.0, "emerald"),
            (self.station.quests, "request.pack", 106.0, "book"),
        ];
        let mut left = links.iter().filter(|(there, ..)| *there).count() as f32;
        let words = long + slots_w + width(frame, &standing) + 24.0;
        let end = layout.start() + words.min(layout.w - 24.0 - 26.0 * left);
        let mut right = layout.right();
        for (there, label, most, picture) in links {
            if !there {
                continue;
            }
            left -= 1.0;
            let most = most.min(right - end - 4.0 - 26.0 * left).max(22.0);
            let picture = match picture {
                "emerald" => Face::CenteredItem("minecraft:emerald"),
                "book" => Face::Item("minecraft:book"),
                _ => Face::Item("minecraft:writable_book"),
            };
            let label = t(label, &[]);
            // Words only where all of them fit.
            let fits = width(frame, &label) + 33.0 <= most;
            let most = if fits { most } else { 22.0 };
            // Their screens aren't made yet.
            right = link(frame, (right, y), most, &label, picture, false).0;
        }
        let (x, y) = (layout.start(), y + 6.0);
        let long = long.min(right - x - slots_w - 14.0);
        line(frame, (x, y), long, &title, 1.0, false);
        let slots_x = x + long + 10.0;
        line(frame, (slots_x, y), slots_w, &slots, 1.0, false);
        if !standing.is_empty() {
            let x = slots_x + slots_w + 10.0;
            line(frame, (x, y), right - x, &standing, 1.0, false);
            let area = [slots_x, y - 3.0, right - slots_x, 15.0];
            self.say(frame, area, || {
                let steps = (0..STANDINGS.len()).map(|step| {
                    let name = t(&format!("request.relation.{step}"), &[]);
                    format!("{name} ({})", STANDINGS[step])
                });
                let steps: Vec<String> = steps.collect();
                let now = t("request.standing", &[&standing]);
                format!("{now}\n{}", steps.join(" · "))
            });
        }
    }

    fn list(
        &mut self,
        frame: &mut Frame,
        layout: &Layout,
        rows: &[Row],
        chosen: &Request,
        shown: usize,
    ) {
        let visible = rows.iter().enumerate().skip(self.offset).take(shown);
        let labels: Vec<Label> = visible
            .clone()
            .map(|(_, row)| self.label(frame, row.request))
            .collect();
        let widest = labels.iter().map(|label| label.pay_w).fold(0.0, f32::max);
        let coins = labels
            .iter()
            .any(|label| label.request.pay.coins().next().is_some());
        let room = if coins {
            layout.column - 76.0
        } else {
            (layout.column / 3.0).floor().min(layout.column - 76.0)
        };
        let pay_w = widest.min(room);
        let (x, mut y) = (layout.start(), layout.top + LIST_Y);
        let mut before = None;
        for ((_, row), label) in visible.zip(&labels) {
            match (before, row.taken()) {
                (None, true) => {
                    line(
                        frame,
                        (x, y),
                        layout.column,
                        &t("request.your_requests", &[]),
                        1.0,
                        false,
                    );
                    y += GROUP;
                }
                (Some(true), false) => {
                    rule(frame, [x, y + 3.0, layout.column, 1.0], WHITE);
                    y += DIVIDER;
                }
                _ => {}
            }
            before = Some(row.taken());
            let rect = [x, y, layout.column, ROW - 2.0];
            let marked = !layout.small && row.request.id == chosen.id;
            self.row(frame, rect, label, (pay_w, marked));
            if frame.clicks(rect) {
                self.selected.clone_from(&row.request.id);
                self.detail = true;
            }
            y += ROW;
        }
    }

    fn label<'a>(&self, frame: &Frame, request: &'a Request) -> Label<'a> {
        let reward = short_pay(&request.pay, request.experience);
        let coins = strip(frame, &request.pay);
        let own = match coins {
            0.0 if reward.is_empty() => 0.0,
            0.0 => 17.0,
            _ if reward.is_empty() => coins,
            _ => coins + 6.0,
        };
        Label {
            request,
            goal: goal(request),
            tags: self.tags(request),
            pay_w: width(frame, &reward) + own,
            reward,
        }
    }

    fn row(&mut self, frame: &mut Frame, rect: Rect, label: &Label, (pay_w, marked): (f32, bool)) {
        #[cfg(feature = "test-harness")]
        crate::harness::buttons::note(&label.goal, rect.map(|side| side * frame.gs));
        let [x, y, w, h] = rect;
        paint::face(frame, rect, true);
        if marked {
            rule(frame, [x - 4.0, y, 2.0, h], WHITE);
        }
        let (end, text) = (x + w - 6.0, x + 25.0);
        let item_y = y + 4.0;
        let words = words_y(y, h);
        paint::item(frame, x + 5.0, item_y, &picture(label.request));
        let room = end - pay_w - text - 5.0;
        let goal_w = width(frame, &label.goal);
        let goal_x = text + ((room - goal_w) / 2.0).floor().max(0.0);
        line(frame, (goal_x, words), room, &label.goal, 1.0, true);
        let mut at = end - pay_w + ((pay_w - label.pay_w) / 2.0).floor().max(0.0);
        let pay = &label.request.pay;
        if pay.coins().next().is_some() {
            at = coins(frame, (at, item_y, words), pay);
        } else if !label.reward.is_empty() {
            paint::item(frame, at, item_y, pay.icon());
            at += 17.0;
        }
        line(frame, (at, words), end - at + 1.0, &label.reward, 1.0, true);

        let (by_pay, by_goal) = (label.pay_w > pay_w, goal_w > room);
        let has_coins = pay.coins().next().is_some();
        let tags = &label.tags;
        let (px, _) = frame.pointer.at;
        self.say(frame, rect, || {
            if px >= end - pay_w && (by_pay || has_coins) {
                let request = label.request;
                payment(pay, request.experience, request.points, Points::Base)
            } else if by_goal {
                label.goal.clone()
            } else if let Some((tags, help)) = tags {
                format!("{tags}\n{help}")
            } else {
                String::new()
            }
        });
        self.help = self.help.take().filter(|help| !help.is_empty());
    }

    /// What is special about a request, and what that means.
    fn tags(&self, request: &Request) -> Option<(String, String)> {
        let new = request.progress.is_none() && self.new.contains(&request.id);
        if request.expired {
            return Some((t("request.expired", &[]), t("request.expired_help", &[])));
        }
        let tags = [
            (request.ready, "request.ready_tag", "request.ready_help"),
            (request.community, "job.title", "job.return"),
            (
                request.contract,
                "request.contract_tag",
                "request.contract_help",
            ),
            (new, "request.new_tag", "request.new_help"),
        ];
        let on: Vec<_> = tags.iter().filter(|(on, ..)| *on).collect();
        let help = match request.community {
            true => "job.return",
            false => on.first()?.2,
        };
        let names: Vec<String> = on.iter().map(|(_, tag, _)| t(tag, &[])).collect();
        Some((names.join(" · "), t(help, &[])))
    }

    /// Who asks for it, what for, and what there is to get.
    fn facts(
        &mut self,
        frame: &mut Frame,
        layout: &Layout,
        request: &Request,
        requests: &Requests,
    ) {
        let (x, y) = (layout.detail(), layout.top + LIST_Y);
        let w = layout.right() - x;
        let mut title = match request.community {
            true => t("job.posted_by", &[&giver(request)]),
            false => {
                let rarity = t(&format!("request.rarity.{}", request.rarity), &[]);
                format!("{} · {rarity}", giver(request))
            }
        };
        if request.contract {
            title = format!("{title} · {}", t("request.contract_tag", &[]));
        }
        let long = width(frame, &title);
        let big = layout.h >= 164.0 && long * 1.5 <= w;
        let scale = if big { 1.5 } else { 1.2 };
        line(frame, (x, y + 1.0), w, &title, scale, false);
        if long * scale > w {
            self.say(frame, [x, y, w, 16.0], || title.clone());
        }
        if layout.h >= 215.0 && !request.community {
            let words = match self.station.thanks {
                Some(_) => {
                    let step = step(self.station.standing.unwrap_or(0));
                    t(&format!("request.greeting.{step}.0"), &[])
                }
                None => plea(request),
            };
            let most = if layout.h >= 265.0 { 2 } else { 1 };
            let lines = frame.broken(&words, w);
            for (at, part) in lines.iter().take(most).enumerate() {
                let y = y + 20.0 + at as f32 * 11.0;
                line(frame, (x, y), w + 8.0, part, 1.0, false);
            }
            if lines.len() > most {
                let area = [x, y + 18.0, w, most as f32 * 11.0 + 2.0];
                self.say(frame, area, || words.clone());
            }
        }

        let (top, tall) = (layout.top + layout.wants_y(), layout.step());
        let names = ["request.wants", "request.reward", "request.time"].map(|key| t(key, &[]));
        let widest = names
            .iter()
            .map(|name| width(frame, name))
            .fold(0.0, f32::max);
        let name_w = (widest + 11.0).min((w / 3.0).floor());
        let progress = request.progress.unwrap_or(0);
        let count = format!("{progress} / {}", request.count);
        let mut wanted = goal(request);
        let taken = request.progress.is_some();
        if taken && !request.expired && !layout.own_progress() {
            wanted = format!("{count} · {wanted}");
        }
        let wants = Fact {
            name: &names[0],
            picture: picture(request),
            text: wanted,
            ..Fact::default()
        };
        self.fact(frame, layout, (top, name_w), &wants);

        let mut pay = payment(
            &request.pay,
            request.experience,
            request.points,
            Points::Base,
        );
        let mut help = match request.points {
            0 => String::new(),
            _ => t("request.points_help", &[]),
        };
        let with_coins = tall >= 16.0 && request.pay.coins().next().is_some();
        let room = w - name_w - 8.0;
        if with_coins {
            help = format!("{pay}\n{help}").trim_end().to_owned();
            pay = payment(
                &Payment::default(),
                request.experience,
                request.points,
                Points::Short,
            );
            if strip(frame, &request.pay) + 6.0 + width(frame, &pay) > room {
                pay = xp(request.experience);
            }
        } else if width(frame, &pay) > room - 21.0 {
            help = format!("{pay}\n{help}").trim_end().to_owned();
            pay = payment(
                &request.pay,
                request.experience,
                request.points,
                Points::Short,
            );
        }
        let rewards = Fact {
            name: &names[1],
            picture: request.pay.icon().to_owned(),
            coins: with_coins.then_some(&request.pay),
            text: pay,
            help,
        };
        self.fact(frame, layout, (top + tall, name_w), &rewards);

        let time = match request.ticks_left {
            _ if request.expired => t("request.expired", &[]),
            Some(left) => clock(left),
            None if request.urgent => t("request.urgent_tag", &[]),
            None => t("request.no_limit", &[]),
        };
        let time = Fact {
            name: &names[2],
            picture: "minecraft:clock".to_owned(),
            text: time,
            help: match request.urgent {
                true => t("request.urgent_help", &[]),
                false => String::new(),
            },
            ..Fact::default()
        };
        self.fact(frame, layout, (top + 2.0 * tall, name_w), &time);

        let y = layout.action_y();
        if !taken {
            let locked = match &request.needs_rank {
                Some(rank) => {
                    let rank = t(&format!("guild.rank.{rank}"), &[]);
                    Some(t("guild.locked_request", &[&rank]))
                }
                None if requests.count() >= requests.limit => {
                    Some(t("request.result.too_many", &[]))
                }
                None => None,
            };
            if let Some(locked) = locked {
                line(frame, (x, y + 5.0), w, &locked, 1.0, false);
            }
            return;
        }
        let elsewhere = match request {
            request if request.unavailable => t("request.unavailable", &[]),
            request if request.ready && !self.can_pay(request) && !self.station.board => {
                match request.board_only {
                    true => t("request.board_return", &[]),
                    false => t("request.bring", &[&giver(request)]),
                }
            }
            _ => String::new(),
        };
        if !layout.own_progress() {
            if !elsewhere.is_empty() {
                let area = [x, top - 2.0, w, 3.0 * tall];
                self.say(frame, area, || elsewhere);
            }
        } else if !elsewhere.is_empty() {
            line(frame, (x, y - 13.0), w, &elsewhere, 1.0, false);
        } else if !request.expired {
            let long = width(frame, &count);
            let done = progress as f32 / request.count.max(1) as f32;
            bar(frame, (x, y - 11.0), w - long - 8.0, done);
            line(
                frame,
                (layout.right() - long, y - 13.0),
                long,
                &count,
                1.0,
                false,
            );
        }
    }

    fn fact(&mut self, frame: &mut Frame, layout: &Layout, (y, name_w): (f32, f32), fact: &Fact) {
        let (x, right, tall) = (layout.detail(), layout.right(), layout.step());
        let (split, top) = (x + name_w, y + 4.0 - (tall / 2.0).floor());
        let pictured = tall >= 18.0;
        let start = match pictured && fact.coins.is_none() {
            true => split + 26.0,
            false => split + 5.0,
        };
        if pictured {
            rule(frame, [x, top, right - x, 1.0], RULE);
            rule(frame, [split, top + 4.0, 1.0, tall - 7.0], RULE);
            if fact.coins.is_none() {
                paint::item(frame, split + 6.0, y - 4.0, &fact.picture);
            }
        }
        line(frame, (x + 3.0, y), name_w - 5.0, fact.name, 1.0, false);
        let room = right - start - 3.0;
        let words = width(frame, &fact.text);
        let long = match fact.coins {
            Some(pay) if fact.text.is_empty() => strip(frame, pay),
            Some(pay) => strip(frame, pay) + 6.0 + words,
            None => words,
        };
        let mut at = start + ((room - long) / 2.0).floor().max(0.0);
        if let Some(pay) = fact.coins {
            at = coins(frame, (at, y - 4.0, y), pay);
        }
        line(frame, (at, y), right - at - 2.0, &fact.text, 1.0, false);
        let cut = long > room && fact.coins.is_none();
        let parts = [cut.then_some(&fact.text), Some(&fact.help)];
        let help: Vec<&str> = (parts.into_iter().flatten().map(String::as_str))
            .filter(|part| !part.is_empty())
            .collect();
        if !help.is_empty() {
            self.say(frame, [x, top, right - x, tall], || help.join("\n"));
        }
    }

    fn controls(
        &mut self,
        frame: &mut Frame,
        layout: &Layout,
        request: &Request,
        requests: &Requests,
        actions: &mut Vec<Action>,
    ) {
        let (mut right, y) = (layout.right(), layout.action_y());
        let room = right - layout.detail();
        if request.progress.is_none() {
            if request.needs_rank.is_some() || requests.count() >= requests.limit {
                return;
            }
            let (most, label) = ((room / 2.0).floor().min(92.0), t("request.accept", &[]));
            let look = Face::Sign(Sign::Accept);
            if link(frame, (right, y), most, &label, look, true).1 {
                self.selected.clone_from(&request.id);
                self.act("accept", &request.id, actions);
            }
            return;
        }
        if self.station.thanks.is_none() {
            let (label, sign) = match request.tracked {
                true => ("request.unpin", Sign::Pinned),
                false => ("request.pin", Sign::Pin),
            };
            let rect = [right - 20.0, y, 20.0, 20.0];
            if button(frame, rect, &t(label, &[]), Face::Sign(sign), true) {
                self.act("track", &request.id, actions);
            }
            right -= 24.0;
        }
        // A job's are in the community's screen.
        if request.community {
            return;
        }
        let most = room - 24.0;
        if request.ready && self.can_pay(request) {
            let look = Face::Item(request.pay.icon());
            let label = t("request.hand_in", &[]);
            if link(frame, (right, y), most, &label, look, true).1 {
                self.act("turn_in", &request.id, actions);
            }
        } else {
            let look = Face::Sign(Sign::Cancel);
            if link(frame, (right, y), most, &t("ui.cancel", &[]), look, true).1 {
                self.giving_up = Some(request.id.clone());
            }
        }
    }

    fn footer(
        &mut self,
        frame: &mut Frame,
        layout: &Layout,
        (request, requests): (Option<&Request>, &Requests),
        (all, shown, pages): (usize, usize, bool),
        actions: &mut Vec<Action>,
    ) {
        let y = layout.foot();
        let line_y = [layout.start(), y - 6.0, layout.w - 24.0, 1.0];
        rule(frame, line_y, RULE);
        let back = [layout.start(), y, 20.0, 20.0];
        if button(
            frame,
            back,
            &t("ui.back", &[]),
            Face::Sign(Sign::Back),
            true,
        ) {
            self.back();
        }
        let mut right = layout.right();
        let time = self.station.refresh.map(|refresh| {
            let open = self.opened.elapsed().as_millis() as i64 / 50;
            clock((refresh - open).max(0))
        });
        let time_w = time.as_ref().map_or(0.0, |time| {
            width(frame, time).max(width(frame, "00:00")) + 10.0
        });
        if let (Some(request), Some(rerolls)) = (request, self.station.rerolls)
            && (!layout.small || self.detail)
            && request.progress.is_none()
            && request.needs_rank.is_none()
            && requests.count() < requests.limit
            && !request.id.starts_with("trial/")
        {
            let label = t("request.new_offer", &[&rerolls.to_string()]);
            let most = (layout.w - 58.0 - time_w).clamp(20.0, 110.0);
            let long = button_width(frame, &label, most, false);
            let rect = [right - long, y, long, 20.0];
            if button(frame, rect, &label, Face::Words, rerolls > 0) {
                self.act("reroll", &request.id, actions);
            }
            right -= long + 6.0;
        }
        if let Some(time) = time {
            let long = width(frame, &time);
            let at = right - long;
            line(frame, (at, y + 6.0), long, &time, 1.0, false);
            self.say(frame, [at, y, long, 20.0], || {
                t("request.next_note", &[&time])
            });
        }
        right -= time_w;
        if !pages {
            return;
        }
        let later = [right - 20.0, y, 20.0, 20.0];
        let earlier = [right - 44.0, y, 20.0, 20.0];
        let more = self.offset + shown < all;
        if button(
            frame,
            earlier,
            "",
            Face::Sign(Sign::Earlier),
            self.offset > 0,
        ) {
            self.offset = self.offset.saturating_sub(shown);
        }
        if button(frame, later, "", Face::Sign(Sign::Later), more) {
            self.offset = (self.offset + shown).min(all - shown);
        }
    }

    /// `WayboundConfirmScreen`, before a request is given up.
    fn ask_to_give_up(&mut self, frame: &mut Frame, id: String, actions: &mut Vec<Action>) {
        let (sw, sh) = (frame.w.ceil(), frame.h.ceil());
        let w = (sw - 32.0).min(400.0);
        let help = t("request.give_help", &[]);
        let lines = frame.broken(&help, w - 32.0);
        let h = (94.0 + 11.0 * lines.len() as f32).min(sh - 32.0);
        let (left, top) = (((sw - w) / 2.0).floor(), ((sh - h) / 2.0).floor());
        paint::panel(frame, [left, top, w, h]);
        let (x, room) = (left + 16.0, w - 32.0);
        let title = t("request.give_confirm", &[]);
        line(frame, (x, top + 16.0), room, &title, 1.0, false);
        rule(frame, [x, top + 32.0, room, 1.0], RULE);
        for (at, part) in lines.iter().enumerate() {
            let y = top + 42.0 + 11.0 * at as f32;
            line(frame, (x, y), room + 8.0, part, 1.0, false);
        }
        rule(frame, [x, top + h - 44.0, room, 1.0], RULE);
        let y = top + h - 36.0;
        let most = ((w - 36.0) / 2.0).floor();
        let (right, label) = (left + w - 16.0, t("ui.cancel", &[]));
        let look = Face::Danger(Sign::Cancel);
        let (right, yes) = link(frame, (right, y), most, &label, look, true);
        let look = Face::Sign(Sign::Back);
        let (_, no) = link(frame, (right, y), most, &t("ui.back", &[]), look, true);
        if yes {
            self.act("remove", &id, actions);
        } else if !no {
            self.giving_up = Some(id);
        }
    }
}

/// A row's words.
struct Label<'a> {
    request: &'a Request,
    goal: String,
    tags: Option<(String, String)>,
    reward: String,
    pay_w: f32,
}

#[derive(Default)]
struct Fact<'a> {
    name: &'a str,
    picture: String,
    coins: Option<&'a Payment>,
    text: String,
    help: String,
}

/// A button as wide as its words that ends at `right`: where the next one
/// ends, and whether it was clicked.
fn link(
    frame: &mut Frame,
    (right, y): (f32, f32),
    most: f32,
    label: &str,
    look: Face,
    enabled: bool,
) -> (f32, bool) {
    let long = button_width(frame, label, most, true);
    let rect = [right - long, y, long, 20.0];
    let clicked = button(frame, rect, label, look, enabled);
    (rect[0] - 4.0, clicked)
}

/// The coins' width with their counts.
fn strip(frame: &Frame, pay: &Payment) -> f32 {
    let (inset, gap) = coin_steps(pay);
    let counts = pay.coins().map(|(_, count)| count.to_string());
    let widths: Vec<f32> = counts.map(|count| inset + width(frame, &count)).collect();
    widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32
}

fn coin_steps(pay: &Payment) -> (f32, f32) {
    match pay.coins().count() {
        3 => (16.0, 2.0),
        _ => (17.0, 4.0),
    }
}

/// Draws them; returns where the words after them start.
fn coins(frame: &mut Frame, (mut x, item_y, y): (f32, f32, f32), pay: &Payment) -> f32 {
    let (inset, gap) = coin_steps(pay);
    for (coin, count) in pay.coins() {
        let count = count.to_string();
        let long = width(frame, &count);
        paint::item(frame, x, item_y, coin);
        line(frame, (x + inset, y), long, &count, 1.0, false);
        x += inset + long + gap;
    }
    x + 2.0
}

fn added(before: &[Request], after: &[Request]) -> Vec<String> {
    let known = |id: &String| before.iter().any(|old| old.id == *id);
    let ids = after.iter().map(|request| request.id.clone());
    ids.filter(|id| !known(id)).collect()
}

fn ticks(count: i64) -> Duration {
    Duration::from_millis(count.max(0) as u64 * 50)
}

fn clock(ticks: i64) -> String {
    format!("{}:{:02}", ticks / 1200, ticks / 20 % 60)
}

/// Waybound's own words, with what belongs in them.
fn t(key: &str, with: &[&str]) -> String {
    known(key, with).unwrap_or_else(|| format!("waybound.{key}"))
}

fn known(key: &str, with: &[&str]) -> Option<String> {
    let words = crate::lang::translate(&format!("waybound.{key}"))?;
    Some(fill(words, with))
}

/// Java's `%s` and `%1$s`, in one go: what is put in isn't read again.
fn fill(words: &str, with: &[&str]) -> String {
    let mut out = String::new();
    let mut next = 0;
    let mut rest = words;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let numbered = rest.split_once("$s").and_then(|(number, after)| {
            let number: usize = number.parse().ok()?;
            Some((number.checked_sub(1)?, after))
        });
        if let Some((index, after)) = numbered {
            out.push_str(with.get(index).copied().unwrap_or_default());
            rest = after;
        } else if let Some(after) = rest.strip_prefix('s') {
            out.push_str(with.get(next).copied().unwrap_or_default());
            next += 1;
            rest = after;
        } else {
            out.push('%');
            rest = rest.strip_prefix('%').unwrap_or(rest);
        }
    }
    out + rest
}

fn step(standing: i64) -> usize {
    STANDINGS
        .iter()
        .rposition(|from| standing >= *from)
        .unwrap_or(0)
}

fn standing_name(standing: i64) -> String {
    t(&format!("request.relation.{}", step(standing)), &[])
}

fn giver(request: &Request) -> String {
    match &request.custom {
        _ if request.villager.is_nil() => t("request.board", &[]),
        Some(name) => name.clone(),
        None => t(&format!("villager_name.{}", request.name), &[]),
    }
}

/// The name of what is wanted.
fn target(request: &Request) -> String {
    let target = &request.target;
    if request.kind == "deliver"
        && let Some(stack) = stack(target, 1)
    {
        return super::common::item_display_name(&stack);
    }
    let plain = target.replace('#', "");
    let (namespace, path) = plain.split_once(':').unwrap_or(("minecraft", &plain));
    let kind = match request.kind.as_str() {
        "slay" => "entity",
        _ if target.starts_with('#') => "biome",
        _ => "structure",
    };
    match crate::lang::translate(&format!("{kind}.{namespace}.{path}")) {
        Some(name) => name.to_owned(),
        None => path.replace('_', " "),
    }
}

fn goal(request: &Request) -> String {
    let count = request.count.to_string();
    match request.kind.as_str() {
        "counter" => {
            let kind = match request.target.ends_with("waystones_known") {
                true => "job.waystones",
                false => "job.bounties",
            };
            let one = if request.count == 1 { ".one" } else { "" };
            t(&format!("{kind}{one}"), &[&count])
        }
        "visit" => t("request.goal.visit", &[&target(request)]),
        kind => t(&format!("request.goal.{kind}"), &[&count, &target(request)]),
    }
}

/// The item that stands for a request.
fn picture(request: &Request) -> String {
    let item = match request.kind.as_str() {
        "deliver" => request.target.as_str(),
        "slay" => "minecraft:iron_sword",
        "counter" if request.target.ends_with("waystones_known") => "minecraft:lodestone",
        "counter" => "minecraft:map",
        _ => "minecraft:compass",
    };
    item.to_owned()
}

/// What the villager says, or anyone would.
fn plea(request: &Request) -> String {
    if request.kind == "counter" {
        return t("job.new_progress", &[]);
    }
    if request.community {
        return t("job.return", &[]);
    }
    let profession = request.profession.replace("minecraft:", "");
    let (kind, count, target) = (&request.kind, request.count.to_string(), target(request));
    let with = [count.as_str(), target.as_str()];
    known(&format!("request.line.{profession}.{kind}.0"), &with)
        .unwrap_or_else(|| t(&format!("request.line.any.{kind}.0"), &with))
}

/// How guild points are told.
#[derive(Clone, Copy)]
enum Points {
    Base,
    Short,
    Earned,
}

fn xp(amount: i64) -> String {
    match amount {
        0 => String::new(),
        _ => t("ui.board_xp", &[&amount.to_string()]),
    }
}

fn short_pay(pay: &Payment, experience: i64) -> String {
    let emeralds = match pay.emeralds {
        0 => String::new(),
        count => count.to_string(),
    };
    let between = if emeralds.is_empty() || experience == 0 {
        ""
    } else {
        "  "
    };
    format!("{emeralds}{between}{}", xp(experience))
}

fn payment(pay: &Payment, experience: i64, points: i64, told: Points) -> String {
    let counted = |kind: &str, count: i64| {
        let form = if count == 1 { "one" } else { "other" };
        let text = || t(&format!("request.{kind}.{form}"), &[&count.to_string()]);
        (count > 0).then(text)
    };
    let coin = |kind: &str, count: i64| {
        (count > 0).then(|| t(&format!("request.{kind}"), &[&count.to_string()]))
    };
    let points_as = match told {
        Points::Base => "base_point",
        Points::Short => "base_short",
        Points::Earned => "point",
    };
    let parts = [
        counted("emerald", pay.emeralds),
        coin("gold", pay.gold),
        coin("silver", pay.silver),
        coin("bronze", pay.bronze),
        Some(xp(experience)).filter(|xp| !xp.is_empty()),
        counted(points_as, points),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    match parts.is_empty() {
        true => t("ui.board_no_payment", &[]),
        false => parts.join(" · "),
    }
}

/// A notice's title, words and item.
pub fn told(notice: Notice) -> (String, String, &'static str) {
    match notice {
        Notice::Ready(count) => {
            let words = match count {
                1 => t("request.ready", &[]),
                _ => t("request.ready_many", &[&count.to_string()]),
            };
            (t("request.title", &[]), words, "minecraft:paper")
        }
        Notice::Paid {
            count,
            first,
            pay,
            experience,
            points,
            known,
        } => {
            let title = match (known, first) {
                (Some(standing), _) => t("help.known_standing", &[&standing.to_string()]),
                (None, Some(first)) if count == 1 => t("request.done", &[&goal(&first)]),
                _ => t("request.paid_many", &[&count.to_string()]),
            };
            let words = payment(&pay, experience, points, Points::Earned);
            (title, words, pay.icon())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_at_scale_three_has_the_list_or_one_request() {
        // 1280 by 720, measured beside the real client.
        let layout = Layout::new(1280.0 / 3.0, 240.0);
        assert!(layout.small);
        assert_eq!((layout.left, layout.top), (53.0, 8.0));
        assert_eq!((layout.w, layout.h, layout.column), (320.0, 224.0, 296.0));
        assert_eq!((layout.capacity(false), layout.capacity(true)), (5, 4));
        assert_eq!((layout.wants_y(), layout.step()), (80.0, 25.0));
        assert_eq!((layout.action_y(), layout.foot()), (172.0, 201.0));
        assert!(layout.own_progress());
    }

    #[test]
    fn a_large_window_has_both_and_a_tiny_one_still_a_row() {
        let layout = Layout::new(640.0, 360.0);
        assert!(!layout.small);
        assert_eq!((layout.w, layout.h, layout.column), (560.0, 334.0, 256.0));
        assert_eq!(layout.detail(), layout.left + 282.0);
        assert_eq!(Layout::new(60.0, 40.0).capacity(true), 1);
    }

    #[test]
    fn words_are_filled_in_once_and_in_their_order() {
        assert_eq!(
            fill("Bring %2$s × %1$s", &["16", "50%s off"]),
            "Bring 50%s off × 16"
        );
        assert_eq!(fill("%s of %s", &["1", "2"]), "1 of 2");
        assert_eq!(fill("100%% and 5% or %s %3$s", &["a"]), "100% and 5% or a ");
    }

    #[test]
    fn time_and_standing_are_told_as_the_mod_does() {
        assert_eq!(
            (clock(1480), clock(59)),
            ("1:14".to_owned(), "0:02".to_owned())
        );
        let steps = [0, 24, 25, 149, 150, 9999].map(step);
        assert_eq!(steps, [0, 0, 1, 2, 3, 4]);
    }
}
