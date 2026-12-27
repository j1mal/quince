//! What 1.20.1's own items say from their tag: a banner's patterns, a book's
//! author, fireworks, what a crossbow holds, a horn's sound and what is in a
//! shulker box. Later versions keep these in components, which the tag isn't
//! translated to.

use pomme_item::ItemStackData;
use pomme_item::components::{Component as _, CustomData};
use pomme_registry::Identifier;
use serde_json::Value;

use super::common;
use super::text::TextSpan;
use crate::chat_component::Component;
use crate::renderer::pipelines::menu_overlay::TooltipLine;
use crate::world::block::banner_items;

const GRAY: u32 = 0xAA_AAAA;
/// `BannerItem.appendHoverTextFromBannerBlockEntityTag`.
const MAX_PATTERNS: usize = 6;
/// `ShulkerBoxBlock.appendHoverText`.
const MAX_CONTENTS: usize = 5;
/// The explosions and colours read at most.
const MAX_LIST: usize = 64;
const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];
/// `DyeColor.getFireworkColor`, in the order of [`DYES`].
const FIREWORK_COLORS: [i64; 16] = [
    15790320, 15435844, 12801229, 6719955, 14602026, 4312372, 14188952, 4408131, 11250603, 2651799,
    8073150, 2437522, 5320730, 3887386, 11743532, 1973019,
];

fn dye(index: Option<&Value>) -> &'static str {
    let index = index.and_then(Value::as_u64).unwrap_or(0);
    DYES.get(index as usize).unwrap_or(&DYES[0])
}

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn list<'a>(tag: &'a Value, key: &str) -> &'a [Value] {
    tag[key].as_array().map_or(&[], Vec::as_slice)
}

/// `Tag.contains(key, TAG_ANY_NUMERIC)` and `getBoolean`.
fn number(tag: &Value, key: &str) -> i64 {
    match &tag[key] {
        Value::Bool(on) => i64::from(*on),
        value => value.as_i64().unwrap_or(0),
    }
}

/// `key` in the pack's language, or `text`.
fn say(key: &str, text: &str) -> String {
    crate::lang::translate(key).unwrap_or(text).to_owned()
}

fn said(key: &str) -> String {
    say(key, key)
}

fn gray(text: String) -> TooltipLine {
    TooltipLine::new(text, common::rgb(GRAY))
}

fn is_lodestone_compass(item: &str, tag: &Value) -> bool {
    let holds = |key: &str| tag.get(key).is_some();
    item == "compass" && (holds("LodestoneDimension") || holds("LodestonePos"))
}

/// The tag of a stack with a pack on.
pub(super) fn tag_of(stack: &ItemStackData) -> Option<Value> {
    pomme_modpack::active()?;
    let data = stack.component::<CustomData>()?;
    Some(data.value(&pomme_item::hash::Unnamed)?.to_json())
}

/// `Item.getName` where it reads the tag.
pub fn name(id: &str, tag: Option<&Value>) -> Option<String> {
    pomme_modpack::active()?;
    let tag = tag?;
    match short(id) {
        "written_book" => tag["title"]
            .as_str()
            .filter(|title| !title.is_empty())
            .map(str::to_owned),
        "shield" => {
            let banner = tag.get("BlockEntityTag")?;
            let key = format!("item.minecraft.shield.{}", dye(banner.get("Base")));
            crate::lang::translate(&key).map(str::to_owned)
        }
        item if is_lodestone_compass(item, tag) => {
            Some(say("item.minecraft.lodestone_compass", "Lodestone Compass"))
        }
        _ => None,
    }
}

pub fn stack_name(stack: &ItemStackData) -> Option<String> {
    // The tag is only turned into text for those that need it.
    if !matches!(
        short(stack.kind.to_str()),
        "written_book" | "shield" | "compass"
    ) {
        return None;
    }
    name(stack.kind.to_str(), tag_of(stack).as_ref())
}

/// `Item.isFoil` where it reads the tag.
pub fn shines(stack: &ItemStackData) -> bool {
    let item = short(stack.kind.to_str());
    item == "compass" && tag_of(stack).is_some_and(|tag| is_lodestone_compass(item, &tag))
}

