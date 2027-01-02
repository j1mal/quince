//! The quest book: Waybound's chapters, their quests on a map, and a quest's
//! tasks and rewards. The server decides everything; this shows its journal
//! and sends the clicks.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

use pomme_item::ItemStackData;
use serde_json::Value;

use super::common::{FONT_SIZE, LINE_HEIGHT};
use super::mod_screens::{Action, Frame, GRAY, GREEN, TITLE, YELLOW, name_of, stack};
use super::quest_board::t;
use super::text::TextSpan;
use crate::net::waybound::{self, Journal};

const SIDE_W: f32 = 124.0;
const DETAIL_W: f32 = 190.0;
const ROW_H: f32 = 18.0;
const NODE: f32 = 24.0;
const PANEL: [f32; 4] = [0.07, 0.08, 0.11, 0.92];
const BORDER: [f32; 4] = [0.35, 0.37, 0.45, 1.0];
/// The most quests, chapters, tasks or rewards taken from a server.
const MAX_ENTRIES: usize = 4096;

#[derive(Default)]
pub struct QuestBook {
    /// The journal version the rest was read from.
    version: u64,
    title: String,
    revision: i64,
    chapters: Vec<Chapter>,
    claims: Vec<Claim>,
    chapter: usize,
    selected: Option<String>,
    /// The map's middle, and its zoom.
    pan: (f32, f32),
    zoom: f32,
    dragged: Option<(f32, f32)>,
    side_scroll: f32,
    detail_scroll: f32,
    /// The option taken of each reward that has a choice, by its id.
    picks: BTreeMap<String, usize>,
    line: ClaimLine,
    /// The party window was asked for.
    pub to_party: bool,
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

struct Chapter {
    id: String,
    title: String,
    group: String,
    icon: Option<ItemStackData>,
    quests: Vec<Quest>,
}

struct Quest {
    id: String,
    title: String,
    text: String,
    at: (f32, f32),
    size: f32,
    icon: Option<ItemStackData>,
    complete: bool,
    /// The server couldn't hand the reward over and wants an operator to look.
    stuck: bool,
    unlocked: bool,
    optional: bool,
    cycle: i64,
    needs: Vec<String>,
    tasks: Vec<Task>,
    rewards: Vec<Reward>,
}

struct Task {
    id: String,
    label: String,
    icon: Option<ItemStackData>,
    progress: i64,
    count: i64,
    checkmark: bool,
}

struct Reward {
    id: String,
    label: String,
    icon: Option<ItemStackData>,
    /// What the player picks one of.
    choices: Vec<(String, Option<ItemStackData>)>,
}

/// Rewards the server has ready.
struct Claim {
    id: String,
    quest: String,
    revision: i64,
}

fn text(value: &Value, name: &str) -> String {
    let text = value.get(name).and_then(Value::as_str);
    text.unwrap_or_default().to_owned()
}

fn list<'a>(value: &'a Value, name: &str) -> impl Iterator<Item = &'a Value> {
    let list = value.get(name).and_then(Value::as_array);
    list.into_iter().flatten().take(MAX_ENTRIES)
}

fn flag(value: &Value, name: &str) -> bool {
    value.get(name).and_then(Value::as_bool).unwrap_or(false)
}

fn whole(value: &Value, name: &str) -> i64 {
    value.get(name).and_then(Value::as_i64).unwrap_or(0)
}

fn number(value: &Value, name: &str) -> f32 {
    let number = value.get(name).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    if number.is_finite() {
        number.clamp(-100_000.0, 100_000.0)
    } else {
        0.0
    }
}

fn icon(value: &Value) -> Option<ItemStackData> {
    let icon = value.get("appearance")?.get("icon")?;
    stack(icon.get("resource")?.as_str()?, 1)
}

