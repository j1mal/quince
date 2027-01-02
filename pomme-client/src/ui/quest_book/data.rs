//! What the server's journal says, read into chapters and quests.

use std::collections::HashMap;

use pomme_item::ItemStackData;
use pomme_registry::Registry;
use serde_json::Value;

use super::shapes::Shape;
use crate::net::waybound::Journal;
use crate::net::waybound::requests::Request;
use crate::recipe::ItemTags;
use crate::resources::ResourceId;
use crate::ui::common::item_display_name;
use crate::ui::mod_screens::stack;
use crate::ui::quest_board::{self, t, ui};

/// The most quests, chapters, tasks or rewards taken from a server.
const MAX_ENTRIES: usize = 4096;
/// The most items a tile goes through.
const MAX_ICONS: usize = 64;
/// The chapter made of the requests the player has taken on.
pub const BOARD: &str = "@waybound/quest_board";

pub struct Chapter {
    pub id: String,
    pub title: String,
    /// The id and the title of the heading it is under.
    pub group: Option<(String, String)>,
    pub icon: Option<ItemStackData>,
    pub images: Vec<Image>,
}

/// A picture on a chapter's map.
pub struct Image {
    pub texture: String,
    pub rect: [f32; 4],
}

impl Image {
    pub fn file(&self) -> Option<ResourceId> {
        let whole = ("minecraft", self.texture.as_str());
        let (namespace, path) = self.texture.split_once(':').unwrap_or(whole);
        ResourceId::from_parts(namespace, path).ok()
    }
}

pub struct Quest {
    pub id: String,
    pub chapter: String,
    pub title: String,
    pub subtitle: String,
    pub description: String,
    pub at: (f32, f32),
    pub size: f32,
    pub shape: Shape,
    pub icon_scale: f32,
    /// One after the other.
    pub icons: Vec<ItemStackData>,
    pub complete: bool,
    /// What became of its rewards.
    pub status: String,
    pub unlocked: bool,
    pub cycle: i64,
    pub difficulty: String,
    pub length: String,
    pub ownership: String,
    pub needs: Needs,
    /// Its lines only show when it is pointed at.
    pub hides_needs: bool,
    pub hides_unlocks: bool,
    pub tasks: Vec<Task>,
    pub rewards: Vec<Reward>,
}

#[derive(Default)]
pub struct Needs {
    pub quests: Vec<String>,
    pub mode: String,
    pub least: i64,
    pub undisclosed: bool,
}

pub struct Task {
    pub id: String,
    pub label: String,
    pub icons: Vec<ItemStackData>,
    pub progress: i64,
    pub count: i64,
    pub checkmark: bool,
}

pub struct Reward {
    pub id: String,
    pub label: String,
    pub icon: Option<ItemStackData>,
    /// What the player picks one of.
    pub choices: Vec<(String, Option<ItemStackData>)>,
}

/// Rewards the server has ready.
pub struct Claim {
    pub id: String,
    pub quest: String,
    pub title: String,
    pub revision: i64,
    pub rewards: Vec<Reward>,
}

#[derive(Default)]
pub struct Book {
    pub revision: i64,
    pub pack: String,
    pub chapters: Vec<Chapter>,
    /// Those of all chapters, in the server's order.
    pub quests: Vec<Quest>,
    pub claims: Vec<Claim>,
    pub pins: Vec<String>,
}

pub fn text(value: &Value, name: &str) -> String {
    let text = value.get(name).and_then(Value::as_str);
    text.unwrap_or_default().to_owned()
}

fn list<'a>(value: &'a Value, name: &str) -> impl Iterator<Item = &'a Value> {
    let list = value.get(name).and_then(Value::as_array);
    list.into_iter().flatten().take(MAX_ENTRIES)
}

fn strings(value: &Value, name: &str) -> Vec<String> {
    let strings = list(value, name).filter_map(Value::as_str);
    strings.map(str::to_owned).collect()
}

fn flag(value: &Value, name: &str) -> bool {
    value.get(name).and_then(Value::as_bool).unwrap_or(false)
}

fn whole(value: &Value, name: &str) -> i64 {
    value.get(name).and_then(Value::as_i64).unwrap_or(0)
}