/// `Item.appendHoverText`, in place of a plain stack's lines. `None` for an
/// item that says nothing from its tag.
pub fn lines(id: &str, tag: Option<&Value>) -> Option<Vec<TooltipLine>> {
    pomme_modpack::active()?;
    let tag = tag?;
    let item = short(id);
    let lines = match item {
        "written_book" => book(tag),
        "goat_horn" => {
            let id = Identifier::new(tag["instrument"].as_str()?);
            let key = format!("instrument.{}.{}", id.namespace(), id.path());
            vec![gray(said(&key))]
        }
        "firework_rocket" => rocket(tag),
        "firework_star" => explosion(tag.get("Explosion")?),
        "crossbow" => projectile(tag)?,
        "shield" => patterns(tag.get("BlockEntityTag")?),
        _ if item.ends_with("_banner") => patterns(tag.get("BlockEntityTag")?),
        _ if item.ends_with("shulker_box") => {
            let stored = tag.get("BlockEntityTag")?;
            if super::shulker_tooltip::draws(stored) {
                return None;
            }
            contents(stored)
        }
        _ => return super::orders::lines(id, tag),
    };
    Some(lines)
}

fn patterns(banner: &Value) -> Vec<TooltipLine> {
    let patterns = list(banner, "Patterns").iter().take(MAX_PATTERNS);
    let lines = patterns.filter_map(|layer| {
        let id = banner_items::pattern(layer["Pattern"].as_str()?)?;
        // `ResourceLocation.toShortLanguageKey`.
        let name = match id.namespace() {
            "minecraft" => id.path().to_owned(),
            namespace => format!("{namespace}.{}", id.path()),
        };
        let color = dye(layer.get("Color"));
        let old = format!("block.minecraft.banner.{name}.{color}");
        let modded = format!("block.{}.banner.{}.{color}", id.namespace(), id.path());
        let text = crate::lang::translate(&old).or_else(|| crate::lang::translate(&modded));
        Some(gray(text.unwrap_or(&old).to_owned()))
    });
    lines.collect()
}

fn book(tag: &Value) -> Vec<TooltipLine> {
    let mut lines = Vec::new();
    if let Some(author) = tag["author"].as_str().filter(|author| !author.is_empty()) {
        let by = say("book.byAuthor", "by %1$s");
        lines.push(gray(by.replace("%1$s", author).replace("%s", author)));
    }
    let generation = format!("book.generation.{}", number(tag, "generation"));
    lines.push(gray(said(&generation)));
    lines
}

fn rocket(tag: &Value) -> Vec<TooltipLine> {
    let Some(fireworks) = tag.get("Fireworks") else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if fireworks.get("Flight").is_some() {
        let flight = say("item.minecraft.firework_rocket.flight", "Flight Duration:");
        lines.push(gray(format!("{flight} {}", number(fireworks, "Flight"))));
    }
    for star in list(fireworks, "Explosions").iter().take(MAX_LIST) {
        let mut star = explosion(star);
        for line in star.iter_mut().skip(1) {
            line.spans
                .insert(0, TextSpan::new("  ".to_owned(), common::rgb(GRAY)));
        }
        lines.append(&mut star);
    }
    lines
}

/// `FireworkStarItem.appendHoverText`.
fn explosion(star: &Value) -> Vec<TooltipLine> {
    const SHAPES: [&str; 5] = ["small_ball", "large_ball", "star", "creeper", "burst"];
    let key = |name: &str| format!("item.minecraft.firework_star.{name}");
    let shape = usize::try_from(number(star, "Type")).unwrap_or(0);
    let shape = SHAPES.get(shape).unwrap_or(&SHAPES[0]);
    let mut lines = vec![gray(said(&key(&format!("shape.{shape}"))))];
    let colors = |name: &str| {
        let colors = list(star, name).iter().take(MAX_LIST).map(|color| {
            let place = FIREWORK_COLORS
                .iter()
                .position(|known| color.as_i64() == Some(*known));
            said(&key(place.map_or("custom_color", |place| DYES[place])))
        });
        let colors: Vec<_> = colors.collect();
        (!colors.is_empty()).then(|| colors.join(", "))
    };
    lines.extend(colors("Colors").map(gray));
    let fade = colors("FadeColors");
    lines.extend(fade.map(|fade| gray(format!("{} {fade}", said(&key("fade_to"))))));
    for (tag, name) in [("Trail", "trail"), ("Flicker", "flicker")] {
        if number(star, tag) != 0 {
            lines.push(gray(said(&key(name))));
        }
    }
    lines
}