fn task(value: &Value) -> Task {
    let kind = text(value, "type");
    let data = value.get("data").unwrap_or(&Value::Null);
    let kind = kind.strip_prefix("waybound:").unwrap_or(&kind);
    let item = text(data, "item");
    let entity = text(data, "entity");
    let mut label = text(value, "label");
    if label.is_empty() {
        label = match kind {
            "have" => {
                stack(&item, 1).map_or(item.clone(), |item| super::common::item_display_name(&item))
            }
            "item_tag" => format!("Any #{}", text(data, "tag")),
            "kill" => format!("Defeat {}", name_of("entity", &entity)),
            "observation_entity" => format!("Find {}", name_of("entity", &entity)),
            "dimension" => format!("Enter {}", name_of("dimension", &text(data, "dimension"))),
            "structure" => format!("Visit {}", name_of("structure", &text(data, "structure"))),
            "advancement" => name_of("advancement", &text(data, "advancement")),
            "checkmark" => "Click me!".to_owned(),
            other => other.replace('_', " "),
        };
    }
    let icon = icon(value)
        .or_else(|| stack(&item, 1))
        .or_else(|| stack(&format!("{entity}_spawn_egg"), 1))
        .or_else(|| {
            let fallback = match kind {
                "kill" => "iron_sword",
                "item_tag" => "chest",
                "observation_entity" => "spyglass",
                "dimension" | "structure" => "compass",
                "advancement" => "knowledge_book",
                _ => return None,
            };
            stack(fallback, 1)
        });
    Task {
        id: text(value, "id"),
        label,
        icon,
        progress: whole(value, "progress"),
        count: whole(data, "count").max(1),
        checkmark: kind == "checkmark",
    }
}

fn reward(value: &Value) -> Reward {
    let data = value.get("data").unwrap_or(&Value::Null);
    let id = text(value, "id");
    let choices = Vec::new();
    let count = whole(data, "count").clamp(1, 99_999);
    match text(value, "type").as_str() {
        "waybound:item" => {
            let item = stack(&text(data, "item"), 1);
            let name = item.as_ref().map(super::common::item_display_name);
            let mut label = format!("{count} x {}", name.unwrap_or_else(|| text(data, "item")));
            let bonus = whole(data, "random_bonus");
            if bonus > 0 {
                label.push_str(&format!(" (up to {bonus} more)"));
            }
            Reward {
                id,
                label,
                icon: item,
                choices,
            }
        }
        "waybound:levels" => Reward {
            id,
            label: format!("{} levels", whole(data, "levels")),
            icon: stack("experience_bottle", 1),
            choices,
        },
        "waybound:loot_table" => {
            let title = text(data, "title");
            let entries = list(data, "entries").filter_map(|entry| {
                let label = reward_name(entry.get("reward")?);
                (!label.is_empty()).then_some(label)
            });
            let entries: Vec<_> = entries.take(12).collect();
            let icon = icon(value).or_else(|| stack("chest", 1));
            if text(data, "mode") == "choice" {
                // The server knows an option by its place among all of them.
                let choices = list(data, "entries").map(|entry| {
                    let option = entry.get("reward").unwrap_or(&Value::Null);
                    let data = option.get("data").unwrap_or(&Value::Null);
                    (reward_name(option), stack(&text(data, "item"), 1))
                });
                return Reward {
                    id,
                    label: format!("{title}: pick one"),
                    icon,
                    choices: choices.collect(),
                };
            }
            Reward {
                id,
                label: format!("{title}: one of {}", entries.join(", ")),
                icon,
                choices,
            }
        }
        other => Reward {
            id,
            label: other.rsplit(':').next().unwrap_or(other).replace('_', " "),
            icon: icon(value).or_else(|| stack("chest", 1)),
            choices,
        },
    }
}

fn reward_name(value: &Value) -> String {
    let data = value.get("data").unwrap_or(&Value::Null);
    let item = stack(&text(data, "item"), 1);
    item.map_or(String::new(), |item| {
        let name = super::common::item_display_name(&item);
        format!("{} {name}", whole(data, "count").max(1))
    })
}

fn quest(value: &Value) -> Quest {
    let null = Value::Null;
    let position = value.get("position").unwrap_or(&null);
    let look = value.get("appearance").unwrap_or(&null);
    let needs = value.get("prerequisites").unwrap_or(&null);
    let tasks: Vec<Task> = list(value, "objectives").map(task).collect();
    let mut body = text(value, "subtitle");
    let description = text(value, "description");
    if !body.is_empty() && !description.is_empty() {
        body.push_str("\n\n");
    }
    body.push_str(&description);
    Quest {
        id: text(value, "id"),
        title: text(value, "title"),
        text: body,
        at: (number(position, "x"), number(position, "y")),
        size: number(look, "size").clamp(0.5, 4.0),
        icon: icon(value).or_else(|| tasks.iter().find_map(|task| task.icon.clone())),
        complete: flag(value, "complete"),
        stuck: text(value, "reward_status") == "review",
        unlocked: flag(value, "unlocked"),
        optional: flag(value, "optional"),
        cycle: whole(value, "cycle"),
        needs: list(needs, "quests")
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect(),
        rewards: list(value, "rewards").map(reward).collect(),
        tasks,
    }
}

