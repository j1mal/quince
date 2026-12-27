//! Items that say in their tag, written as JSON, what to bring somewhere and
//! what that gives. `modded/compat` names the parts (`orders`), and the items
//! that name a list of things (`tag_lists`).

use std::collections::HashMap;
use std::sync::{LazyLock, PoisonError, RwLock};

use pomme_item::{ItemStack, ItemStackData};
use pomme_registry::builtin::ItemKind;
use pomme_registry::{Identifier, Registry as _};
use serde::Deserialize;
use serde_json::{Value, json};
use simdnbt::owned::NbtCompound;

use super::common::WHITE;
use super::pack_tooltips;
use crate::chat_component::Component;
use crate::net::old_items;
use crate::recipe::ItemTags;
use crate::renderer::pipelines::menu_overlay::TooltipLine;

/// The longest tag read, and the entries shown of each list.
const MAX_JSON: usize = 1 << 16;
const MAX_ENTRIES: usize = 32;
/// The most items shown in turn for one entry.
const MAX_STACKS: usize = 256;

#[derive(Deserialize)]
struct Order {
    /// The tag's key for the lists, and for the order itself.
    data: String,
    info: String,
    /// The lists' names, each with the key of its heading.
    needs: [String; 2],
    gives: [String; 2],
    /// The keys of an entry's text, of the item's name and of one whose time
    /// is over; `%s` is the entry's id and the rarity.
    entry: String,
    name: String,
    expired: String,
    /// By rarity; the first is an order's that has none.
    colors: Vec<(String, String)>,
    /// The item drawn for an entry that is none, by its kind; `%s` is what it
    /// names.
    #[serde(default)]
    icons: HashMap<String, String>,
}

/// Something an order asks for or gives, to be drawn.
pub struct Thing {
    /// One, or all that would do.
    pub stacks: Vec<ItemStack>,
    pub amount: i64,
    pub color: [f32; 4],
    /// Its tooltip, if that is not its item's.
    pub says: Option<Vec<TooltipLine>>,
}

/// What an order asks for, and what it gives.
pub struct Offer {
    pub needs: Vec<Thing>,
    pub gives: Vec<Thing>,
}

#[derive(Deserialize)]
struct TagList {
    data: String,
    list: String,
    key: String,
    color: String,
    /// The key and colour of the item's own name.
    title: [String; 2],
}

static ORDERS: LazyLock<HashMap<String, Order>> =
    LazyLock::new(|| pack_tooltips::section("orders").unwrap_or_default());
static LISTS: LazyLock<HashMap<String, TagList>> =
    LazyLock::new(|| pack_tooltips::section("tag_lists").unwrap_or_default());

/// What the player holds, and the world's time.
#[derive(Default)]
struct Seen {
    items: Vec<(u32, i64)>,
    time: i64,
    tags: ItemTags,
}

static SEEN: LazyLock<RwLock<Seen>> = LazyLock::new(RwLock::default);

/// Tells the tooltips what is in the player's 36 slots, and the world's time.
pub fn see<'a>(slots: impl Iterator<Item = &'a ItemStack>, time: u64) {
    if pomme_modpack::active().is_none() || ORDERS.is_empty() {
        return;
    }
    let mut seen = SEEN.write().unwrap_or_else(PoisonError::into_inner);
    seen.time = time as i64;
    seen.items.clear();
    let stacks = slots.filter_map(ItemStack::as_present);
    seen.items
        .extend(stacks.map(|stack| (stack.kind.to_u32(), i64::from(stack.count))));
}

pub fn set_tags(tags: &ItemTags) {
    if pomme_modpack::active().is_some() && !ORDERS.is_empty() {
        let mut seen = SEEN.write().unwrap_or_else(PoisonError::into_inner);
        seen.tags = tags.clone();
    }
}

fn parse(tag: &Value, key: &str) -> Option<Value> {
    let text = tag.get(key)?.as_str()?;
    (text.len() <= MAX_JSON).then(|| serde_json::from_str(text).ok())?
}

/// The item's lines, if its tag has any.
pub fn lines(id: &str, tag: &Value) -> Option<Vec<TooltipLine>> {
    if let Some(order) = ORDERS.get(id) {
        let data = parse(tag, &order.data)?;
        let seen = SEEN.read().unwrap_or_else(PoisonError::into_inner);
        return Some(pack_tooltips::read(&order.lines(&data, &seen)));
    }
    let list = LISTS.get(id)?;
    let data = parse(tag, &list.data)?;
    let names = data.get(&list.list)?.as_array()?;
    let line = |name: &Value| {
        let key = list.key.replace("%s", name.as_str()?);
        Some(json!({"translate": key, "color": list.color}))
    };
    let lines: Vec<_> = names.iter().take(MAX_ENTRIES).filter_map(line).collect();
    (!lines.is_empty()).then(|| pack_tooltips::read(&lines))
}

