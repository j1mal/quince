//! Waybound's guild window: joining, one's rank and the way to the next, and
//! choosing what one is best at. Laid out as the mod's `GuildScreen`; the
//! server decides everything.

use super::common::WHITE;
use super::mod_screens::{Action, Frame};
use super::quest_board::paint::{
    self, Face, INK, RULE, Sign, bar, button, colored, item, line, link, panel, rule, words_y,
};
use super::quest_board::t;
use super::quest_party::{BADGES, Party};
use crate::net::waybound::Journal;
use crate::net::waybound::guild::{Guild, Rank, guild_action};

const EDGE: f32 = 12.0;
/// A guess: the mod picks muted words by the panel's colour.
const MUTED: [f32; 4] = INK;
const ACCENT: [f32; 4] = [1.0, 0.8, 0.3, 1.0];
const LOCKED: [f32; 4] = [0.0, 0.0, 0.0, 0.4];
const BEHIND_LOCK: [f32; 4] = [0.0, 0.0, 0.0, 0.69];
const RARITIES: usize = 4;
/// What one can be best at, with its picture.
const SPECIALITIES: [(&str, &str); 4] = [
    ("combat", "minecraft:iron_sword"),
    ("gathering", "minecraft:wheat"),
    ("crafting", "minecraft:crafting_table"),
    ("exploration", "minecraft:compass"),
];

pub struct Window {
    /// The board this was opened at, packed; without one nothing can be
    /// decided here.
    hall: Option<i64>,
    asked: bool,
    choosing: bool,
    page: usize,
    /// The party, opened from here.
    party: Option<Party>,
    leaving: bool,
    /// The way to a board was asked for.
    pub to_board: bool,
}

/// Where everything is, for what there is to say.
#[derive(Debug, PartialEq)]
struct Layout {
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    /// Where the next rank stands, from the title on.
    target: f32,
    /// It has a line of its own, and all below is lower by this.
    extra: f32,
}

impl Layout {
    /// `title` has `room`; `target` is the next rank's width and `down` how far
    /// the words reach.
    fn new((sw, sh): (f32, f32), room: f32, title: f32, target: f32, down: f32) -> Self {
        let (sw, sh) = (sw.ceil(), sh.ceil());
        let w = (sw - 20.0).min(456.0);
        let beside = target <= 0.0 || title + 16.0 + target <= room;
        let extra = if beside { 0.0 } else { 20.0 };
        let h = (down + extra + 80.0).min(sh - 18.0);
        Self {
            left: ((sw - w) / 2.0).floor(),
            top: ((sh - h) / 2.0).floor(),
            w,
            h,
            target: if beside { title + 16.0 } else { 0.0 },
            extra,
        }
    }

    fn right(&self) -> f32 {
        self.left + self.w - EDGE
    }

    fn foot(&self) -> f32 {
        self.top + self.h - 31.0
    }
}

/// `PickerLayout.rankStrip`: where the first badge is, how far apart they are
/// and how wide.
fn strip(w: f32, count: usize) -> (f32, f32, f32) {
    let count = count.max(1) as f32;
    let step = ((w - 24.0) / count).floor().min(46.0);
    let wide = step - if step < 30.0 { 2.0 } else { 6.0 };
    let start = ((w - (count - 1.0) * step - wide) / 2.0).floor();
    (start, step, wide)
}

pub fn rank_name(id: &str) -> String {
    let key = format!("guild.rank.{id}");
    let name = t(&key, &[]);
    if name.ends_with(&key) {
        id.replace('_', " ")
    } else {
        name
    }
}

fn badge(rank: &Rank, at: usize) -> &str {
    rank.icon
        .as_deref()
        .unwrap_or(BADGES[at.min(BADGES.len() - 1)])
}

/// The toast for a new rank: its title, words and picture.
pub fn promoted(guild: &Guild) -> Option<(String, String, String)> {
    let rank = guild.own()?;
    let words = t("guild.promoted", &[&rank_name(&rank.id)]);
    let picture = badge(rank, guild.rank?).to_owned();
    Some((t("guild.title", &[]), words, picture))
}

fn counted(one: &str, more: &str, count: i64) -> String {
    t(if count == 1 { one } else { more }, &[&count.to_string()])
}

fn perks(rank: &Rank) -> String {
    let requests = counted(
        "guild.perk.active_one",
        "guild.perk.active",
        rank.active_requests,
    );
    let rerolls = counted("guild.perk.reroll", "guild.perk.rerolls", rank.rerolls);
    format!("{requests} - {rerolls}")
}