impl Quest {
    fn node(&self, middle: (f32, f32), pan: (f32, f32), zoom: f32) -> [f32; 4] {
        let size = NODE * self.size * zoom;
        let x = middle.0 + (self.at.0 - pan.0) * zoom;
        let y = middle.1 + (self.at.1 - pan.1) * zoom;
        [x - size / 2.0, y - size / 2.0, size, size]
    }
}

impl QuestBook {
    /// Reads the journal again after it changed.
    fn refresh(&mut self, journal: &Journal) {
        if self.version == journal.version {
            return;
        }
        let first = self.chapters.is_empty();
        self.version = journal.version;
        let mut quests: HashMap<String, Vec<Quest>> = HashMap::new();
        let mut chapters = Vec::new();
        self.claims.clear();
        for section in journal.sections().values() {
            match section.get("kind").and_then(Value::as_str) {
                Some("quests") => {
                    for value in list(section, "values") {
                        quests
                            .entry(text(value, "type"))
                            .or_default()
                            .push(quest(value));
                    }
                }
                Some("types") => chapters.extend(list(section, "values").map(|value| {
                    Chapter {
                        id: text(value, "id"),
                        title: text(value, "title"),
                        group: value
                            .get("chapter_group")
                            .map_or(String::new(), |g| text(g, "title")),
                        icon: icon(value),
                        quests: Vec::new(),
                    }
                })),
                Some("claims") => self.claims.extend(
                    list(section, "values")
                        .filter(|value| text(value, "status") == "available")
                        .map(|value| Claim {
                            id: text(value, "id"),
                            quest: text(value, "quest"),
                            revision: whole(value, "revision"),
                        }),
                ),
                _ => {}
            }
        }
        for chapter in &mut chapters {
            chapter.quests = quests.remove(&chapter.id).unwrap_or_default();
        }
        if let Some(root) = journal.sections().get("header").and_then(|h| h.get("root")) {
            self.title = text(root, "title");
            self.revision = whole(root, "revision");
        }
        self.chapters = chapters;
        self.chapter = self.chapter.min(self.chapters.len().saturating_sub(1));
        if first {
            self.show_chapter(self.chapter);
        }
    }

    fn show_chapter(&mut self, index: usize) {
        self.chapter = index;
        self.selected = None;
        self.zoom = 1.0;
        let Some(chapter) = self.chapters.get(index) else {
            return;
        };
        let range = |of: fn(&Quest) -> f32| {
            let all = chapter.quests.iter().map(of);
            let (low, high) = all.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
            if low <= high { (low + high) / 2.0 } else { 0.0 }
        };
        self.pan = (range(|q| q.at.0), range(|q| q.at.1));
    }

    /// The options taken for `quest`; `None` until each choice has one.
    fn choices(&self, quest: &str) -> Option<String> {
        let mut quests = self.chapters.iter().flat_map(|chapter| &chapter.quests);
        let rewards = &quests.find(|other| other.id == quest)?.rewards;
        let choices = rewards.iter().filter(|reward| !reward.choices.is_empty());
        let picks: Option<BTreeMap<&str, usize>> = choices
            .map(|reward| Some((reward.id.as_str(), *self.picks.get(&reward.id)?)))
            .collect();
        serde_json::to_string(&picks?).ok()
    }

    fn claim(&self, claim: &Claim, actions: &mut Vec<Action>) {
        if let Some(choices) = self.choices(&claim.quest) {
            let claim = waybound::claim(&claim.id, claim.revision, &choices);
            actions.push(Action::Send(claim));
        }
    }

    /// Sends the next claim in line.
    fn ask(&mut self, journal: &mut Journal, actions: &mut Vec<Action>) {
        let now = Instant::now();
        for (id, result) in journal.answers.drain(..) {
            self.line.answered(&id, &result, now);
        }
        if let Some(id) = self.line.next(now) {
            match self.claims.iter().find(|claim| claim.id == id) {
                Some(claim) if self.choices(&claim.quest).is_some() => self.claim(claim, actions),
                // Nothing to ask, so no answer to wait for.
                _ => self.line.asked = None,
            }
        }
    }