fn number(value: &Value, name: &str) -> Option<f32> {
    let number = value.get(name).and_then(Value::as_f64)? as f32;
    number
        .is_finite()
        .then(|| number.clamp(-100_000.0, 100_000.0))
}

fn icon(value: &Value) -> Option<ItemStackData> {
    let icon = value.get("appearance")?.get("icon")?;
    stack(icon.get("resource")?.as_str()?, 1)
}

/// `TargetNames.readable`: the words of an id.
fn readable(id: &str) -> String {
    let path = id.split_once(':').map_or(id, |(_, path)| path);
    let mut words = String::new();
    let mut before = ' ';
    for letter in path.chars() {
        let parts = matches!(letter, '_' | '-' | '.' | '/' | '\\') || letter.is_whitespace();
        let camel = letter.is_ascii_uppercase() && before.is_ascii_alphanumeric();
        if !words.is_empty() && before != ' ' && (parts || camel && !before.is_ascii_uppercase()) {
            words.push(' ');
        }
        if !parts {
            match words.ends_with(' ') || words.is_empty() {
                true => words.extend(letter.to_uppercase()),
                false => words.push(letter),
            }
        }
        before = if parts { ' ' } else { letter };
    }
    words.trim_end().to_owned()
}

/// `TargetNames.name`.
fn named(kind: &str, id: &str) -> String {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let path = path.replace('/', ".");
    let key = match kind {
        "advancement" if namespace == "minecraft" => format!("advancements.{path}.title"),
        "advancement" => format!("advancements.{namespace}.{path}.title"),
        _ => format!("{kind}.{namespace}.{path}"),
    };
    crate::lang::translate(&key).map_or_else(|| readable(id), str::to_owned)
}

/// `ItemTagNames`: a tag's own name, or what its id says: `ingots/iron` are
/// iron ingots.
fn tag_name(tag: &str) -> String {
    const KINDS: [&str; 17] = [
        "ingots",
        "nuggets",
        "gems",
        "dusts",
        "ores",
        "rods",
        "plates",
        "gears",
        "blocks",
        "storage_blocks",
        "raw_materials",
        "tools",
        "armors",
        "seeds",
        "crops",
        "logs",
        "planks",
    ];
    let key = format!("tag.item.{}", tag.replace([':', '/'], "."));
    if let Some(name) = crate::lang::translate(&key) {
        return name.to_owned();
    }
    let path = tag.split_once(':').map_or(tag, |(_, path)| path);
    match path.split_once('/') {
        Some(("food" | "foods", rest)) => readable(rest),
        Some((kind, rest)) if KINDS.contains(&kind) => readable(&format!("{rest}_{kind}")),
        _ if path == "fishes" => readable("fish"),
        _ => readable(path),
    }
}

fn tagged(tag: &str, tags: &ItemTags) -> Vec<ItemStackData> {
    let known = tags.ordered(tag).unwrap_or_default().iter();
    let items = known.filter_map(|id| pomme_registry::builtin::ItemKind::from_u32(*id));
    items
        .take(MAX_ICONS)
        .map(|kind| ItemStackData::new(kind, 1))
        .collect()
}

