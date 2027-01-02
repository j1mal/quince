//! Waybound's party window: who shares quests with the player, and inviting,
//! joining and leaving. Laid out as the mod's `PartyScreen`; the server decides
//! everything.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use super::mod_screens::{Action, Frame};
use super::quest_board::paint::{Face, INK, RULE, Sign, button, line, link, panel, question, rule};
use super::quest_board::{paint, t};
use super::text_edit::TextFieldState;
use crate::net::waybound::party::{Group, Invitation, Member, View};
use crate::net::waybound::{Journal, party_action};
use crate::renderer::pipelines::menu_overlay::MenuElement;

const ROW: f32 = 32.0;
const HEADER: f32 = 49.0;
const FOOTER: f32 = 52.0;
const EDGE: f32 = 12.0;
/// What a party's name goes up to on the server.
const MAX_NAME: usize = 32;
/// The server leaves an action so soon after another unanswered.
const PAUSE: Duration = Duration::from_millis(300);
/// The mod picks a red that stands out on the panel; this one is a guess.
const COMPLAINT: [f32; 4] = [1.0, 0.7, 0.7, 1.0];
/// `GuildScreen.BADGES`, by rank.
pub(super) const BADGES: [&str; 7] = [
    "waybound:quest_board",
    "minecraft:copper_ingot",
    "minecraft:iron_ingot",
    "minecraft:gold_ingot",
    "minecraft:emerald",
    "minecraft:diamond",
    "minecraft:netherite_ingot",
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Roster,
    Invite,
    Transfer,
}

/// What is asked about before it is done, with the party it was asked in.
#[derive(Clone)]
enum Question {
    Leave,
    Remove(Member),
    Lead(Member),
}

pub struct Party {
    mode: Mode,
    page: usize,
    name: TextFieldState,
    /// The name's field was clicked.
    focused: bool,
    asking: Option<(String, Question)>,
    /// The view that was there before this was opened, or the last one seen.
    version: u64,
    /// Whether the server has answered since.
    known: bool,
    asked: bool,
    /// Whether a new party can be given a name now.
    naming: bool,
    message: (String, bool),
    rest: Option<Instant>,
    /// The ids of the players on the server.
    online: HashSet<String>,
    leaving: bool,
    /// The guild's window was asked for.
    pub to_guild: bool,
}

/// The window's place, and the rows that fit.
#[derive(Debug, PartialEq)]
struct Layout {
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    rows: usize,
    pages: usize,
}

impl Layout {
    /// For `count` rows, in a window that may have the line for a new party's
    /// name above them.
    fn new(w: f32, h: f32, count: usize, naming: bool) -> Self {
        let (w, h) = (w.ceil(), h.ceil());
        let (own, tall) = ((w - 24.0).min(390.0), (h - 24.0).min(344.0));
        let taken = HEADER + FOOTER + if naming { 34.0 } else { 0.0 };
        let fit = |room: f32| (room / ROW).floor().max(1.0) as usize;
        let mut rows = fit(tall - taken);
        if count > rows {
            rows = fit(tall - taken - 25.0);
        }
        Self {
            left: ((w - own) / 2.0).floor(),
            top: ((h - tall) / 2.0).floor(),
            w: own,
            h: tall,
            rows,
            pages: count.div_ceil(rows).max(1),
        }
    }

    fn right(&self) -> f32 {
        self.left + self.w - EDGE
    }

    fn foot(&self) -> f32 {
        self.top + self.h - 31.0
    }
}

impl Party {
    /// `version` is that of the parties the journal has.
    pub fn new(version: u64) -> Self {
        Self {
            mode: Mode::Roster,
            page: 0,
            name: TextFieldState::new(MAX_NAME),
            focused: false,
            asking: None,
            version,
            known: false,
            asked: false,
            naming: false,
            message: (t("ui.loading_party", &[]), false),
            rest: None,
            online: HashSet::new(),
            leaving: false,
            to_guild: false,
        }
    }