    pub fn build(&mut self, frame: &mut Frame, journal: &mut Journal, actions: &mut Vec<Action>) {
        self.refresh(journal);
        self.ask(journal, actions);
        if self.chapters.is_empty() {
            let (x, y) = (frame.w / 2.0 - 90.0, frame.h / 2.0);
            frame.paragraph(x, y, 180.0, "This server has sent no quests.", TITLE);
            return;
        }
        self.side(frame);
        let selected = self.selected.take();
        let found = selected.as_ref().and_then(|id| {
            let chapter = self.chapters.get(self.chapter)?;
            chapter.quests.iter().position(|quest| quest.id == *id)
        });
        self.selected = found.and(selected);
        let detail = if found.is_some() { DETAIL_W } else { 0.0 };
        let map = [SIDE_W, 0.0, (frame.w - SIDE_W - detail).max(1.0), frame.h];
        let invitations = journal.parties.invitations(Instant::now());
        let label = match invitations {
            0 => t("ui.party", &[]),
            count => t("ui.party_invitation_count", &[&count.to_string()]),
        };
        let long = (frame.spans_width)(&[TextSpan::new(label.clone(), TITLE)], FONT_SIZE);
        let long = long.ceil() + 12.0;
        let party = [map[0] + map[2] - long - 4.0, 4.0, long, 20.0];
        // Before the map, which lies under it, takes the click.
        self.to_party = frame.clicks(party);
        self.map(frame, map);
        frame.button(party, &label, true);
        if let Some(index) = found {
            self.detail(frame, index, actions);
        }
    }

    fn side(&mut self, frame: &mut Frame) {
        let area = [0.0, 0.0, SIDE_W, frame.h];
        frame.panel(area, PANEL, BORDER);
        frame.text(6.0, 6.0, SIDE_W - 12.0, &self.title, TITLE);
        let foot = if self.claims.is_empty() { 0.0 } else { 26.0 };
        if !self.claims.is_empty() {
            let label = format!("Claim all ({})", self.claims.len());
            if frame.button([6.0, frame.h - 23.0, SIDE_W - 12.0, 20.0], &label, true) {
                for claim in &self.claims {
                    self.line.add(&claim.id);
                }
            }
        }
        let list = [1.0, 18.0, SIDE_W - 2.0, (frame.h - 19.0 - foot).max(1.0)];
        if frame.hovers(list) {
            self.side_scroll -= frame.pointer.scroll * ROW_H;
        }
        let mut height = 0.0;
        let mut open = None;
        let top = list[1] - self.side_scroll;
        frame.clipped(list, |frame| {
            let mut group = "";
            for (index, chapter) in self.chapters.iter().enumerate() {
                if chapter.group != group {
                    group = &chapter.group;
                    frame.text(6.0, top + height + 5.0, SIDE_W - 12.0, group, GRAY);
                    height += 15.0;
                }
                let row = [1.0, top + height, SIDE_W - 2.0, ROW_H];
                if index == self.chapter {
                    frame.rect(row, [1.0, 1.0, 1.0, 0.16]);
                } else if frame.hovers(row) {
                    frame.rect(row, [1.0, 1.0, 1.0, 0.08]);
                }
                if let Some(icon) = &chapter.icon {
                    frame.icon(5.0, row[1] + 3.0, 12.0, icon);
                }
                let done = chapter.quests.iter().filter(|quest| quest.complete).count();
                let count = format!("{done}/{}", chapter.quests.len());
                let color = if done == chapter.quests.len() {
                    GREEN
                } else {
                    GRAY
                };
                frame.text(20.0, row[1] + 5.0, SIDE_W - 58.0, &chapter.title, TITLE);
                frame.text(SIDE_W - 36.0, row[1] + 5.0, 35.0, &count, color);
                if frame.clicks(row) {
                    open = Some(index);
                }
                height += ROW_H;
            }
        });
        self.side_scroll = self.side_scroll.clamp(0.0, (height - list[3]).max(0.0));
        if let Some(index) = open {
            self.show_chapter(index);
        }
    }