/// The item's name, coloured and with the time that is left.
pub fn name(id: &str, tag: Option<&Value>) -> Option<Vec<TooltipLine>> {
    Some(pack_tooltips::read(&[title(id, || tag.cloned())?]))
}

/// [`name`] of a stack, for where it isn't in a tooltip.
pub fn stack_name(stack: &ItemStackData) -> Option<Component> {
    let title = title(stack.kind.to_str(), || super::tag_tooltips::tag_of(stack))?;
    Component::from_value(&title).ok()
}

/// What the order `stack` asks for and gives; `None` if it is none, or asks
/// for nothing.
pub fn offer(stack: &ItemStack) -> Option<Offer> {
    let stack = stack.as_present()?;
    let order = ORDERS.get(stack.kind.to_str())?;
    let data = parse(&super::tag_tooltips::tag_of(stack)?, &order.data)?;
    let seen = SEEN.read().unwrap_or_else(PoisonError::into_inner);
    let offer = order.offer(&data, &seen.tags);
    (!offer.needs.is_empty()).then_some(offer)
}

/// Which of `stacks` is shown now: each for a second and a half.
pub fn turn(stacks: &[ItemStack]) -> Option<&ItemStack> {
    let time = SEEN.read().unwrap_or_else(PoisonError::into_inner).time;
    let turn = usize::try_from(time / 30).unwrap_or(0);
    stacks.get(turn.checked_rem(stacks.len())?)
}

fn title(id: &str, tag: impl FnOnce() -> Option<Value>) -> Option<Value> {
    if let Some(list) = LISTS.get(id) {
        let [key, color] = &list.title;
        return Some(json!({"translate": key, "color": color}));
    }
    let order = ORDERS.get(id)?;
    let info = parse(&tag()?, &order.info)?;
    let time = SEEN.read().unwrap_or_else(PoisonError::into_inner).time;
    Some(order.title(&info, time))
}

impl Order {
    fn color(&self, of: &Value) -> (&str, &str) {
        let rarity = of.get("rarity").and_then(Value::as_str);
        let known = self
            .colors
            .iter()
            .find(|(name, _)| Some(name.as_str()) == rarity);
        known
            .or(self.colors.first())
            .map_or(("", "white"), |(name, color)| (name, color))
    }

    fn title(&self, info: &Value, now: i64) -> Value {
        let (rarity, color) = self.color(info);
        let mut name = rarity.to_lowercase();
        if let Some(first) = name.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        let number = |key: &str| info.get(key).and_then(Value::as_i64).unwrap_or(0);
        let end = number("timeStarted").saturating_add(number("timeToComplete"));
        let seconds = end.saturating_sub(now).max(0) / 20;
        let left = match (seconds / 60, seconds % 60) {
            _ if seconds == 0 => json!({"translate": self.expired, "color": "red"}),
            (0, seconds) => json!({"text": format!("{seconds}s")}),
            (minutes, seconds) => json!({"text": format!("{minutes}m {seconds}s")}),
        };
        json!({
            "translate": self.name.replace("%s", &name),
            "color": color,
            "extra": [{"text": " (", "color": "white", "extra": [left, {"text": ")"}]}],
        })
    }

    fn lines(&self, data: &Value, seen: &Seen) -> Vec<Value> {
        let mut lines = Vec::new();
        for (part, needed) in [(&self.needs, true), (&self.gives, false)] {
            let [list, heading] = part;
            lines.push(json!({"translate": heading, "color": "gold", "extra": [{"text": ":"}]}));
            let entries = data.get(list).and_then(Value::as_array);
            let entries = entries.into_iter().flatten().take(MAX_ENTRIES);
            lines.extend(entries.map(|entry| self.entry(entry, needed, seen)));
        }
        lines
    }

    fn offer(&self, data: &Value, tags: &ItemTags) -> Offer {
        let part = |[list, _]: &[String; 2], needed: bool| {
            let entries = data.get(list).and_then(Value::as_array);
            let entries = entries.into_iter().flatten().take(MAX_ENTRIES);
            entries
                .map(|entry| self.thing(entry, needed, tags))
                .collect()
        };
        Offer {
            needs: part(&self.needs, true),
            gives: part(&self.gives, false),
        }
    }