fn task(value: &Value, tags: &ItemTags) -> Task {
    let kind = text(value, "type");
    let data = value.get("data").unwrap_or(&Value::Null);
    let kind = kind.strip_prefix("waybound:").unwrap_or(&kind);
    let item = text(data, "item");
    let tag = text(data, "tag");
    let consumes = flag(data, "consume");
    let any_tag = || {
        let name = tag_name(&tag);
        match consumes {
            true => ui("submit_item", "Submit %s", &[&name]),
            false => ui("any_item_tag", "Any %s", &[&name]),
        }
    };
    let given = text(value, "label");
    // What an importer wrote for want of a name.
    let automatic = given.is_empty() || given == format!("Any #{tag}");
    let about = |field: &str, kind_of: &str| {
        let name = named(kind_of, &text(data, field));
        format!("{}: {name}", t(&format!("objective.{kind}.label"), &[]))
    };
    let label = match kind {
        "item_tag" if automatic => any_tag(),
        _ if !given.is_empty() => given,
        "have" | "craft" => {
            let name = stack(&item, 1).map_or(item.clone(), |item| item_display_name(&item));
            match kind {
                "craft" => ui("craft_target", "Craft %s", &[&name]),
                _ if consumes => ui("submit_item", "Submit %s", &[&name]),
                _ => ui("collect_item", "Collect %s", &[&name]),
            }
        }
        "kill" => about("entity", "entity"),
        _ if data.get("observation_rule").is_some() => {
            let rule = data.get("observation_rule").unwrap_or(&Value::Null);
            let ticks = match whole(rule, "ticks") {
                ticks if ticks > 0 => {
                    ui("observation_duration", " (%s ticks)", &[&ticks.to_string()])
                }
                _ => String::new(),
            };
            ui("observe", "Observe: %s%s", &[&text(rule, "target"), &ticks])
        }
        "observation_entity" => about("entity", "entity"),
        "dimension" => about("dimension", "dimension"),
        "structure" => about("structure", "structure"),
        "biome" => about("biome", "biome"),
        "advancement" => about("advancement", "advancement"),
        other => t(&format!("objective.{other}.label"), &[]),
    };
    let label = match flag(value, "optional") {
        true => format!("{} {label}", ui("optional", "Optional:", &[])),
        false => label,
    };
    let fallback = match kind {
        "kill" => "iron_sword",
        "item_tag" => "chest",
        "checkmark" => "lever",
        "observation_entity" => "spyglass",
        "dimension" | "structure" | "biome" | "location" => "compass",
        "advancement" => "knowledge_book",
        _ => "experience_bottle",
    };
    let one = icon(value).or_else(|| stack(&item, 1));
    let mut icons: Vec<_> = one.into_iter().collect();
    if icons.is_empty() && !tag.is_empty() {
        icons = tagged(&tag, tags);
    }
    if icons.is_empty() {
        let others = strings(data, "alternatives").into_iter();
        icons.extend(others.take(MAX_ICONS).filter_map(|name| stack(&name, 1)));
    }
    if icons.is_empty() {
        icons.extend(stack(fallback, 1));
    }
    Task {
        id: text(value, "id"),
        label,
        icons,
        progress: whole(value, "progress"),
        count: whole(data, "count").max(1),
        checkmark: kind == "checkmark",
    }
}

fn reward(value: &Value) -> Reward {
    let data = value.get("data").unwrap_or(&Value::Null);
    let id = text(value, "id");
    let given = text(value, "label");
    let named = |label: String| {
        if given.is_empty() {
            label
        } else {
            given.clone()
        }
    };
    let plain = |label: String, icon: Option<ItemStackData>| Reward {
        id: id.clone(),
        label: named(label),
        icon,
        choices: Vec::new(),
    };
    match text(value, "type").as_str() {
        "waybound:item" => {
            let item = stack(&text(data, "item"), 1);
            plain(item_reward(value), icon(value).or(item))
        }
        "waybound:levels" => {
            let levels = whole(data, "levels").to_string();
            plain(t("xp_levels", &[&levels]), stack("experience_bottle", 1))
        }
        "waybound:xp" => {
            let points = whole(data, "points").to_string();
            plain(t("xp", &[&points]), stack("experience_bottle", 1))
        }
        "waybound:loot_table" => {
            let icon = icon(value).or_else(|| stack("chest", 1));
            let title = text(data, "title");
            if text(data, "mode") != "choice" {
                let title = match title.trim() {
                    "" => ui("loot_table", "Loot table", &[]),
                    _ => title,
                };
                return plain(title, icon);
            }
            let title = match title.trim() {
                "" => ui("choose_a_reward", "Choose a reward", &[]),
                _ => title,
            };
            // The server knows an option by its place among all of them.
            let choices = list(data, "entries").map(|entry| {
                let option = entry.get("reward").unwrap_or(&Value::Null);
                let data = option.get("data").unwrap_or(&Value::Null);
                (item_reward(option), stack(&text(data, "item"), 1))
            });
            Reward {
                label: named(title),
                icon,
                choices: choices.collect(),
                id,
            }
        }
        "waybound:command" => plain(
            ui("server_command", "Server command", &[]),
            stack("command_block", 1),
        ),
        other => plain(
            other.rsplit(':').next().unwrap_or(other).replace('_', " "),
            icon(value).or_else(|| stack("chest", 1)),
        ),
    }
}