    fn map(&mut self, frame: &mut Frame, area: [f32; 4]) {
        frame.panel(area, [0.04, 0.05, 0.08, 0.85], BORDER);
        let at = frame.pointer.at;
        if frame.hovers(area) && frame.pointer.scroll != 0.0 {
            self.zoom = (self.zoom * 1.15_f32.powf(frame.pointer.scroll)).clamp(0.4, 2.5);
        }
        if let Some(from) = self.dragged {
            self.pan.0 -= (at.0 - from.0) / self.zoom;
            self.pan.1 -= (at.1 - from.1) / self.zoom;
        }
        let middle = (area[0] + area[2] / 2.0, area[1] + area[3] / 2.0);
        let (pan, zoom) = (self.pan, self.zoom);
        let Some(chapter) = self.chapters.get(self.chapter) else {
            return;
        };
        let mut chosen = None;
        frame.clipped(area, |frame| {
            let places: HashMap<&str, &Quest> = chapter
                .quests
                .iter()
                .map(|quest| (quest.id.as_str(), quest))
                .collect();
            for quest in &chapter.quests {
                for from in quest.needs.iter().filter_map(|id| places.get(id.as_str())) {
                    let [ax, ay, aw, ah] = from.node(middle, pan, zoom);
                    let [bx, by, bw, bh] = quest.node(middle, pan, zoom);
                    let color = if from.complete {
                        [0.3, 0.75, 0.35, 0.9]
                    } else {
                        [0.5, 0.5, 0.55, 0.7]
                    };
                    line(
                        frame,
                        (ax + aw / 2.0, ay + ah / 2.0),
                        (bx + bw / 2.0, by + bh / 2.0),
                        color,
                    );
                }
            }
            for quest in &chapter.quests {
                let node = quest.node(middle, pan, zoom);
                let claimable = self.claims.iter().any(|claim| claim.quest == quest.id);
                let border = match quest {
                    _ if claimable => YELLOW,
                    quest if quest.complete => GREEN,
                    quest if quest.unlocked => [0.75, 0.8, 0.95, 1.0],
                    _ => [0.3, 0.3, 0.34, 1.0],
                };
                let chosen_one = self.selected.as_ref() == Some(&quest.id);
                let fill = if chosen_one || frame.hovers(node) {
                    [0.28, 0.31, 0.42, 1.0]
                } else {
                    [0.13, 0.14, 0.19, 1.0]
                };
                frame.panel(node, fill, border);
                if let Some(icon) = &quest.icon {
                    let size = node[2] * 2.0 / 3.0;
                    let inset = (node[2] - size) / 2.0;
                    frame.icon(node[0] + inset, node[1] + inset, size, icon);
                }
                if !quest.unlocked && !quest.complete {
                    frame.rect(node, [0.0, 0.0, 0.0, 0.55]);
                }
                if frame.hovers(node) {
                    let (state, color) = match quest {
                        _ if claimable => ("Reward ready", YELLOW),
                        quest if quest.complete => ("Complete", GREEN),
                        quest if quest.unlocked => ("In progress", GRAY),
                        _ => ("Locked: finish the quests before it", GRAY),
                    };
                    frame.tooltip(&[(&quest.title, TITLE), (state, color)]);
                }
                if frame.clicks(node) {
                    chosen = Some(quest.id.clone());
                }
            }
        });
        if chosen.is_some() {
            self.selected = chosen;
            self.detail_scroll = 0.0;
        }
        let grabs = frame.pointer.clicked && frame.hovers(area);
        let holds = frame.pointer.held && (self.dragged.is_some() || grabs);
        self.dragged = holds.then_some(at);
    }