    pub fn see(&mut self, online: HashSet<String>) {
        self.online = online;
    }

    /// Whether the line for a name is shown.
    pub fn wants_text(&self) -> bool {
        self.naming && self.focused
    }

    /// Escape: back to the members, or out.
    pub fn back(&mut self) {
        if self.asking.take().is_some() {
        } else if self.mode != Mode::Roster {
            self.show(Mode::Roster);
        } else {
            self.leaving = true;
        }
    }

    fn show(&mut self, mode: Mode) {
        self.mode = mode;
        self.page = 0;
    }

    fn send(&mut self, operation: &str, target: &str, name: &str, actions: &mut Vec<Action>) {
        let now = Instant::now();
        if self.rest.is_some_and(|rest| now < rest) {
            return;
        }
        self.rest = Some(now + PAUSE);
        self.message = (t("ui.waiting_for_server", &[]), false);
        actions.push(Action::Send(party_action(operation, target, name)));
    }

    /// Takes in a view that came.
    fn hear(&mut self, journal: &Journal) {
        if self.version == journal.parties.version {
            return;
        }
        self.version = journal.parties.version;
        self.known = true;
        let (message, error) = journal.parties.message();
        self.message = (message.to_owned(), error);
    }

    /// False once it is left.
    pub fn build(
        &mut self,
        frame: &mut Frame,
        journal: &mut Journal,
        actions: &mut Vec<Action>,
    ) -> bool {
        if self.leaving {
            return false;
        }
        journal.parties.tidy(Instant::now());
        self.hear(journal);
        if !self.asked {
            self.asked = true;
            actions.push(Action::Send(party_action("view", "", "")));
        }
        self.naming = false;
        let view = journal.parties.view().filter(|_| self.known).cloned();
        if let Some((party, asked)) = self.asking.take() {
            self.ask(frame, view.as_ref(), (party, asked), actions);
            return true;
        }
        let group = view.as_ref().and_then(|view| view.group.as_ref());
        let leads = view.as_ref().is_some_and(View::leads);
        let size = group.map_or(0, |group| group.members.len());
        if self.mode != Mode::Roster && (!leads || self.mode == Mode::Transfer && size < 2) {
            self.show(Mode::Roster);
        }
        let count = match (self.mode, &view) {
            (_, None) => 0,
            (Mode::Invite, Some(view)) => view.free.len(),
            (Mode::Transfer, _) => size - 1,
            (Mode::Roster, Some(view)) => match group {
                Some(_) => size + view.outgoing.len(),
                None => view.invites.len(),
            },
        };
        self.naming = view.is_some() && group.is_none();
        let layout = Layout::new(frame.w, frame.h, count, self.naming);
        self.page = self.page.min(layout.pages - 1);
        panel(frame, [layout.left, layout.top, layout.w, layout.h]);
        self.header(frame, &layout, group);
        if let Some(view) = &view {
            match (self.mode, group) {
                (Mode::Invite, _) => self.free(frame, &layout, view, actions),
                (Mode::Transfer, Some(group)) => self.heirs(frame, &layout, view, group),
                (_, Some(group)) => self.members(frame, &layout, view, group, actions),
                (_, None) => self.invites(frame, &layout, view, actions),
            }
        }
        self.footer(frame, &layout);
        !self.leaving
    }