/// What `next` has that `own` hasn't.
fn unlocks(own: &Rank, next: &Rank) -> String {
    let what = if next.specialities > own.specialities {
        t("guild.speciality", &[])
    } else if next.active_requests > own.active_requests || next.rerolls > own.rerolls {
        perks(next)
    } else if next.rarity > own.rarity && (next.rarity as usize) < RARITIES {
        let rarity = t(
            &format!("request.rarity.{}", RARITY[next.rarity as usize]),
            &[],
        );
        t("guild.perk.rarity", &[&rarity])
    } else {
        return perks(next);
    };
    t("guild.unlocks", &[&what])
}

const RARITY: [&str; RARITIES] = ["common", "uncommon", "rare", "epic"];

impl Window {
    pub fn new(hall: Option<i64>) -> Self {
        Self {
            hall,
            asked: false,
            choosing: false,
            page: 0,
            party: None,
            leaving: false,
            to_board: false,
        }
    }

    pub fn wants_text(&self) -> bool {
        self.party.as_ref().is_some_and(Party::wants_text)
    }

    pub fn hall(&self) -> Option<i64> {
        self.hall
    }

    /// The party's window, if it is on top.
    pub fn party(&mut self) -> Option<&mut Party> {
        self.party.as_mut()
    }

    /// Escape: one step back.
    pub fn back(&mut self) {
        if let Some(party) = &mut self.party {
            party.back();
        } else if !std::mem::take(&mut self.choosing) {
            self.leaving = true;
        }
    }

    fn send(&self, operation: &str, target: &str, actions: &mut Vec<Action>) {
        let hall = self.hall.unwrap_or(0);
        actions.push(Action::Send(guild_action(operation, target, hall)));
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
        if !self.asked {
            self.asked = true;
            self.send("view", "", actions);
        }
        if let Some(party) = &mut self.party {
            let stays = party.build(frame, journal, actions);
            // It is the same guild that is behind it.
            if !stays || std::mem::take(&mut party.to_guild) {
                self.party = None;
            }
            return true;
        }
        if self.choosing {
            self.choose(frame, &journal.guild, actions);
        } else {
            self.card(frame, journal, actions);
        }
        !self.leaving
    }

    fn card(&mut self, frame: &mut Frame, journal: &Journal, actions: &mut Vec<Action>) {
        let guild = &journal.guild;
        let w = (frame.w.ceil() - 20.0).min(456.0);
        let party = t("ui.party", &[]);
        let mut room = w - 24.0;
        // The mod has it only for who came from the party's window.
        let party_button = self.hall.is_none();
        if party_button {
            room -= paint::button_width(frame, &party, 96.0, false) + 6.0;
        }
        let said = Said::of(guild);
        let title = t("guild.title", &[]);
        let notice = match said.notice.is_empty() {
            true => Vec::new(),
            false => frame.broken(&said.notice, w - 28.0),
        };
        let down = match notice.len() {
            0 => said.down,
            lines => said.notice_y + 14.0 * lines as f32,
        };
        let picture = if said.contracts { 20.0 } else { 0.0 };
        let target_w = match said.target.is_empty() {
            true => 0.0,
            false => paint::width(frame, &said.target) + picture,
        };
        let title_w = paint::width(frame, &title);
        let layout = Layout::new((frame.w, frame.h), room, title_w, target_w, down);
        let (left, top) = (layout.left, layout.top);
        panel(frame, [left, top, layout.w, layout.h]);
        if party_button
            && link(
                frame,
                (layout.right(), top + 8.0),
                96.0,
                &party,
                Face::Plain,
                true,
            )
            .1
        {
            self.party = Some(Party::new(journal.parties.version));
        }
        let title_y = words_y(top + 8.0, 20.0);
        line(frame, (left + EDGE, title_y), room, &title, 1.0, false);
        let y = top + layout.extra;
        let wide = layout.w - 2.0 * EDGE;
        if !said.target.is_empty() {
            let x = left + EDGE + layout.target;
            let most = match layout.extra > 0.0 {
                true => wide,
                false => room - layout.target,
            };
            if said.contracts {
                item(frame, x, y + 10.0, "minecraft:paper");
            }
            let at = (x + picture, words_y(y + 8.0, 20.0));
            line(frame, at, most - picture, &said.target, 1.0, false);
            let area = [x, y + 8.0, target_w.min(most), 20.0];
            if frame.hovers(area) {
                frame.tooltip(&[(&said.help, WHITE)]);
            }
        }
        rule(frame, [left + EDGE, y + 34.0, wide, 1.0], RULE);
        if let (Some(own), Some(at)) = (guild.own(), guild.rank) {
            item(frame, left + 13.0, y + 42.0, badge(own, at));
            let mut name = match guild.joined {
                true => rank_name(&own.id),
                false => t("guild.join", &[]),
            };
            for speciality in &guild.specialities {
                let speciality = t(&format!("guild.discipline.{speciality}"), &[]);
                name = format!("{name}  ·  {speciality}");
            }
            let at = (left + 36.0, y + 46.0);
            line(frame, at, layout.w - 50.0, &name, 1.0, false);
            let area = [left + 13.0, y + 42.0, layout.w - 26.0, 16.0];
            if !guild.joined && self.hall.is_none() && frame.hovers(area) {
                frame.tooltip(&[(&t("guild.go_to_hall", &[]), WHITE)]);
            }
            self.progress(frame, guild, [left + 14.0, y + 64.0, layout.w - 28.0]);
        }
        let badges_y = top + layout.h - 70.0;
        let mut notice_y = y + said.notice_y;
        for part in &notice {
            if notice_y + 9.0 > badges_y - 4.0 {
                break;
            }
            let at = (left + 14.0, notice_y);
            colored(frame, at, layout.w - 20.0, part, (MUTED, 1.0, false));
            notice_y += 14.0;
        }
        rule(frame, [left + EDGE, top + layout.h - 38.0, wide, 1.0], RULE);
        self.footer(frame, guild, &layout, actions);
        badges(frame, guild, (left, badges_y), layout.w);
    }