/// `8 x Cabbage Seeds`, or `16-24 x …` where chance adds some.
fn item_reward(value: &Value) -> String {
    let data = value.get("data").unwrap_or(&Value::Null);
    let item = text(data, "item");
    let name = stack(&item, 1).map_or(item, |item| item_display_name(&item));
    let count = whole(data, "count").max(1);
    let bonus = whole(data, "random_bonus");
    let count = match bonus > 0 {
        true => format!("{count}-{}", count.saturating_add(bonus)),
        false => count.to_string(),
    };
    format!("{}{name}", ui("x", "%s x ", &[&count]))
}

pub(super) fn quest(value: &Value, tags: &ItemTags) -> Quest {
    let null = Value::Null;
    let position = value.get("position").unwrap_or(&null);
    let look = value.get("appearance").unwrap_or(&null);
    let needs = value.get("prerequisites").unwrap_or(&null);
    let tasks: Vec<Task> = list(value, "objectives")
        .map(|value| task(value, tags))
        .collect();
    let mut icons: Vec<_> = icon(value).into_iter().collect();
    if icons.is_empty() {
        // Those of all its tasks take turns.
        let all = tasks.iter().flat_map(|task| &task.icons);
        icons.extend(all.take(MAX_ICONS).cloned());
    }
    Quest {
        id: text(value, "id"),
        chapter: text(value, "type"),
        title: text(value, "title"),
        subtitle: text(value, "subtitle"),
        description: text(value, "description"),
        at: (
            number(position, "x").unwrap_or(0.0),
            number(position, "y").unwrap_or(0.0),
        ),
        size: number(look, "size").unwrap_or(1.0).clamp(0.25, 8.0),
        shape: Shape::of(&text(look, "shape")),
        icon_scale: number(look, "icon_scale").unwrap_or(1.0).clamp(0.1, 4.0),
        icons,
        complete: flag(value, "complete"),
        status: text(value, "reward_status"),
        unlocked: flag(value, "unlocked"),
        cycle: whole(value, "cycle"),
        difficulty: text(value, "difficulty"),
        length: text(value, "length"),
        ownership: text(value, "ownership"),
        needs: Needs {
            quests: strings(needs, "quests"),
            mode: text(needs, "mode"),
            least: whole(needs, "minimum"),
            undisclosed: flag(needs, "undisclosed"),
        },
        hides_needs: flag(look, "hide_dependency_lines"),
        hides_unlocks: flag(look, "hide_dependent_lines"),
        rewards: list(value, "rewards").map(reward).collect(),
        tasks,
    }
}

fn chapter(value: &Value) -> Chapter {
    let group = value.get("chapter_group");
    let tree = value.get("tree").unwrap_or(&Value::Null);
    let images = list(tree, "images").filter_map(|image| {
        let side = |name: &str| number(image, name);
        let rect = [
            side("x")?,
            side("y")?,
            side("display_width").or_else(|| side("width"))?.max(1.0),
            side("display_height").or_else(|| side("height"))?.max(1.0),
        ];
        let texture = text(image, "resource");
        (!texture.is_empty()).then_some(Image { texture, rect })
    });
    Chapter {
        id: text(value, "id"),
        title: text(value, "title"),
        group: group.map(|group| (text(group, "id"), text(group, "title"))),
        icon: icon(value),
        images: images.collect(),
    }
}