    fn header(&mut self, frame: &mut Frame, layout: &Layout, group: Option<&Group>) {
        let (left, top) = (layout.left, layout.top);
        match group {
            Some(group) => head(frame, [left + 13.0, top + 11.0, 22.0], &group.leader),
            None => paint::item(frame, left + 14.0, top + 14.0, "minecraft:writable_book"),
        }
        let mut room = layout.w - 54.0;
        if self.mode == Mode::Roster {
            room = layout.w - 155.0;
            let (label, look) = (t("guild.short", &[]), "minecraft:emerald");
            let at = (layout.right(), top + 8.0);
            self.to_guild |= link(frame, at, 96.0, &label, Face::CenteredItem(look), true).1;
        }
        let (heading, under) = match (self.mode, group) {
            (Mode::Transfer, _) => (
                t("ui.party_transfer", &[]),
                t("ui.party_choose_leader", &[]),
            ),
            (Mode::Invite, _) => (
                t("ui.invite_player", &[]),
                t("ui.party_available_players", &[]),
            ),
            (Mode::Roster, Some(group)) => (
                group.name.clone(),
                match group.members.len() {
                    1 => t("ui.party_one_member", &[]),
                    count => t("ui.party_member_count", &[&count.to_string()]),
                },
            ),
            (Mode::Roster, None) => (t("ui.party", &[]), t("ui.party_intro", &[])),
        };
        let x = left + 39.0;
        line(frame, (x, top + 10.0), room, &heading, 1.0, false);
        line(frame, (x, top + 25.0), room, &under, 1.0, false);
        let across = [left + EDGE, top + 41.0, layout.w - 2.0 * EDGE, 1.0];
        rule(frame, across, RULE);
    }

    /// The rows of this page, with where each lies.
    fn page<T>(&self, layout: &Layout, all: impl Iterator<Item = T>) -> Vec<(f32, T)> {
        let shown = all.skip(self.page * layout.rows).take(layout.rows);
        let y = |at: usize| layout.top + HEADER + ROW * at as f32;
        let rows = shown.enumerate().map(|(at, row)| (y(at), row));
        rows.collect()
    }

    fn heirs(&mut self, frame: &mut Frame, layout: &Layout, view: &View, group: &Group) {
        let others = group.members.iter().filter(|who| who.id != group.leader);
        for (y, member) in self.page(layout, others) {
            head(frame, [layout.left + 14.0, y + 5.0, 20.0], &member.id);
            let long = paint::button_width(frame, &member.name, layout.w - 52.0, false);
            let rect = [layout.left + 38.0, y + 4.0, long, 22.0];
            if button(frame, rect, &member.name, Face::Plain, true) {
                self.asking = Some((view.id.clone(), Question::Lead(member.clone())));
            }
        }
    }

    fn free(&mut self, frame: &mut Frame, layout: &Layout, view: &View, actions: &mut Vec<Action>) {
        for (y, player) in self.page(layout, view.free.iter()) {
            head(frame, [layout.left + 14.0, y + 5.0, 20.0], &player.id);
            let label = t("ui.invite_", &[&player.name]);
            let long = paint::button_width(frame, &label, layout.w - 51.0, true);
            let rect = [layout.left + 38.0, y + 4.0, long, 22.0];
            if button(frame, rect, &label, Face::Sign(Sign::Add), true) {
                self.show(Mode::Roster);
                self.send("invite", &player.id, "", actions);
            }
        }
        if view.free.is_empty() {
            self.nothing(frame, layout, 4.0, "ui.party_no_available");
        }
    }

    fn nothing(&self, frame: &mut Frame, layout: &Layout, down: f32, words: &str) {
        let at = (layout.left + EDGE, layout.top + HEADER + down);
        line(frame, at, layout.w - 24.0, &t(words, &[]), 1.0, false);
    }