    /// The points, and how far they are from the next rank.
    fn progress(&self, frame: &mut Frame, guild: &Guild, [x, y, w]: [f32; 3]) {
        if !guild.joined {
            return;
        }
        let points = guild.points.to_string();
        if let Some(next) = guild.next() {
            let words = t("guild.points", &[&points, &next.points.to_string()]);
            line(frame, (x, y), w, &words, 1.0, false);
            let done = guild.points as f32 / next.points.max(1) as f32;
            bar(frame, (x, y + 13.0), w, done);
        } else {
            let words = t("guild.top_rank", &[&points]);
            colored(frame, (x, y), w, &words, (ACCENT, 1.0, false));
        }
    }

    fn footer(
        &mut self,
        frame: &mut Frame,
        guild: &Guild,
        layout: &Layout,
        actions: &mut Vec<Action>,
    ) {
        let (y, mut right) = (layout.foot(), layout.right());
        let back = [layout.left + EDGE, y, 20.0, 20.0];
        let look = Face::Sign(Sign::Back);
        if button(frame, back, &t("ui.back", &[]), look, true) {
            self.back();
        }
        let Some(own) = guild.own() else {
            return;
        };
        if !guild.joined {
            let most = (layout.w - 58.0).min(146.0);
            let (label, look) = (t("guild.join", &[]), Face::Item("minecraft:writable_book"));
            if self.hall.is_some() && link(frame, (right, y), most, &label, look, true).1 {
                self.send("join", "", actions);
            }
            return;
        }
        if guild.trial_ready && layout.w > 245.0 {
            let most = (layout.w - 194.0).min(94.0);
            let label = t("guild.show_board", &[]);
            let clicked;
            (right, clicked) = link(frame, (right, y), most, &label, Face::Plain, true);
            self.to_board |= clicked;
        }
        if own.specialities > 0 {
            let most = (right - layout.left - 36.0).min(138.0);
            let (label, look) = (t("guild.speciality", &[]), Face::Item("minecraft:emerald"));
            if link(frame, (right, y), most, &label, look, true).1 {
                self.choosing = true;
                self.page = 0;
            }
        }
    }