impl Book {
    pub fn read(journal: &Journal, tags: &ItemTags) -> Self {
        let mut book = Self::default();
        let mut order: HashMap<String, usize> = HashMap::new();
        for section in journal.sections().values() {
            let values = || list(section, "values");
            match section.get("kind").and_then(Value::as_str) {
                Some("quests") => {
                    let room = MAX_ENTRIES.saturating_sub(book.quests.len());
                    let quests = values().take(room).map(|value| quest(value, tags));
                    book.quests.extend(quests);
                }
                Some("types") => book.chapters.extend(values().map(chapter)),
                Some("quest_order") => {
                    let ids = values().filter_map(Value::as_str);
                    order.extend(ids.enumerate().map(|(at, id)| (id.to_owned(), at)));
                }
                Some("claims") => {
                    let ready = values().filter(|value| text(value, "status") == "available");
                    book.claims.extend(ready.map(|value| Claim {
                        id: text(value, "id"),
                        quest: text(value, "quest"),
                        title: text(value, "title"),
                        revision: whole(value, "revision"),
                        rewards: list(value, "rewards").map(reward).collect(),
                    }));
                }
                _ => {}
            }
        }
        book.quests
            .sort_by_key(|quest| order.get(&quest.id).copied().unwrap_or(usize::MAX));
        if let Some(root) = journal.sections().get("header").and_then(|h| h.get("root")) {
            book.revision = whole(root, "revision");
            book.pack = text(root, "pack");
            let tracker = root.get("tracker").unwrap_or(&Value::Null);
            book.pins = strings(tracker, "pins");
        }
        let taken: Vec<&Request> = (journal.requests.active.iter())
            .filter(|request| !request.expired)
            .collect();
        if !taken.is_empty() {
            book.chapters.insert(
                0,
                Chapter {
                    id: BOARD.to_owned(),
                    title: t("request.board", &[]),
                    group: None,
                    icon: stack("waybound:quest_board", 1),
                    images: Vec::new(),
                },
            );
            let notes = (taken.iter().enumerate()).map(|(at, request)| note(at, request));
            book.quests.splice(0..0, notes);
        }
        book
    }

    pub fn quest(&self, id: &str) -> Option<&Quest> {
        self.quests.iter().find(|quest| quest.id == id)
    }

    /// The quest's rewards are there for the taking.
    pub fn claim_of(&self, quest: &str) -> Option<&Claim> {
        self.claims.iter().find(|claim| claim.quest == quest)
    }

    pub fn of_chapter<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Quest> {
        self.quests.iter().filter(move |quest| quest.chapter == id)
    }

    /// `JournalBookmarks.preferred`: the one to look at first.
    pub fn preferred<'a>(&'a self, chapter: &'a str) -> Option<&'a Quest> {
        let all = || self.of_chapter(chapter);
        all()
            .find(|quest| self.claim_of(&quest.id).is_some())
            .or_else(|| all().find(|quest| quest.unlocked && !quest.complete))
            .or_else(|| all().next())
    }

    /// How many of a chapter's quests are done, and how many it has.
    pub fn count(&self, chapter: &str) -> (usize, usize) {
        let all = self.of_chapter(chapter);
        all.fold((0, 0), |(done, count), quest| {
            (done + usize::from(quest.complete), count + 1)
        })
    }

    pub fn title_of(&self, chapter: &str) -> &str {
        let mut all = self.chapters.iter();
        all.find(|other| other.id == chapter)
            .map_or("", |chapter| &chapter.title)
    }
}

/// A request as a quest of [`BOARD`]; `QuestTreeLayout.arrange` puts those
/// without a line in rows of five.
fn note(at: usize, request: &Request) -> Quest {
    let (title, subtitle, icon) = quest_board::note(request);
    let (column, row) = ((at / 5) as f32, (at % 5) as f32);
    Quest {
        id: format!("{BOARD}/{}", request.id),
        chapter: BOARD.to_owned(),
        title,
        subtitle,
        description: String::new(),
        at: (32.0 + column * 126.0, 32.0 + row * 78.0),
        size: 1.0,
        shape: Shape::Square,
        icon_scale: 1.0,
        icons: stack(&icon, 1).into_iter().collect(),
        complete: false,
        status: String::new(),
        unlocked: true,
        cycle: 0,
        difficulty: String::new(),
        length: String::new(),
        ownership: "personal".to_owned(),
        needs: Needs::default(),
        hides_needs: false,
        hides_unlocks: false,
        tasks: Vec::new(),
        rewards: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_says_what_is_in_it() {
        for (tag, name) in [
            ("minecraft:fishes", "Fish"),
            ("forge:food/meat", "Meat"),
            ("forge:ingots/iron", "Iron Ingots"),
            ("handcrafted:wooden_benches", "Wooden Benches"),
        ] {
            assert_eq!(tag_name(tag), name);
        }
        assert_eq!(readable("mod:some/fineThing_here"), "Some Fine Thing Here");
    }
}