    fn thing(&self, entry: &Value, needed: bool, tags: &ItemTags) -> Thing {
        let text = |key: &str| entry.get(key).and_then(Value::as_str);
        let content = text("content").unwrap_or_default();
        let kind = text("logicId").unwrap_or_default();
        let kind = kind.strip_prefix("minecraft:").unwrap_or(kind);
        let stack = |name: &str, tag: Option<NbtCompound>| {
            let mut whole = NbtCompound::new();
            whole.insert("id", name);
            if let Some(tag) = tag {
                whole.insert("tag", tag);
            }
            old_items::of_tag(&whole)
        };
        let own = || match text("name") {
            Some(name) => json!({"text": name}),
            None => json!({"translate": self.entry.replace("%s", text("id").unwrap_or_default())}),
        };
        let mut says = None;
        let mut stacks = match kind {
            "item" => vec![stack(content, text("nbt").and_then(super::snbt::read))],
            "item_tag" => {
                let id = Identifier::new(content);
                says = Some(vec![own(), json!({"text": content, "color": "dark_gray"})]);
                let items = tags.ordered(&id.to_string()).unwrap_or_default();
                let items = items.iter().take(MAX_STACKS);
                items
                    .filter_map(|&item| ItemKind::from_u32(item))
                    .map(|item| ItemStackData::new(item, 1).into())
                    .collect()
            }
            _ => {
                says = Some(vec![match kind {
                    "entity" => json!({"translate": entity_key(content)}),
                    _ => own(),
                }]);
                let icon = self.icons.get(kind);
                let icon = icon.map(|icon| stack(&icon.replace("%s", content), None));
                icon.into_iter().collect()
            }
        };
        if let Some(icon) = text("icon") {
            stacks = vec![stack(icon, None)];
        }
        let color = if needed { "white" } else { self.color(entry).1 };
        let color = pack_tooltips::read(&[json!({"text": "0", "color": color})]);
        let color = color.first().and_then(|line| line.spans.first());
        Thing {
            stacks,
            amount: entry.get("amount").and_then(Value::as_i64).unwrap_or(0),
            color: color.map_or(WHITE, |span| span.color),
            says: says.map(|lines| pack_tooltips::read(&lines)),
        }
    }

    fn entry(&self, entry: &Value, needed: bool, seen: &Seen) -> Value {
        let text = |key: &str| entry.get(key).and_then(Value::as_str);
        let number = |key: &str| entry.get(key).and_then(Value::as_i64).unwrap_or(0);
        let amount = number("amount");
        if entry.get("isMystery").and_then(Value::as_bool) == Some(true) {
            let count = json!({"text": format!("x{amount}"), "color": "white"});
            return json!({"text": "???", "bold": true, "extra": [count]});
        }
        let content = text("content").unwrap_or_default();
        let kind = text("logicId").unwrap_or_default();
        let kind = kind.strip_prefix("minecraft:").unwrap_or(kind);
        let own = || match text("name") {
            Some(name) => json!({"text": name}),
            None => json!({"translate": self.entry.replace("%s", text("id").unwrap_or_default())}),
        };
        let (mut name, has) = match kind {
            "item" => {
                let item = crate::recipe_table::item_named(content);
                let name = item.map(crate::lang::item_display_name);
                let has = item.map_or(0, |item| seen.count(|held| held == item.to_u32()));
                (
                    json!({"text": name.unwrap_or_else(|| content.to_owned())}),
                    has,
                )
            }
            "item_tag" => {
                let tag = Identifier::new(content);
                let held = seen.tags.get(&tag.to_string());
                let has = seen.count(|item| held.is_some_and(|tag| tag.contains(&item)));
                (own(), has)
            }
            "entity" => {
                let extra = json!([{"translate": entity_key(content)}]);
                (json!({"text": "Kill ", "extra": extra}), number("current"))
            }
            "command" => return own(),
            _ => (own(), number("current")),
        };
        if needed {
            let color = if has >= amount { "green" } else { "red" };
            let count = format!(" ({}/{amount})", has.min(amount));
            name["color"] = color.into();
            json!({"text": "", "extra": [name, {"text": count, "color": "white"}]})
        } else {
            name["color"] = self.color(entry).1.into();
            json!({"text": format!("{amount}x "), "extra": [name]})
        }
    }
}