    /// The page that chooses what one is best at, a `CreatorPage`.
    fn choose(&mut self, frame: &mut Frame, guild: &Guild, actions: &mut Vec<Action>) {
        const ROW: f32 = 32.0;
        let (sw, sh) = (frame.w.ceil(), frame.h.ceil());
        let w = (sw - 24.0).min(472.0);
        let tall = (sh - 24.0).min(540.0);
        let columns = if w - 24.0 < 364.0 { 1 } else { 2 };
        let cell = ((w - 24.0 - (columns as f32 - 1.0) * 16.0) / columns as f32).floor();
        let rows = ((tall - 104.0) / ROW).floor().max(1.0) as usize;
        // Away from a board the last cell says where to go.
        let count = SPECIALITIES.len() + usize::from(self.hall.is_none());
        let pages = count.div_ceil(rows * columns);
        self.page = self.page.min(pages - 1);
        let first = self.page * rows * columns;
        let shown = (count.min(rows * columns)).div_ceil(columns);
        let h = tall.min(104.0 + ROW * shown as f32);
        let (left, top) = (((sw - w) / 2.0).floor(), ((sh - h) / 2.0).floor());
        panel(frame, [left, top, w, h]);

        let title = t("guild.choose_speciality", &[]);
        let inset = ((w - 48.0 - paint::width(frame, &title)) / 2.0)
            .floor()
            .max(0.0);
        let x = left + EDGE + inset;
        item(frame, x, top + 9.0, "minecraft:emerald");
        line(frame, (x + 24.0, top + 14.0), w - 48.0, &title, 1.0, false);
        let wide = w - 2.0 * EDGE;
        rule(frame, [left + EDGE, top + 30.0, wide, 1.0], RULE);
        rule(frame, [left + EDGE, top + h - 38.0, wide, 1.0], RULE);

        let label = |id: &str| {
            let name = t(&format!("guild.discipline.{id}"), &[]);
            format!("{name}  +{}%", guild.bonus)
        };
        let labels = SPECIALITIES.map(|(id, _)| label(id));
        let mut long = 148.0_f32;
        for label in &labels {
            // With room for the sign of a chosen one.
            long = long.max(paint::button_width(frame, label, wide, true) + 20.0);
        }
        let long = long.min(cell);
        for at in 0..(count - first).min(rows * columns) {
            let (column, row) = (at % columns, at / columns);
            let x = left + EDGE + column as f32 * (cell + 16.0);
            let y = top + 40.0 + ROW * row as f32;
            let here = SPECIALITIES.iter().zip(&labels).nth(first + at);
            let Some(((id, picture), label)) = here else {
                let words = frame.broken(&t("guild.go_to_hall", &[]), cell);
                for (row, part) in words.iter().take(3).enumerate() {
                    let at = (x, y + 10.0 * row as f32);
                    colored(frame, at, cell + 8.0, part, (MUTED, 1.0, false));
                }
                continue;
            };
            let rect = [x + ((cell - long) / 2.0).floor(), y + 6.0, long, 20.0];
            let has = guild.specialities.iter().any(|own| own == id);
            let clicked = button(frame, rect, label, Face::Item(picture), true);
            if has {
                Sign::Accept.draw(frame, rect[0] + long - 20.0, y + 11.0, paint::GREEN);
            }
            if frame.hovers(rect) {
                let help = t(&format!("guild.discipline.{id}.text"), &[]);
                frame.tooltip(&[(&help, WHITE)]);
            }
            if clicked && self.hall.is_some() {
                let operation = if has { "leave_speciality" } else { "choose" };
                self.send(operation, id, actions);
                self.choosing = false;
            }
        }
        let y = top + h - 32.0;
        if pages > 1 {
            let (before, after) = (self.page > 0, self.page + 1 < pages);
            let look = Face::Sign(Sign::Earlier);
            if button(frame, [left + EDGE, y, 24.0, 20.0], "<", look, before) {
                self.page -= 1;
            }
            let look = Face::Sign(Sign::Later);
            if button(frame, [left + EDGE + 28.0, y, 24.0, 20.0], ">", look, after) {
                self.page += 1;
            }
        }
        let done = t("ui.done", &[]);
        let most = (w - 24.0).min(80.0);
        if link(frame, (left + w - EDGE, y), most, &done, Face::Plain, true).1 {
            self.choosing = false;
        }
    }
}

/// `GuildScreen.measureCard`: the words a state of things comes with.
struct Said {
    target: String,
    help: String,
    /// The target has the contracts left in front.
    contracts: bool,
    notice: String,
    notice_y: f32,
    /// How far down the rest reaches.
    down: f32,
}

impl Said {
    fn of(guild: &Guild) -> Self {
        let mut said = Self {
            target: String::new(),
            help: String::new(),
            contracts: false,
            notice: String::new(),
            notice_y: 0.0,
            down: 75.0,
        };
        let Some(own) = guild.own() else {
            said.notice = t("guild.unavailable", &[]);
            said.notice_y = 46.0;
            return said;
        };
        if !guild.joined {
            said.notice = t("guild.join_text", &[]);
            said.notice_y = 66.0;
            return said;
        }
        let Some(next) = guild.next() else {
            return said;
        };
        let name = rank_name(&next.id);
        let (done, needed) = (guild.contracts.to_string(), next.contracts.to_string());
        said.contracts = guild.contracts < next.contracts;
        said.target = t("guild.rank_target", &[&name]);
        said.help = t("guild.next", &[&name]);
        if said.contracts {
            said.target = format!("{done}/{needed}   {}", said.target);
            said.help += &format!("\n{}", t("guild.contracts", &[&done, &needed]));
        }
        said.help += &format!("\n{}", unlocks(own, next));
        said.down = 88.0;
        if guild.trial_ready {
            said.notice = t("guild.trial_ready", &[&name]);
            said.notice_y = 94.0;
        }
        said
    }
}