    fn detail(&mut self, frame: &mut Frame, index: usize, actions: &mut Vec<Action>) {
        let area = [frame.w - DETAIL_W, 0.0, DETAIL_W, frame.h];
        frame.panel(area, PANEL, BORDER);
        let Some(quest) = self
            .chapters
            .get(self.chapter)
            .and_then(|c| c.quests.get(index))
        else {
            return;
        };
        let (x, w) = (area[0] + 7.0, DETAIL_W - 14.0);
        let claim = self.claims.iter().find(|claim| claim.quest == quest.id);
        let foot = [x, frame.h - 24.0, w, 20.0];
        match claim {
            Some(claim) => {
                let ready = self.choices(&quest.id).is_some();
                let label = if ready {
                    "Claim reward"
                } else {
                    "Pick a reward above"
                };
                if frame.button(foot, label, ready) {
                    self.line.add(&claim.id);
                }
            }
            None => {
                let label = match quest {
                    quest if quest.stuck => "Reward stuck: ask an operator",
                    quest if quest.complete => "Complete",
                    quest if quest.unlocked => "In progress",
                    _ => "Locked",
                };
                frame.button(foot, label, false);
            }
        }
        let body = [
            area[0] + 1.0,
            4.0,
            DETAIL_W - 2.0,
            (frame.h - 32.0).max(1.0),
        ];
        if frame.hovers(body) {
            self.detail_scroll -= frame.pointer.scroll * 2.0 * LINE_HEIGHT as f32;
        }
        let top = body[1] + 3.0 - self.detail_scroll;
        let mut y = top;
        let mut picked = None;
        frame.clipped(body, |frame| {
            y += frame.paragraph(x, y, w, &quest.title, TITLE) + 4.0;
            if quest.optional {
                y += frame.paragraph(x, y, w, "Optional", GRAY) + 2.0;
            }
            y += frame.paragraph(x, y, w, "Tasks", YELLOW) + 3.0;
            for task in &quest.tasks {
                let done = quest.complete || task.progress >= task.count;
                if let Some(icon) = &task.icon {
                    frame.item(x, y, icon);
                }
                let color = if done { GREEN } else { TITLE };
                let mut label = task.label.clone();
                if task.count > 1 {
                    label = format!("{label} ({}/{})", task.progress.min(task.count), task.count);
                }
                let height = if task.checkmark && !done {
                    if frame.button([x + 20.0, y, w - 20.0, 16.0], &label, quest.unlocked) {
                        actions.push(Action::Send(waybound::checkmark(
                            &quest.id,
                            &task.id,
                            self.revision,
                            quest.cycle,
                        )));
                    }
                    16.0
                } else {
                    frame.paragraph(x + 20.0, y + 4.0, w - 20.0, &label, color) + 4.0
                };
                y += height.max(17.0) + 2.0;
            }
            if !quest.rewards.is_empty() {
                y += 5.0;
                y += frame.paragraph(x, y, w, "Rewards", YELLOW) + 3.0;
            }
            for reward in &quest.rewards {
                if let Some(icon) = &reward.icon {
                    frame.item(x, y, icon);
                }
                let height = frame.paragraph(x + 20.0, y + 4.0, w - 20.0, &reward.label, TITLE);
                y += (height + 4.0).max(17.0) + 2.0;
                for (index, (label, icon)) in reward.choices.iter().enumerate() {
                    if let Some(icon) = icon {
                        frame.item(x + 8.0, y, icon);
                    }
                    let taken = self.picks.get(&reward.id) == Some(&index);
                    let label = if taken {
                        format!("> {label}")
                    } else {
                        label.clone()
                    };
                    if frame.button([x + 28.0, y, w - 28.0, 16.0], &label, claim.is_some()) {
                        picked = Some((reward.id.clone(), index));
                    }
                    y += 19.0;
                }
            }
            if !quest.text.is_empty() {
                y += 6.0;
                y += frame.paragraph(x, y, w, &quest.text, GRAY) + 8.0;
            }
        });
        if let Some((reward, index)) = picked {
            self.picks.insert(reward, index);
        }
        self.detail_scroll = self
            .detail_scroll
            .clamp(0.0, (y - top - body[3] + 8.0).max(0.0));
    }
}

/// A line of small squares.
fn line(frame: &mut Frame, from: (f32, f32), to: (f32, f32), color: [f32; 4]) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    if dx.abs() < 0.5 || dy.abs() < 0.5 {
        let (x, y) = (from.0.min(to.0), from.1.min(to.1));
        frame.rect([x - 0.5, y - 0.5, dx.abs() + 1.0, dy.abs() + 1.0], color);
        return;
    }
    let steps = dx.abs().max(dy.abs()).min(2000.0) as usize;
    for step in 0..=steps {
        let t = step as f32 / steps.max(1) as f32;
        frame.rect(
            [from.0 + dx * t - 0.5, from.1 + dy * t - 0.5, 1.0, 1.0],
            color,
        );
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
}