    fn members(
        &mut self,
        frame: &mut Frame,
        layout: &Layout,
        view: &View,
        group: &Group,
        actions: &mut Vec<Action>,
    ) {
        enum Who<'a> {
            Member(&'a Member),
            Guest(&'a Invitation),
        }
        let leads = view.leads();
        let members = group.members.iter().map(Who::Member);
        let all = members.chain(view.outgoing.iter().map(Who::Guest));
        let right = layout.left + layout.w - 14.0;
        for (y, who) in self.page(layout, all) {
            match who {
                Who::Member(member) => {
                    let leader = member.id == group.leader;
                    let mut state = match leader {
                        true => t("ui.party_leader", &[]),
                        false if self.online.contains(&member.id) => t("ui.online", &[]),
                        false => t("ui.offline", &[]),
                    };
                    if member.id == view.own {
                        state = t("ui.party_your_role", &[&state]);
                    }
                    let mut end = right;
                    if leads && group.members.len() > 1 {
                        let most = ((layout.w - 76.0) / 2.0).floor().min(108.0);
                        let (label, look, help) = match leader {
                            true => (
                                t("ui.party_transfer", &[]),
                                Face::Plain,
                                t("ui.party_choose_leader", &[]),
                            ),
                            false => (
                                t("ui.party_remove_member", &[]),
                                Face::PlainDanger,
                                t("ui.remove_2", &[&member.name]),
                            ),
                        };
                        let (next, clicked) =
                            link(frame, (right, y + 3.0), most, &label, look, true);
                        let area = [next + 4.0, y + 3.0, right - next - 4.0, 20.0];
                        explain(frame, area, &help);
                        if clicked && leader {
                            self.show(Mode::Transfer);
                        } else if clicked {
                            let question = Question::Remove(member.clone());
                            self.asking = Some((view.id.clone(), question));
                        }
                        end = next;
                    }
                    let badge = view.badges.iter().find(|(id, _)| *id == member.id);
                    let badge = badge.filter(|_| !leader).map(|(_, rank)| *rank);
                    let room = (end - layout.left - 40.0).max(1.0);
                    self.person(frame, layout, (y, room), member, &state, badge);
                }
                Who::Guest(guest) => {
                    let label = t("ui.cancel_invite", &[]);
                    let most = (layout.w / 2.0).floor().min(110.0);
                    let look = Face::Sign(Sign::Cancel);
                    let (next, clicked) = link(frame, (right, y + 3.0), most, &label, look, true);
                    if clicked {
                        self.send("cancel_invite", &guest.id, "", actions);
                    }
                    let player = Member {
                        id: guest.id.clone(),
                        name: guest.name.clone(),
                    };
                    let room = (next - layout.left - 40.0).max(1.0);
                    let state = t("ui.invited_status", &[]);
                    self.person(frame, layout, (y, room), &player, &state, None);
                }
            }
        }
        let most = ((layout.w - 52.0) / 2.0).floor();
        let may_leave = !leads || group.members.len() < 2;
        let (at, label) = ((layout.right(), layout.foot()), t("ui.leave", &[]));
        let (next, leave) = link(frame, at, most, &label, Face::PlainDanger, may_leave);
        if leave {
            self.asking = Some((view.id.clone(), Question::Leave));
        }
        if !may_leave {
            let area = [next + 4.0, layout.foot(), layout.right() - next - 4.0, 20.0];
            explain(frame, area, &t("ui.party_leader_must_transfer", &[]));
        }
        if leads {
            let (at, label) = ((next, layout.foot()), t("ui.invite", &[]));
            if link(frame, at, most, &label, Face::Plain, true).1 {
                self.show(Mode::Invite);
            }
        }
    }

    fn person(
        &self,
        frame: &mut Frame,
        layout: &Layout,
        (y, room): (f32, f32),
        player: &Member,
        state: &str,
        badge: Option<i64>,
    ) {
        head(frame, [layout.left + 14.0, y + 5.0, 20.0], &player.id);
        let mut x = layout.left + 39.0;
        let mut name_w = room;
        if let Some(rank) = badge {
            let rank = usize::try_from(rank).unwrap_or(0).min(BADGES.len() - 1);
            paint::item(frame, layout.left + 38.0, y + 4.0, BADGES[rank]);
            x += 18.0;
            name_w = (room - 18.0).max(1.0);
        }
        line(frame, (x, y + 3.0), name_w, &player.name, 1.0, false);
        let at = (layout.left + 39.0, y + 16.0);
        line(frame, at, room, state, 1.0, false);
    }

    fn invites(
        &mut self,
        frame: &mut Frame,
        layout: &Layout,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let (x, y, right) = (layout.left + EDGE, layout.top + HEADER, layout.right());
        let (label, h) = (t("ui.create", &[]), 22.0);
        let long = paint::button_width(frame, &label, 90.0, false);
        let create = [right - long, y, long, h];
        let hint = t("ui.party_name", &[]);
        let field = [x, y, create[0] - layout.left - 17.0, h];
        if frame.pointer.clicked {
            self.focused = frame.hovers(field);
        }
        super::waystones::field_of(frame, field, &mut self.name, &hint, self.focused);
        if button(frame, create, &label, Face::Plain, true) {
            let name = self.name.value().to_owned();
            self.send("create", "", &name, actions);
        }
        for (y, party) in self.page(layout, view.invites.iter()) {
            let y = y + 34.0;
            let label = t("ui.decline", &[]);
            let long = paint::button_width(frame, &label, 84.0, true);
            let decline = [right - long, y, long, h];
            if button(frame, decline, &label, Face::Sign(Sign::Cancel), true) {
                self.send("decline", &party.id, "", actions);
            }
            let label = t("ui.join", &[&party.name]);
            let most = decline[0] - layout.left - 17.0;
            let long = paint::button_width(frame, &label, most, false);
            if button(frame, [x, y, long, h], &label, Face::Plain, true) {
                self.send("accept", &party.id, "", actions);
            }
        }
        if view.invites.is_empty() {
            self.nothing(frame, layout, 37.0, "ui.party_no_invitations");
        }
    }

    fn footer(&mut self, frame: &mut Frame, layout: &Layout) {
        let (x, bottom) = (layout.left + EDGE, layout.top + layout.h);
        if layout.pages > 1 {
            let y = bottom - FOOTER - 24.0;
            let (first, last) = (self.page == 0, self.page + 1 == layout.pages);
            let look = Face::Sign(Sign::Earlier);
            let earlier = button(frame, [x, y, 22.0, 20.0], "<", look, !first);
            let look = Face::Sign(Sign::Later);
            let later = button(frame, [x + 26.0, y, 22.0, 20.0], ">", look, !last);
            let numbers = [self.page + 1, layout.pages].map(|number| number.to_string());
            let words = t("ui.page", &[&numbers[0], &numbers[1]]);
            let at = (layout.left + 66.0, bottom - FOOTER - 18.0);
            line(frame, at, layout.w - 78.0, &words, 1.0, false);
            self.page = match (earlier, later) {
                (true, _) => self.page - 1,
                (_, true) => self.page + 1,
                _ => self.page,
            };
        }
        let (message, error) = &self.message;
        if !message.trim().is_empty() {
            let inset = ((layout.w - paint::width(frame, message)) / 2.0).floor();
            let inset = inset.max(EDGE);
            let at = (layout.left + inset, bottom - 49.0);
            let ink = if *error { COMPLAINT } else { INK };
            paint::colored(
                frame,
                at,
                layout.w - 2.0 * inset,
                message,
                (ink, 1.0, false),
            );
        }
        rule(frame, [x, bottom - 37.0, layout.w - 2.0 * EDGE, 1.0], RULE);
        let back = [x, layout.foot(), 20.0, 20.0];
        if button(
            frame,
            back,
            &t("ui.back", &[]),
            Face::Sign(Sign::Back),
            true,
        ) {
            self.back();
        }
    }

    /// Asks before something that can't be undone; what was asked about is
    /// dropped if the party is another by now.
    fn ask(
        &mut self,
        frame: &mut Frame,
        view: Option<&View>,
        (party, asked): (String, Question),
        actions: &mut Vec<Action>,
    ) {
        let (title, help, label, look) = match &asked {
            Question::Leave => (
                t("ui.party_leave_confirm", &[]),
                t("ui.party_leave_info", &[]),
                t("ui.leave", &[]),
                Face::PlainDanger,
            ),
            Question::Remove(member) => (
                t("ui.remove_2", &[&member.name]),
                t(STAYS, &[]),
                t("ui.party_remove_member", &[]),
                Face::PlainDanger,
            ),
            Question::Lead(member) => (
                t("ui.transfer_leadership_to", &[&member.name]),
                t(STAYS, &[]),
                t("ui.party_transfer", &[]),
                Face::Plain,
            ),
        };
        let no = (&*t("ui.cancel", &[]), Face::Sign(Sign::Cancel));
        let sure = question(frame, &title, &help, (&label, look), no);
        let Some(sure) = sure else {
            self.asking = Some((party, asked));
            return;
        };
        let same = |view: &&View| view.id == party;
        let Some(view) = view.filter(same).filter(|_| sure) else {
            return;
        };
        match asked {
            Question::Leave => self.send("leave", "", "", actions),
            Question::Remove(member) if may_manage(view, &member.id) => {
                self.send("kick", &member.id, "", actions);
            }
            Question::Lead(member) if may_manage(view, &member.id) => {
                self.show(Mode::Roster);
                self.send("transfer", &member.id, "", actions);
            }
            _ => {}
        }
    }
}

const STAYS: &str = "ui.player_quests_stay_individual_shared_party_progress_stays_with_the_party";

/// The notice of an invitation: its title and words.
pub fn invited(from: &str, quests_key: &str) -> (String, String) {
    (
        t("party.invite_title", &[from]),
        t("party.invite_hint", &[quests_key]),
    )
}

/// `PickerLayout.canManageMember`.
fn may_manage(view: &View, member: &str) -> bool {
    let inside = |group: &Group| group.members.iter().any(|other| other.id == member);
    view.leads() && view.own != member && view.group.as_ref().is_some_and(inside)
}

fn explain(frame: &mut Frame, area: [f32; 4], words: &str) {
    if frame.hovers(area) {
        frame.tooltip(&[(words, super::common::WHITE)]);
    }
}

/// A player's face.
fn head(frame: &mut Frame, [x, y, size]: [f32; 3], id: &str) {
    frame.elements.push(MenuElement::SkinFace {
        x: x * frame.gs,
        y: y * frame.gs,
        size: size * frame.gs,
        uuid: id.to_owned(),
        tint: [1.0; 4],
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_give_way_to_the_name_and_the_pages() {
        // 1280x720 at a GUI scale of 3.
        let few = Layout::new(426.7, 240.0, 3, false);
        assert_eq!((few.w, few.h), (390.0, 216.0));
        assert_eq!((few.left, few.top), (18.0, 12.0));
        assert_eq!((few.rows, few.pages), (3, 1));
        let many = Layout::new(426.7, 240.0, 4, false);
        assert_eq!((many.rows, many.pages), (2, 2));
        let naming = Layout::new(426.7, 240.0, 0, true);
        assert_eq!((naming.rows, naming.pages), (2, 1));
        // However small, there is a row and a page.
        let tiny = Layout::new(60.0, 40.0, 9, true);
        assert_eq!((tiny.rows, tiny.pages), (1, 9));
    }

    #[test]
    fn only_a_leader_manages_and_only_others() {
        let json = r#"{"self":"a","party":{"name":"Us","leader":"a",
            "members":{"a":"Ann","b":"Ben"}}}"#;
        let said = crate::net::waybound::party::read(json, Instant::now());
        let Some(crate::net::waybound::party::Said::View(mut view)) = said else {
            panic!("{said:?}");
        };
        assert!(may_manage(&view, "b"));
        assert!(!may_manage(&view, "a"));
        assert!(!may_manage(&view, "c"));
        view.own = "b".to_owned();
        assert!(!may_manage(&view, "a"));
    }
}