fn projectile(tag: &Value) -> Option<Vec<TooltipLine>> {
    if number(tag, "Charged") == 0 {
        return None;
    }
    let loaded = stored_name(list(tag, "ChargedProjectiles").first()?)?;
    let label = say("item.minecraft.crossbow.projectile", "Projectile:");
    Some(vec![TooltipLine::new(
        format!("{label} [{loaded}]"),
        common::WHITE,
    )])
}

fn contents(stored: &Value) -> Vec<TooltipLine> {
    if stored.get("LootTable").is_some() {
        return vec![TooltipLine::new("???????".to_owned(), common::WHITE)];
    }
    let stacks: Vec<_> = list(stored, "Items")
        .iter()
        .filter(|stack| number(stack, "Count") > 0)
        .filter_map(|stack| Some((stored_name(stack)?, number(stack, "Count"))))
        .collect();
    let shown = stacks.iter().take(MAX_CONTENTS);
    let mut lines: Vec<_> = shown
        .map(|(name, count)| TooltipLine::new(format!("{name} x{count}"), common::WHITE))
        .collect();
    if stacks.len() > MAX_CONTENTS {
        let more = say("container.shulkerBox.more", "and %s more...");
        let more = more.replace("%s", &(stacks.len() - MAX_CONTENTS).to_string());
        let mut more = TextSpan::new(more, common::WHITE);
        more.italic = true;
        lines.push(TooltipLine::from_spans(vec![more]));
    }
    lines
}

/// `ItemStack.getHoverName` of a saved stack.
fn stored_name(stack: &Value) -> Option<String> {
    let id = stack["id"].as_str()?;
    let tag = &stack["tag"];
    let own = tag["display"]["Name"].as_str();
    let own = own.and_then(|json| Component::from_value(&serde_json::from_str(json).ok()?).ok());
    if let Some(own) = own {
        let spans = super::text::format_component_spans(&own, common::WHITE);
        return Some(spans.into_iter().map(|span| span.text).collect());
    }
    if let Some(name) = name(id, Some(tag)) {
        return Some(name);
    }
    let id = Identifier::new(id);
    let key = |kind: &str| format!("{kind}.{}.{}", id.namespace(), id.path().replace('/', "."));
    let name = crate::lang::translate(&key("item"));
    let name = name.or_else(|| crate::lang::translate(&key("block")));
    Some(name.map_or_else(|| key("item"), str::to_owned))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(lines: &[TooltipLine]) -> Vec<String> {
        let line = |line: &TooltipLine| line.spans.iter().map(|span| &*span.text).collect();
        lines.iter().map(line).collect()
    }

    #[test]
    fn a_box_lists_five_stacks() {
        let stack = |count| json!({"id": "mod:thing", "Count": count, "Slot": 0});
        let stacks: Vec<_> = (0..8).map(stack).collect();
        let lines = text(&contents(&json!({"Items": stacks})));
        assert_eq!(lines.len(), 6);
        assert_eq!(lines[0], "item.mod.thing x1");
        assert!(lines[5].contains('2'));
        let looted = contents(&json!({"LootTable": "a"}));
        assert_eq!(text(&looted), ["???????"]);
    }

    #[test]
    fn a_rocket_says_its_flight_and_stars() {
        let rocket = json!({"Fireworks": {"Flight": 2, "Explosions": [
            {"Type": 9, "Colors": [11743532, 5], "Trail": 1},
        ]}});
        let lines = text(&super::rocket(&rocket));
        assert!(lines[0].ends_with(" 2"));
        assert_eq!(lines.len(), 4);
        assert!(!lines[1].starts_with(' '));
        assert!(lines[2].starts_with("  ") && lines[2].contains(", "));
    }

    #[test]
    fn at_most_six_patterns_are_named() {
        let layer = json!({"Pattern": "cre", "Color": 15});
        let mut layers = vec![json!({"Pattern": "nope"}), json!(3)];
        layers.extend(std::iter::repeat_n(layer, 9));
        assert_eq!(patterns(&json!({"Patterns": layers})).len(), 4);
        assert_eq!(patterns(&json!({"Patterns": "x"})).len(), 0);
    }

    #[test]
    fn odd_tags_say_little() {
        for tag in [
            json!(null),
            json!([]),
            json!({"Explosions": 3, "Colors": "x"}),
        ] {
            assert_eq!(explosion(&tag).len(), 1);
            assert_eq!(rocket(&tag).len(), 0);
            assert_eq!(book(&tag).len(), 1);
            assert_eq!(stored_name(&tag), None);
        }
    }
}