/// Every rank's badge, those not reached yet with a lock.
fn badges(frame: &mut Frame, guild: &Guild, (left, y): (f32, f32), w: f32) {
    let (start, step, wide) = strip(w, guild.ranks.len());
    let own = guild.rank.unwrap_or(0);
    for (at, rank) in guild.ranks.iter().enumerate() {
        let x = left + start + step * at as f32;
        let rect = [x, y, wide, 22.0];
        paint::face(frame, rect, true);
        if at > own {
            frame.rect([x + 1.0, y + 1.0, wide - 2.0, 20.0], LOCKED);
        }
        item(
            frame,
            x + ((wide - 16.0) / 2.0).floor(),
            y + 3.0,
            badge(rank, at),
        );
        if at == own {
            let (x, y, w, h) = (x + 1.0, y + 1.0, wide - 2.0, 20.0);
            frame.rect([x, y, w, 1.0], WHITE);
            frame.rect([x, y + h - 1.0, w, 1.0], WHITE);
            frame.rect([x, y + 1.0, 1.0, h - 2.0], WHITE);
            frame.rect([x + w - 1.0, y + 1.0, 1.0, h - 2.0], WHITE);
        } else if at > own {
            frame.rect([x + wide - 11.0, y + 10.0, 10.0, 11.0], BEHIND_LOCK);
            Sign::Lock.draw(frame, x + wide - 9.0, y + 12.0, WHITE);
        }
        if frame.hovers(rect) {
            let name = rank_name(&rank.id);
            let name = match guild.joined && at == own + 1 {
                true => t("guild.next", &[&name]),
                false => name,
            };
            let of = |own: i64, needed: i64| [own.to_string(), needed.to_string()];
            let [own, needed] = of(guild.points, rank.points);
            let points = t("guild.points", &[&own, &needed]);
            let [own, needed] = of(guild.contracts, rank.contracts);
            let contracts = t("guild.contracts", &[&own, &needed]);
            let lines = [name, points, contracts, perks(rank)];
            frame.tooltip(&lines.each_ref().map(|line| (line.as_str(), WHITE)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_is_as_high_as_what_it_says() {
        // 1280x720 at a GUI scale of 3, as the real client shows one who
        // hasn't joined.
        let card = Layout::new((426.7, 240.0), 337.0, 93.0, 0.0, 80.0);
        assert_eq!((card.left, card.top), (10.0, 40.0));
        assert_eq!((card.w, card.h), (407.0, 160.0));
        // A long next rank gets its own line.
        let long = Layout::new((220.0, 240.0), 130.0, 93.0, 90.0, 88.0);
        assert_eq!((long.target, long.extra), (0.0, 20.0));
        assert_eq!(long.h, 188.0);
    }

    #[test]
    fn badges_are_centred_and_shrink() {
        assert_eq!(strip(407.0, 7), (45.0, 46.0, 40.0));
        let (start, step, wide) = strip(200.0, 7);
        assert_eq!((step, wide), (25.0, 23.0));
        assert!(start >= 12.0);
        // However many, or none.
        assert!(strip(200.0, 0).2 > 0.0);
    }

    #[test]
    fn what_is_said_follows_the_rank() {
        let rank = |id: &str, contracts| Rank {
            id: id.to_owned(),
            contracts,
            ..Default::default()
        };
        let mut guild = Guild::default();
        assert_eq!(Said::of(&guild).notice_y, 46.0);
        guild.ranks = vec![rank("novice", 0), rank("apprentice", 5)];
        guild.rank = Some(0);
        assert_eq!(Said::of(&guild).notice_y, 66.0);
        guild.joined = true;
        guild.contracts = 3;
        let said = Said::of(&guild);
        assert!(said.contracts && said.target.starts_with("3/5"));
        guild.contracts = 5;
        guild.trial_ready = true;
        let said = Said::of(&guild);
        assert!(!said.contracts && said.notice_y == 94.0);
        guild.rank = Some(1);
        assert!(Said::of(&guild).target.is_empty());
    }
}