fn entity_key(name: &str) -> String {
    let id = Identifier::new(name);
    format!("entity.{}.{}", id.namespace(), id.path().replace('/', "."))
}

impl Seen {
    fn count(&self, wanted: impl Fn(u32) -> bool) -> i64 {
        let held = self.items.iter().filter(|(item, _)| wanted(*item));
        held.map(|(_, count)| *count).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order() -> Order {
        let file = include_str!("../../../modded/compat/bountiful.json");
        let mut file: Value = serde_json::from_str(file).unwrap();
        serde_json::from_value(file["orders"]["bountiful:bounty"].take()).unwrap()
    }

    #[test]
    fn an_order_says_what_is_still_missing() {
        let seen = Seen {
            items: vec![
                (ItemKind::RawIron.to_u32(), 2),
                (ItemKind::RawIron.to_u32(), 9),
            ],
            ..Seen::default()
        };
        let data = json!({
            "objectives": [
                {"id": "a", "logicId": "minecraft:item", "content": "minecraft:raw_iron", "amount": 3},
                {"id": "b", "logicId": "minecraft:entity", "content": "minecraft:zombie", "amount": 4, "current": 1},
            ],
            "rewards": [{"id": "c", "logicId": "minecraft:item", "content": "minecraft:shield", "amount": 1, "rarity": "RARE"}],
        });
        let lines = order().lines(&data, &seen);
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[1]["extra"][0]["color"], "green");
        assert_eq!(lines[1]["extra"][1]["text"], " (3/3)");
        assert_eq!(lines[2]["extra"][0]["color"], "red");
        assert_eq!(lines[2]["extra"][1]["text"], " (1/4)");
        assert_eq!(lines[4]["text"], "1x ");
        assert_eq!(lines[4]["extra"][0]["color"], "yellow");
    }

    #[test]
    fn an_offer_has_a_picture_for_each_thing() {
        let tags = ItemTags::from_entries([(
            "minecraft:wool".to_owned(),
            vec![ItemKind::RedWool.to_u32(), ItemKind::BlueWool.to_u32()],
        )]);
        let data = json!({
            "objectives": [
                {"id": "a", "logicId": "minecraft:item_tag", "content": "minecraft:wool", "amount": 4},
                {"id": "b", "logicId": "minecraft:entity", "content": "minecraft:zombie", "amount": 2},
                {"id": "c", "logicId": "minecraft:item", "content": "a:gone", "amount": 1},
            ],
            "rewards": [{"id": "d", "logicId": "minecraft:item", "content": "minecraft:shield", "amount": 1, "rarity": "GOLD"}],
        });
        let offer = order().offer(&data, &tags);
        let kinds = |thing: &Thing| -> Vec<_> {
            let stacks = thing.stacks.iter().filter_map(ItemStack::as_present);
            stacks.map(|stack| stack.kind).collect()
        };
        assert_eq!(
            kinds(&offer.needs[0]),
            [ItemKind::RedWool, ItemKind::BlueWool]
        );
        assert_eq!(offer.needs[0].amount, 4);
        assert_eq!(kinds(&offer.needs[1]), [ItemKind::ZombieSpawnEgg]);
        assert!(kinds(&offer.needs[2]).is_empty());
        assert_eq!(kinds(&offer.gives[0]), [ItemKind::Shield]);
        assert!(offer.gives[0].says.is_none());
        let broken = order().offer(&json!({"objectives": 3, "rewards": [[], null]}), &tags);
        assert!(broken.needs.is_empty() && broken.gives.len() == 2);
    }

    #[test]
    fn the_name_says_the_time_left() {
        let info = json!({"rarity": "RARE", "timeStarted": 100, "timeToComplete": 20 * 125});
        let title = order().title(&info, 100);
        assert_eq!(title["translate"], "bountiful.rarity.Rare");
        assert_eq!(title["extra"][0]["extra"][0]["text"], "2m 5s");
        let over = order().title(&json!({}), 100);
        assert_eq!(over["translate"], "bountiful.rarity.Common");
        assert_eq!(over["extra"][0]["extra"][0]["color"], "red");
    }

    #[test]
    fn broken_data_makes_no_lines() {
        assert!(parse(&json!({"a": "{\"b\":"}), "a").is_none());
        let lines = order().lines(
            &json!({"objectives": [3, {}], "rewards": {}}),
            &Seen::default(),
        );
        assert_eq!(lines.len(), 4);
    }
}
