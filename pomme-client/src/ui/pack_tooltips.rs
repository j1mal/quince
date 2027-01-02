//! What a modded client writes in an item's tooltip beyond what the stack's
//! components say: the export's `tooltips.json`, and the mods that draw a
//! part of it another way, in `modded/compat/<mod>.json`.
//!
//! The export only has a plain stack's lines, so what a mod reads from the
//! stack's own data is missing.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Instant;

use pomme_item::ItemStackData;
use pomme_item::components::{Consumable, ConsumeEffect, Food, Rarity};
use pomme_registry::builtin::ItemKind;
use serde::Deserialize;
use serde_json::{Map, Value};

use super::common;
use super::text::{InlineObject, Picture, TextSpan};
use crate::chat_component::Component;
use crate::net::registry_holder::RegistryHolder;
use crate::renderer::pipelines::menu_overlay::TooltipLine;

/// The atlas name for a texture that is in none.
pub const LOOSE_TEXTURE: &str = "quince:texture";
const GRAY: u32 = 0xAA_AAAA;
/// `Item.BASE_ATTACK_DAMAGE_UUID` and `BASE_ATTACK_SPEED_UUID`.
const BASE_DAMAGE: &str = "cb3f55d3645c4f38a4979c13a33db5cf";
const BASE_SPEED: &str = "fa233e1c41804865b01bbcce9785aca3";

/// Whether a plain stack of `item` has the enchantment glint.
pub fn shines(item: ItemKind) -> bool {
    let item = TOOLTIPS.items.get(short(item.to_str()));
    item.is_some_and(|item| item.foil)
}

#[derive(Default, Deserialize)]
struct Tooltips {
    #[serde(default)]
    items: HashMap<String, Item>,
    #[serde(default)]
    enchantments: HashMap<String, Enchantment>,
    #[serde(default)]
    potions: HashMap<String, Potion>,
    #[serde(default)]
    effects: HashMap<String, Effect>,
    #[serde(default)]
    entities: HashMap<String, Mob>,
    #[serde(default)]
    blocks: HashMap<String, Block>,
    /// The picture of each piece of armour in the row of worn ones.
    #[serde(default)]
    armor_hud: HashMap<String, String>,
    /// Each mod's name, by its id.
    #[serde(default)]
    mods: HashMap<String, String>,
}

/// How a mod's effect is listed.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
pub struct Effect {
    pub color: u32,
    pub beneficial: bool,
}

pub fn effect(name: &str) -> Effect {
    TOOLTIPS.effects.get(name).copied().unwrap_or_default()
}

/// The pictures of worn armour, by item; empty without the mod.
pub fn armor_pictures() -> &'static HashMap<String, String> {
    &TOOLTIPS.armor_hud
}

/// A kind of mob's own attributes, which 1.20.1 only sends once they change.
#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub struct Mob {
    pub max_health: f32,
    pub armor: f32,
}

impl Default for Mob {
    fn default() -> Self {
        Self {
            max_health: 20.0,
            armor: 0.0,
        }
    }
}

pub fn entity(name: &str) -> Mob {
    let mob = TOOLTIPS.entities.get(short(name));
    mob.copied().unwrap_or_default()
}

#[derive(Deserialize)]
pub struct Block {
    /// `Block.asItem`, where its name isn't the block's.
    pub item: Option<String>,
    /// `CropBlock.getMaxAge` and such.
    pub crop: Option<u32>,
}

pub fn block(id: &str) -> Option<&'static Block> {
    TOOLTIPS.blocks.get(short(id))
}

/// Whether the game the export was made with has the mod `id`; the server's
/// list lacks the ones only a client needs.
pub fn client_has_mod(id: &str) -> bool {
    TOOLTIPS.mods.contains_key(id)
}

/// The name of the mod whose things are in `namespace`.
pub fn mod_name(namespace: &str) -> String {
    let name = TOOLTIPS.mods.get(namespace);
    name.map_or_else(|| crate::lang::title_case_snake(namespace), String::clone)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Item {
    /// What the item says itself, under its name.
    text: Vec<Value>,
    /// What comes last.
    after: Vec<Value>,
    modifiers: Vec<Modifier>,
    /// `Item.isFoil` of a plain stack.
    foil: bool,
    /// The lines that differ while a key is held, by the key.
    held: HashMap<String, Lines>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Lines {
    text: Vec<Value>,
    after: Vec<Value>,
}

impl Item {
    /// Its `text` and `after` with the keys held now.
    fn lines(&self, keys: u8) -> (&[Value], &[Value]) {
        let mut held = HELD_KEYS.iter().enumerate();
        let held = held.find_map(|(bit, key)| {
            let down = keys & (1 << bit) != 0;
            down.then(|| self.held.get(*key)).flatten()
        });
        held.map_or((&self.text, &self.after), |lines| {
            (&lines.text, &lines.after)
        })
    }
}

fn shift_held() -> bool {
    KEYS.load(Ordering::Relaxed) & 1 != 0
}

/// Whether modifiers are icons now, not lines.
pub fn shows_icons() -> bool {
    ICONS.is_some() && !shift_held()
}

/// The export's names of the keys a mod may ask for, by their bit in
/// [`KEYS`].
const HELD_KEYS: [&str; 3] = ["shift", "control", "alt"];
static KEYS: AtomicU8 = AtomicU8::new(0);

/// Tells what follows which keys are held, in the order of [`HELD_KEYS`].
pub fn hold_keys(held: [bool; 3]) {
    let bits = held.iter().enumerate();
    let bits = bits.fold(0, |bits, (bit, held)| bits | u8::from(*held) << bit);
    KEYS.store(bits, Ordering::Relaxed);
}

#[derive(Clone, Deserialize)]
struct Modifier {
    slot: String,
    attribute: String,
    /// The attribute's translation key.
    name: String,
    amount: f64,
    operation: u8,
    id: String,
}

#[derive(Deserialize)]
struct Enchantment {
    max_level: i32,
    curse: bool,
    /// Textures of the items a mod shows it to be for.
    #[serde(default)]
    fits: Vec<String>,
}

#[derive(Deserialize)]
pub struct Potion {
    /// `Potion.getName("")`.
    pub name: String,
    pub color: i32,
    #[serde(default)]
    drink: Vec<Value>,
    #[serde(default)]
    lingering: Vec<Value>,
    #[serde(default)]
    arrow: Vec<Value>,
}

static TOOLTIPS: LazyLock<Tooltips> = LazyLock::new(|| {
    pomme_modpack::active()
        .and_then(|pack| pack.optional_table("tooltips"))
        .unwrap_or_default()
});

/// A mod that tells how fast a tool mines: in the row of icons if there is
/// one, else in a line of its own, which the export has for a plain stack.
#[derive(Deserialize)]
struct MiningSpeed {
    /// The line's translation key.
    key: String,
    /// What stands before the number in the row.
    icon: String,
}

/// A mod that draws the modifiers as a row of icons, unless Shift is held.
#[derive(Deserialize)]
struct Icons {
    /// Stands for the attributes without an icon.
    other: String,
    icons: HashMap<String, Icon>,
    /// Lie over the icon of what is more, or less, than on what is worn.
    better: String,
    worse: String,
}

#[derive(Deserialize)]
struct Icon {
    texture: String,
    shows: Shows,
    /// In the main hand, where that differs.
    mainhand: Option<Shows>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Shows {
    Flat,
    Difference,
    Percentage,
    Multiplier,
}

/// A mod that says what each enchantment does.
#[derive(Deserialize)]
struct Descriptions {
    /// The translation key, `%s` being the enchantment's.
    key: String,
    color: String,
}

pub fn section<T: for<'de> Deserialize<'de>>(name: &str) -> Option<T> {
    sections(name).next()
}

/// The part `name` of each file of a mod that is there.
pub fn sections<T: for<'de> Deserialize<'de>>(name: &str) -> impl Iterator<Item = T> {
    let files = crate::compat::FILES.iter();
    files
        .filter(|(id, _)| crate::pack_features::in_pack(id))
        .filter_map(move |(_, json)| {
            let mut file: Map<String, Value> = serde_json::from_str(json).ok()?;
            serde_json::from_value(file.remove(name)?).ok()
        })
}

static ICONS: LazyLock<Option<Icons>> = LazyLock::new(|| section("attribute_icons"));
static MINING_SPEED: LazyLock<Option<MiningSpeed>> = LazyLock::new(|| section("mining_speed"));
static DESCRIPTIONS: LazyLock<Option<Descriptions>> =
    LazyLock::new(|| section("enchantment_descriptions"));

type Components<'a> = Option<&'a Map<String, Value>>;

fn component<'a>(components: Components<'a>, name: &str) -> Option<&'a Value> {
    components?.get(&format!("minecraft:{name}"))
}

/// A `minecraft` name without its namespace, as the export writes it.
fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// The mod's potion called `name`, from its tag.
pub fn potion(name: &str) -> Option<&'static Potion> {
    TOOLTIPS.potions.get(short(name))
}

/// `PotionItem.getName`: the potion is part of it. `contents` is the
/// `potion_contents` form.
pub fn potion_name(item: &str, contents: Option<&Value>) -> Option<String> {
    let item = short(item);
    if !matches!(
        item,
        "potion" | "splash_potion" | "lingering_potion" | "tipped_arrow"
    ) {
        return None;
    }
    let potion = contents.and_then(|contents| contents.get("potion")?.as_str());
    let name = contents
        .and_then(|contents| contents.get("custom_name")?.as_str())
        .unwrap_or_else(|| {
            let potion = short(potion.unwrap_or("empty"));
            let plain = potion.strip_prefix("long_");
            plain
                .or_else(|| potion.strip_prefix("strong_"))
                .unwrap_or(potion)
        });
    crate::lang::translate(&format!("item.minecraft.{item}.effect.{name}")).map(str::to_owned)
}

/// 1.20.1's rarity of one of its own items, which later versions changed.
pub fn rarity(id: &str, components: Components<'_>) -> Option<Rarity> {
    #[derive(Deserialize)]
    struct Row {
        rarity: Option<String>,
    }
    static TABLE: LazyLock<HashMap<String, Row>> = LazyLock::new(|| {
        pomme_modpack::active()
            .and_then(|pack| pack.optional_table("items"))
            .unwrap_or_default()
    });
    let row = TABLE.get(short(id)).filter(|_| !short(id).contains(':'))?;
    // `EnchantedBookItem.getRarity`.
    if short(id) == "enchanted_book" && component(components, "stored_enchantments").is_some() {
        return Some(Rarity::Uncommon);
    }
    let rarity = row.rarity.as_deref().and_then(Rarity::from_name);
    Some(rarity.unwrap_or(Rarity::Common))
}

/// `levels` in the order of the stack's own tag, which a map has lost.
pub fn in_order<'a>(
    levels: &'a Map<String, Value>,
    components: Components<'_>,
) -> Vec<(&'a String, &'a Value)> {
    let tag = component(components, "custom_data");
    let place = |id: &str| {
        let lists = ["Enchantments", "StoredEnchantments"].into_iter();
        let mut lists = lists.filter_map(|key| tag?.get(key)?.as_array());
        lists.find_map(|list| {
            list.iter().position(|entry| {
                let named = entry.get("id").and_then(Value::as_str);
                named.is_some_and(|named| short(named) == short(id))
            })
        })
    };
    let mut levels: Vec<_> = levels.iter().collect();
    levels.sort_by_key(|(id, _)| place(id));
    levels
}

/// The potion in a stack's tag, as the item shows it: its lines.
fn potion_lines(item: &str, components: Components<'_>) -> Option<Vec<Value>> {
    let (part, factor): (fn(&Potion) -> &Vec<Value>, _) = match item {
        "potion" | "splash_potion" => (|potion| &potion.drink, 1.0),
        "lingering_potion" => (|potion| &potion.lingering, 0.25),
        "tipped_arrow" => (|potion| &potion.arrow, 0.125),
        _ => return None,
    };
    let tag = component(components, "custom_data")?;
    let potion = tag.get("Potion").and_then(Value::as_str).and_then(potion);
    let own = potion.map(|potion| part(potion).clone());
    let effects = tag.get("CustomPotionEffects").and_then(Value::as_array);
    let effects: Vec<_> = effects
        .into_iter()
        .flatten()
        .take(MAX_EFFECTS)
        .filter_map(CustomEffect::read)
        .collect();
    if effects.is_empty() {
        return own;
    }
    let lines = effects.iter().map(|effect| effect.line(factor));
    let modifiers = effects
        .iter()
        .flat_map(|effect| effect.modifiers(TOOLTIPS.potions.values()));
    Some(with_effects(
        own.unwrap_or_default(),
        lines.collect(),
        modifiers.collect(),
    ))
}

/// The custom effects of a potion read at most.
const MAX_EFFECTS: usize = 64;
const WHEN_DRUNK: &str = "potion.whenDrank";

/// The lines of a potion with more effects, whose modifiers come last.
fn with_effects(mut own: Vec<Value>, effects: Vec<Value>, modifiers: Vec<Value>) -> Vec<Value> {
    let heading = |line: &Value| key_of(line) == Some(WHEN_DRUNK);
    let end = match own.iter().position(heading) {
        Some(at) => at.saturating_sub(1),
        None => own.len(),
    };
    let mut rest = own.split_off(end);
    if rest.is_empty() && !modifiers.is_empty() {
        rest.push(serde_json::json!({"text": ""}));
        rest.push(serde_json::json!({"color": "dark_purple", "translate": WHEN_DRUNK}));
    }
    // An uncraftable potion has no effects, and says so.
    own.retain(|line| key_of(line) != Some("effect.none"));
    own.extend(effects);
    own.extend(rest);
    own.extend(modifiers);
    own
}

/// One of a stack's `CustomPotionEffects`.
struct CustomEffect {
    /// The effect's translation key.
    key: String,
    harmful: bool,
    amplifier: i64,
    duration: i64,
}

impl CustomEffect {
    fn read(tag: &Value) -> Option<Self> {
        let number = |key: &str| tag.get(key).and_then(Value::as_i64);
        let name = tag.get("forge:id").and_then(Value::as_str);
        let name = match name.filter(|name| !name.is_empty()) {
            Some(name) => name,
            None => {
                let id = u32::try_from(number("Id")? & 0xFF).ok()?;
                let pack = pomme_modpack::active()?;
                pack.registries.name_of("mob_effect", id)?
            }
        };
        let name = short(name);
        let harmful = crate::mob_effect::all()
            .find(|info| info.name == name)
            .is_some_and(|info| !info.beneficial && !NEUTRAL.contains(&name));
        let (namespace, path) = name.split_once(':').unwrap_or(("minecraft", name));
        Some(Self {
            key: format!("effect.{namespace}.{path}"),
            harmful,
            amplifier: number("Amplifier").unwrap_or(0) & 0xFF,
            duration: number("Duration").unwrap_or(0),
        })
    }

    /// `PotionUtils.addPotionTooltip`'s line.
    fn line(&self, factor: f64) -> Value {
        let mut line = serde_json::json!({"translate": self.key});
        if self.amplifier > 0 {
            let potency = format!("potion.potency.{}", self.amplifier);
            line = serde_json::json!({
                "translate": "potion.withAmplifier",
                "with": [line, {"translate": potency}],
            });
        }
        if self.duration == -1 || self.duration > 20 {
            let time = if self.duration == -1 {
                serde_json::json!({"translate": "effect.duration.infinite"})
            } else {
                let ticks = (self.duration as f64 * factor).floor() as i64;
                Value::from(clock(ticks / 20))
            };
            line = serde_json::json!({"translate": "potion.withDuration", "with": [line, time]});
        }
        line["color"] = if self.harmful { "red" } else { "blue" }.into();
        line
    }

    /// Its modifiers, from a potion of the export with this effect alone.
    // TODO: those of the effects no potion has.
    fn modifiers<'a>(&self, mut potions: impl Iterator<Item = &'a Potion>) -> Vec<Value> {
        let plain = |potion: &&Potion| {
            let heading = |line: &Value| key_of(line) == Some(WHEN_DRUNK);
            let effect = potion
                .drink
                .first()
                .and_then(|line| line.get("with")?.get(0));
            potion.drink.iter().position(heading) == Some(2)
                && effect.and_then(key_of) == Some(&self.key)
        };
        let Some(potion) = potions.find(plain) else {
            return Vec::new();
        };
        let times = (self.amplifier + 1) as f64;
        let stronger = |line: &Value| {
            let mut line = line.clone();
            let amount = line.get("with")?.get(0)?.as_str()?.parse::<f64>().ok()?;
            line["with"][0] = decimal(amount * times).into();
            Some(line)
        };
        potion.drink[3..].iter().filter_map(stronger).collect()
    }
}

/// Neither good nor bad, which 1.20.1 writes as good.
const NEUTRAL: [&str; 2] = ["glowing", "bad_omen"];

/// `StringUtil.formatTickDuration`.
fn clock(seconds: i64) -> String {
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn key_of(line: &Value) -> Option<&str> {
    line.get("translate")?.as_str()
}

/// What the item says itself, and an armour trim's lines.
pub fn own_lines(id: &str, components: Components<'_>) -> Vec<TooltipLine> {
    if pomme_modpack::active().is_none() {
        return Vec::new();
    }
    let item = short(id);
    let tag = component(components, "custom_data");
    // `ItemStack.TooltipPart.ADDITIONAL`.
    let hidden = component(components, "tooltip_display")
        .and_then(|display| display.get("hidden_components")?.as_array())
        .is_some_and(|hidden| {
            hidden
                .iter()
                .any(|part| part == "minecraft:potion_contents")
        });
    let own = super::tag_tooltips::lines(id, tag).filter(|_| !hidden);
    let mut lines = match potion_lines(item, components) {
        _ if own.is_some() => own.unwrap_or_default(),
        Some(lines) => {
            // The modifiers and the blank line above them are icons instead.
            let heading = |line| key_of(line) == Some(WHEN_DRUNK);
            let end = match lines.iter().position(heading) {
                Some(at) if shows_icons() => at.saturating_sub(1),
                _ => lines.len(),
            };
            read(&lines[..end])
        }
        None => TOOLTIPS.items.get(item).map_or_else(Vec::new, |item| {
            read(item.lines(KEYS.load(Ordering::Relaxed)).0)
        }),
    };
    if let Some(trim) = component(components, "trim") {
        lines.extend(trim_lines(trim));
    }
    lines
}

/// `ArmorTrim.appendUpgradeHoverText`, for a trim written out whole.
fn trim_lines(trim: &Value) -> Vec<TooltipLine> {
    let description = |part: &str| trim.get(part)?.get("description");
    let (Some(material), Some(pattern)) = (description("material"), description("pattern")) else {
        return Vec::new();
    };
    let color = material
        .get("color")
        .and_then(Value::as_str)
        .and_then(|color| u32::from_str_radix(color.strip_prefix('#')?, 16).ok())
        .unwrap_or(GRAY);
    let heading = translated("item.minecraft.smithing_template.upgrade");
    let mut lines = vec![TooltipLine::new(heading, common::rgb(GRAY))];
    for part in [pattern, material] {
        if let Ok(text) = Component::from_value(part) {
            for mut line in super::chat::component_tooltip_lines(&text) {
                for span in &mut line.spans {
                    span.color = common::rgb(color);
                }
                if let Some(first) = line.spans.first_mut() {
                    first.text.insert(0, ' ');
                }
                lines.push(line);
            }
        }
    }
    lines
}

/// The line of a dyed item, under its enchantments.
pub fn dyed_line(components: Components<'_>) -> Option<TooltipLine> {
    pomme_modpack::active()?;
    component(components, "dyed_color")?;
    let mut line = TooltipLine::new(translated("item.dyed"), common::rgb(GRAY));
    for span in &mut line.spans {
        span.italic = true;
    }
    Some(line)
}

/// What other mods add at the end.
pub fn after(id: &str, components: Components<'_>) -> Vec<TooltipLine> {
    let Some(item) = TOOLTIPS.items.get(short(id)) else {
        return Vec::new();
    };
    let lines = item.lines(KEYS.load(Ordering::Relaxed)).1;
    let bonus = efficiency(components);
    match &*MINING_SPEED {
        Some(mining) if bonus > 0.0 => {
            let lines: Vec<_> = lines
                .iter()
                .map(|line| faster(line, &mining.key, bonus))
                .collect();
            read(&lines)
        }
        _ => read(lines),
    }
}

/// `MiningSpeed.of`'s part from the Efficiency enchantment.
fn efficiency(components: Components<'_>) -> f64 {
    let level = component(components, "enchantments")
        .and_then(|levels| levels.get("minecraft:efficiency")?.as_f64())
        .unwrap_or(0.0);
    if level > 0.0 {
        level * level + 1.0
    } else {
        0.0
    }
}

/// The number in a line that says a mining speed by `key`.
fn speed_in<'a>(line: &'a Value, key: &str) -> Option<&'a str> {
    let parts = line.get("extra")?.as_array()?;
    let part = parts.iter().find(|part| key_of(part) == Some(key))?;
    part.get("with")?.get(0)?.as_str()
}

/// `line` with `bonus` more, if it says a mining speed.
fn faster(line: &Value, key: &str, bonus: f64) -> Value {
    let mut line = line.clone();
    let speed = speed_in(&line, key).and_then(|speed| speed.parse::<f64>().ok());
    let parts = line.get_mut("extra").and_then(Value::as_array_mut);
    if let (Some(speed), Some(parts)) = (speed, parts) {
        for part in parts.iter_mut().filter(|part| key_of(part) == Some(key)) {
            part["with"] = serde_json::json!([decimal(speed + bonus)]);
        }
    }
    line
}

/// How fast the tool mines, as it ends the row of icons.
// TODO: green or red beside the held tool's, as the icons should be too.
fn mining_speed(item: &Item, components: Components<'_>) -> Option<[TextSpan; 2]> {
    let mining = MINING_SPEED.as_ref()?;
    let held = item.held.get(HELD_KEYS[0])?;
    let speed = held
        .after
        .iter()
        .find_map(|line| speed_in(line, &mining.key));
    let speed = speed?.parse::<f64>().ok()? + efficiency(components);
    let white = common::rgb(0xFF_FFFF);
    Some([
        TextSpan::new(mining.icon.clone(), white),
        TextSpan::new(decimal(speed), white),
    ])
}

/// Takes out the mod's name that comes last, blue and italic: Jade leaves it
/// out in the creative inventory, but for the slots of a category's own.
pub fn drop_mod_name(lines: &mut Vec<TooltipLine>) {
    if lines.len() > 1 && lines.last().is_some_and(names_a_mod) && client_has_mod("jade") {
        lines.pop();
    }
}

fn names_a_mod(line: &TooltipLine) -> bool {
    let blue = common::rgb(0x55_55FF);
    let mut spans = line.spans.iter();
    !line.spans.is_empty() && spans.all(|span| span.italic && span.color == blue)
}

/// The items the enchantment `id` of a book is for, as small pictures under
/// its name (Quark's enchanting tooltips).
pub fn fitting(id: &str) -> Vec<TooltipLine> {
    let fits = TOOLTIPS.enchantments.get(short(id)).map(|info| &info.fits);
    let rows = fits.map_or(&[][..], Vec::as_slice).chunks(10);
    let item = |(at, texture): (usize, &String)| {
        // Three units stand before the first, one between two.
        let mut item = icon(texture, 0, 9);
        if let Some(InlineObject::Picture(picture)) = &mut item.inline_object {
            (picture.size, picture.up) = (8, 0);
            if at == 0 {
                (picture.left, picture.advance) = (-3, 12);
            }
        }
        item
    };
    let row = |items: &[String]| items.iter().enumerate().map(item).collect();
    rows.map(|items| TooltipLine::from_spans(row(items)))
        .collect()
}

/// An enchantment's lines: its name, as `Enchantment.getFullname` gives it,
/// and a mod's description. `None` when the export doesn't list it.
pub fn enchantment(id: &str, level: i32) -> Option<Vec<TooltipLine>> {
    let info = TOOLTIPS.enchantments.get(short(id))?;
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let key = format!("enchantment.{namespace}.{path}");
    let mut name = crate::lang::translate(&key)
        .map_or_else(|| crate::lang::title_case_snake(path), str::to_owned);
    if level != 1 || info.max_level != 1 {
        name.push(' ');
        name.push_str(&translated(&format!("enchantment.level.{level}")));
    }
    let color = if info.curse { 0xFF_5555 } else { GRAY };
    let mut lines = vec![TooltipLine::new(name, common::rgb(color))];
    if let Some(descriptions) = &*DESCRIPTIONS
        && let Some(text) = crate::lang::translate(&descriptions.key.replace("%s", &key))
    {
        let color = u32::from_str_radix(&descriptions.color, 16).unwrap_or(GRAY);
        lines.push(TooltipLine::new(text.to_owned(), common::rgb(color)));
    }
    Some(lines)
}

/// The export's modifiers of `id` as the `attribute_modifiers` form, for a
/// stack that sets none.
pub fn modifiers(id: &str) -> Option<Value> {
    let item = TOOLTIPS.items.get(short(id))?;
    let entries = item
        .modifiers
        .iter()
        .filter(|modifier| modifier.amount != 0.0);
    Some(entries.map(modifier_form).collect())
}

fn modifier_form(modifier: &Modifier) -> Value {
    let operation = ["add_value", "add_multiplied_base", "add_multiplied_total"];
    let bare = modifier.attribute.strip_prefix("generic.");
    let mut form = serde_json::json!({
        "type": bare.unwrap_or(&modifier.attribute),
        "id": match modifier.id.as_str() {
            BASE_DAMAGE => "base_attack_damage",
            BASE_SPEED => "base_attack_speed",
            id => id,
        },
        "amount": modifier.amount,
        "operation": operation.get(usize::from(modifier.operation)).unwrap_or(&operation[0]),
        "slot": modifier.slot,
    });
    if bare.is_none() {
        // The native names don't cover a mod's attribute, so its line comes
        // ready made.
        let (kind, color) = if modifier.amount > 0.0 {
            ("plus", "blue")
        } else {
            ("take", "red")
        };
        let scale = if modifier.operation == 0 { 1.0 } else { 100.0 };
        form["display"] = serde_json::json!({"type": "override", "value": {
            "translate": format!("attribute.modifier.{kind}.{}", modifier.operation),
            "with": [decimal(modifier.amount.abs() * scale), {"translate": modifier.name}],
            "color": color,
        }});
    }
    form
}

/// Whether a plain stack of `id` protects its wearer (`ArmorItem`).
pub fn has_armor(id: &str) -> bool {
    let item = TOOLTIPS.items.get(short(id));
    item.is_some_and(|item| {
        let worn = |slot: &str| matches!(slot, "head" | "chest" | "legs" | "feet");
        let armor = |modifier: &Modifier| modifier.attribute == "generic.armor";
        item.modifiers.iter().any(|m| worn(&m.slot) && armor(m))
    })
}

/// A potion's modifier, from the line that says it.
fn modifier_in(line: &Value) -> Option<Modifier> {
    let (sign, operation) = key_of(line)?
        .strip_prefix("attribute.modifier.")?
        .split_once('.')?;
    let operation = operation.parse().ok()?;
    let with = line.get("with")?;
    let amount: f64 = with.get(0)?.as_str()?.parse().ok()?;
    let name = key_of(with.get(1)?)?;
    let amount = if operation == 0 {
        amount
    } else {
        amount / 100.0
    };
    Some(Modifier {
        slot: "potion".to_owned(),
        attribute: name
            .strip_prefix("attribute.name.")
            .unwrap_or(name)
            .to_owned(),
        name: name.to_owned(),
        amount: if sign == "take" { -amount } else { amount },
        operation,
        id: String::new(),
    })
}

/// A food's worth, as the mod with the icons draws it: a drumstick for every
/// two points and a word for its saturation. One with a bad effect looks and
/// reads worse; a mod's own food isn't known to have one.
fn food_rows(id: &str) -> Vec<TooltipLine> {
    let Ok(item) = id.parse::<ItemKind>() else {
        return Vec::new();
    };
    match pomme_item::defaults::component::<Food>(item) {
        Some(food) if food.nutrition > 0 => {
            let (row, word) = food_row(food.nutrition as u32, food.saturation, is_bad(item));
            let word = TooltipLine::new(translated(&word), common::rgb(GRAY));
            vec![TooltipLine::from_spans(row), word]
        }
        _ => Vec::new(),
    }
}

/// Whether eating it may give an effect nobody wants.
fn is_bad(item: ItemKind) -> bool {
    let eaten = pomme_item::defaults::component::<Consumable>(item);
    eaten.is_some_and(|eaten| {
        eaten.on_consume_effects.iter().any(|effect| match effect {
            ConsumeEffect::ApplyEffects { effects, .. } => effects.iter().any(|effect| {
                let name = effect.id.to_string();
                let mut known = crate::mob_effect::all();
                known.any(|info| info.name == short(&name) && !info.beneficial)
            }),
            _ => false,
        })
    })
}

/// The drumsticks, each on its empty one, and the key of the word.
fn food_row(nutrition: u32, saturation: f32, bad: bool) -> (Vec<TextSpan>, String) {
    /// More than so many are one and a number.
    const MOST: u32 = 4;
    let word = match saturation {
        s if s >= 19.0 => 5,
        s if s >= 10.0 => 0,
        s if s >= 8.0 => 1,
        s if s >= 6.0 => 2,
        s if s >= 2.0 => 3,
        _ => 4,
    };
    let (look, tone) = if bad { ("_hunger", "bad_") } else { ("", "") };
    let drumstick = |kind: &str, advance: u8| {
        let texture = format!("minecraft:gui/sprites/hud/food_{kind}{look}");
        icon(&texture, 1, advance)
    };
    let half = nutrition % 2 != 0;
    let all = nutrition.div_ceil(2);
    let short_form = all > MOST;
    let drawn = if short_form { 1 } else { all };
    let mut spans = Vec::new();
    for place in 1..=drawn {
        let kind = if half && place == drawn {
            "half"
        } else {
            "full"
        };
        let advance = if short_form { 10 } else { 9 };
        spans.extend([drumstick("empty", 0), drumstick(kind, advance)]);
    }
    if short_form {
        let half = if half { ".5" } else { "" };
        let count = format!("x{}{half}", nutrition / 2);
        spans.push(TextSpan::new(count, common::rgb(0x66_6666)));
    }
    (spans, format!("quark.misc.{tone}saturation{word}"))
}

/// The modifiers as a row of icons under the name, where a mod draws them so.
/// [`shows_icons`] tells if it does now. `visible` tells which components the
/// stack doesn't hide; a potion's modifiers go by its effects.
pub fn icon_row(
    id: &str,
    components: Components<'_>,
    visible: impl Fn(&str) -> bool,
) -> Vec<TooltipLine> {
    let Some(icons) = ICONS.as_ref().filter(|_| !shift_held()) else {
        // The mod that has icons draws food so whatever is held.
        return if ICONS.is_some() {
            food_rows(id)
        } else {
            Vec::new()
        };
    };
    let potion = potion_lines(short(id), components);
    let part = potion
        .as_ref()
        .map_or("attribute_modifiers", |_| "potion_contents");
    if !visible(part) {
        return food_rows(id);
    }
    let lines = potion.as_deref();
    let Some(modifiers) = modifiers_of(id, components, lines) else {
        return food_rows(id);
    };
    let worn = WORN.lock().unwrap_or_else(PoisonError::into_inner);
    let gear = Gear {
        modifiers,
        sharpness: sharpness(components),
    };
    let mut lines = rows(icons, &gear, &worn);
    drop(worn);
    let item = TOOLTIPS.items.get(short(id));
    if let Some(speed) = item.and_then(|item| mining_speed(item, components))
        && let Some(row) = lines.first_mut()
    {
        let plus = row
            .spans
            .last()
            .is_some_and(|last| last.text == icons.other);
        if plus {
            row.spans.push(TextSpan::new(" ".to_owned(), common::WHITE));
        }
        row.spans.extend(speed);
    }
    lines.extend(food_rows(id));
    lines
}

/// The modifiers of a stack: its own, a potion's, whose `lines` these are, or
/// its item's. `None` for an item the export doesn't know.
fn modifiers_of(
    id: &str,
    components: Components<'_>,
    lines: Option<&[Value]>,
) -> Option<Cow<'static, [Modifier]>> {
    let own = component(components, "attribute_modifiers").and_then(Value::as_array);
    Some(match (own, lines) {
        (Some(own), _) => own.iter().filter_map(modifier_of).collect(),
        (None, Some(lines)) => lines.iter().filter_map(modifier_in).collect(),
        (None, None) => Cow::Borrowed(&TOOLTIPS.items.get(short(id))?.modifiers[..]),
    })
}

/// What a stack does to who has it in the slot it is for.
#[derive(Clone)]
struct Gear {
    modifiers: Cow<'static, [Modifier]>,
    sharpness: f64,
}

/// The slots gear goes to, in the order [`see_worn`] takes them.
const SLOTS: [&str; 6] = ["head", "chest", "legs", "feet", "mainhand", "offhand"];

#[derive(Default)]
struct Worn([Option<(ItemStackData, Gear)>; 6]);

impl Worn {
    fn at(&self, slot: &str) -> Option<&Gear> {
        let at = SLOTS.iter().position(|name| *name == slot)?;
        self.0[at].as_ref().map(|(_, gear)| gear)
    }
}

static WORN: Mutex<Worn> = Mutex::new(Worn([const { None }; 6]));

/// Tells what the player has on and in hand, which the row of icons is
/// compared with.
pub fn see_worn(stacks: [Option<&ItemStackData>; 6], registries: &RegistryHolder) {
    if ICONS.is_none() {
        return;
    }
    let mut worn = WORN.lock().unwrap_or_else(PoisonError::into_inner);
    for (known, stack) in worn.0.iter_mut().zip(stacks) {
        if known.as_ref().map(|(stack, _)| stack) == stack {
            continue;
        }
        *known = stack.map(|stack| {
            let json = crate::net::item_codec::stack_json(stack, registries);
            let components = json.get("components").and_then(Value::as_object);
            let gear = Gear {
                modifiers: modifiers_of(&stack.kind.to_string(), components, None)
                    .unwrap_or_default(),
                sharpness: sharpness(components),
            };
            (stack.clone(), gear)
        });
    }
}

/// A stack's own modifier, back in 1.20.1's names.
fn modifier_of(form: &Value) -> Option<Modifier> {
    let text = |key: &str| form.get(key).and_then(Value::as_str);
    let attribute = short(text("type")?);
    let id = short(text("id")?);
    Some(Modifier {
        slot: text("slot").unwrap_or("any").to_owned(),
        attribute: format!("generic.{attribute}"),
        name: format!("attribute.name.{attribute}"),
        amount: form.get("amount")?.as_f64()?,
        operation: match text("operation")? {
            "add_value" => 0,
            "add_multiplied_base" => 1,
            _ => 2,
        },
        id: match id {
            "base_attack_damage" => BASE_DAMAGE,
            "base_attack_speed" => BASE_SPEED,
            id => id,
        }
        .to_owned(),
    })
}

/// `DamageEnchantment.getDamageBonus` against a mob of no kind.
fn sharpness(components: Components<'_>) -> f64 {
    let level = component(components, "enchantments")
        .and_then(|levels| levels.get("minecraft:sharpness")?.as_f64())
        .unwrap_or(0.0);
    if level > 0.0 { level * 0.5 + 0.5 } else { 0.0 }
}

/// One row per slot, each attribute once, in the order they are listed, then
/// what only the gear `worn` there has.
fn rows(icons: &Icons, gear: &Gear, worn: &Worn) -> Vec<TooltipLine> {
    let mut slots: Vec<&str> = Vec::new();
    for modifier in gear.modifiers.iter() {
        if !slots.contains(&modifier.slot.as_str()) {
            slots.push(&modifier.slot);
        }
    }
    let row = |slot: &str| {
        let own = gear.attributes(slot);
        let has = |name: &&str| gear.value(icons, slot, name).is_some_and(|v| v != 0.0);
        let worn = worn
            .at(slot)
            .filter(|worn| !worn.attributes(slot).is_empty());
        let mut spans = Vec::new();
        if own.iter().any(has) {
            let lost = worn.map(|worn| worn.attributes(slot)).unwrap_or_default();
            let lost = lost.into_iter().filter(|name| !own.contains(name));
            let own = own.iter().copied().filter(|name| has(name));
            for attribute in own.chain(lost) {
                let Some(icon) = icons.icons.get(attribute) else {
                    continue;
                };
                let value = gear.value(icons, slot, attribute).unwrap_or(0.0);
                let than = worn.map(|worn| worn.value(icons, slot, attribute).unwrap_or(0.0));
                let change = than.and_then(|than| value.partial_cmp(&than));
                spans.extend(entry(icons, icon, icon.shows_in(slot), value, change));
            }
        }
        if own.iter().any(|name| !icons.icons.contains_key(*name)) {
            spans.push(TextSpan::new(icons.other.clone(), common::rgb(0xFF_FF55)));
        }
        (!spans.is_empty()).then(|| TooltipLine::from_spans(spans))
    };
    slots.into_iter().filter_map(row).collect()
}

impl Icon {
    fn shows_in(&self, slot: &str) -> Shows {
        match slot {
            "mainhand" => self.mainhand.unwrap_or(self.shows),
            _ => self.shows,
        }
    }
}

impl Gear {
    /// What it changes in `slot`, each once.
    fn attributes(&self, slot: &str) -> Vec<&str> {
        let mut found: Vec<&str> = Vec::new();
        for modifier in self.modifiers.iter().filter(|m| m.slot == slot) {
            if !found.contains(&modifier.attribute.as_str()) {
                found.push(&modifier.attribute);
            }
        }
        found
    }

    /// The number shown for `attribute`; `None` if it isn't changed or has no
    /// icon.
    fn value(&self, icons: &Icons, slot: &str, attribute: &str) -> Option<f64> {
        let shows = icons.icons.get(attribute)?.shows_in(slot);
        let of = |m: &&Modifier| m.slot == slot && m.attribute == attribute;
        let same = self.modifiers.iter().filter(of);
        same.clone().next()?;
        let base = match (shows, attribute) {
            (Shows::Multiplier, "generic.movement_speed") => 0.1,
            (Shows::Multiplier, "forge:entity_gravity") => 0.08,
            (Shows::Multiplier, _) => 1.0,
            _ => 0.0,
        };
        let mut value = total(base, same);
        if let Shows::Multiplier = shows {
            value /= base;
        }
        if attribute == "generic.attack_damage" && slot == "mainhand" {
            value += self.sharpness;
        }
        Some(value)
    }
}

/// What the modifiers of one attribute come to, a weapon's own damage and
/// speed on top of the player's, and all on top of `base`.
fn total<'a>(base: f64, modifiers: impl Iterator<Item = &'a Modifier> + Clone) -> f64 {
    let sum = |operation| {
        let of = modifiers.clone().filter(move |m| m.operation == operation);
        of.map(|m| m.amount)
    };
    let own: f64 = modifiers
        .clone()
        .map(|modifier| match modifier.id.as_str() {
            BASE_DAMAGE => 1.0,
            BASE_SPEED => 4.0,
            _ => 0.0,
        })
        .sum();
    let added = base + own + sum(0).sum::<f64>();
    let scale = sum(1).sum::<f64>() + sum(2).map(|by| 1.0 + by).product::<f64>();
    // With nothing to scale, the scaling is all there is to show.
    if added == 0.0 {
        scale - 1.0
    } else {
        added * scale
    }
}

/// `change` is how `value` compares with what is worn.
fn entry(
    icons: &Icons,
    of: &Icon,
    shows: Shows,
    value: f64,
    change: Option<std::cmp::Ordering>,
) -> Vec<TextSpan> {
    use std::cmp::Ordering::{Equal, Greater, Less};

    let sign = if value > 0.0 { "+" } else { "" };
    let text = match shows {
        Shows::Flat => decimal(value),
        Shows::Difference => format!("{sign}{}", decimal(value)),
        Shows::Percentage => format!("{sign}{}%", decimal(value * 100.0)),
        Shows::Multiplier => format!("{}x", decimal(value)),
    };
    let less = match shows {
        Shows::Multiplier => value < 1.0,
        _ => value < 0.0,
    };
    // The comparison's colour, white too, goes over the number's own.
    let (color, arrow) = match change {
        Some(Greater) => (0x55_FF55, Some(&icons.better)),
        Some(Less) => (0xFF_5555, Some(&icons.worse)),
        Some(Equal) => (0xFF_FFFF, None),
        None if less => (0xFF_5555, None),
        None => (0xFF_FFFF, None),
    };
    let text = TextSpan::new(format!("{text}  "), common::rgb(color));
    match arrow {
        Some(arrow) => vec![icon(&of.texture, 0, 0), bobbing(arrow), text],
        None => vec![icon(&of.texture, 0, 12), text],
    }
}

/// An arrow over the icon before it, up for half a second, then down.
fn bobbing(texture: &str) -> TextSpan {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    let low = START.elapsed().as_millis() % 1000 < 500;
    let mut arrow = icon(texture, 2, 12);
    if let Some(InlineObject::Picture(picture)) = &mut arrow.inline_object {
        picture.up = if low { 2 } else { 3 };
        picture.size = 13;
    }
    arrow
}

/// A picture in a row, nine pixels a side.
fn icon(texture: &str, left: i8, advance: u8) -> TextSpan {
    let mut icon = TextSpan::new("\u{FFFC}".to_owned(), common::WHITE);
    icon.inline_object = Some(InlineObject::Picture(Picture {
        texture: texture.to_owned(),
        left,
        up: 1,
        size: 9,
        advance,
    }));
    icon
}

pub fn picture(texture: &str) -> TextSpan {
    let mut picture = TextSpan::new("\u{FFFC}".to_owned(), common::WHITE);
    picture.inline_object = Some(InlineObject::AtlasSprite {
        atlas: LOOSE_TEXTURE.to_owned(),
        sprite: texture.to_owned(),
    });
    picture
}

/// `ItemStack.ATTRIBUTE_MODIFIER_FORMAT`, at most two decimals.
fn decimal(value: f64) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

pub(super) fn read(lines: &[Value]) -> Vec<TooltipLine> {
    let texts = lines
        .iter()
        .filter_map(|line| Component::from_value(line).ok());
    texts
        .flat_map(|text| super::chat::component_tooltip_lines(&text))
        .collect()
}

fn translated(key: &str) -> String {
    crate::lang::translate(key).unwrap_or(key).to_owned()
}

/// Forge's `GatherComponents`: a tooltip that fits on neither side of the
/// cursor is wrapped to the wider one. `None` when it fits, or without a
/// pack. `width` measures in gui units, as `cursor` and `screen` are.
pub fn wrapped(
    lines: &[TooltipLine],
    (cursor, screen): (f32, f32),
    width: &dyn Fn(&[TextSpan]) -> f32,
) -> Option<Vec<TooltipLine>> {
    pomme_modpack::active()?;
    let widest = lines
        .iter()
        .map(|line| width(&line.spans))
        .fold(0.0, f32::max);
    if cursor + 12.0 + widest + 4.0 <= screen || cursor - 16.0 - widest >= 4.0 {
        return None;
    }
    let room = if cursor > screen / 2.0 {
        cursor - 12.0 - 8.0
    } else {
        screen - 16.0 - cursor
    };
    let wrap = |line: &TooltipLine| {
        if width(&line.spans) <= room {
            return vec![line.clone()];
        }
        let parts = super::chat::wrap_spans(&line.spans, room, width);
        parts.into_iter().map(TooltipLine::from_spans).collect()
    };
    Some(lines.iter().flat_map(wrap).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icons() -> Icons {
        let json = include_str!("../../../modded/compat/quark.json");
        let file: Value = serde_json::from_str(json).unwrap();
        serde_json::from_value(file["attribute_icons"].clone()).unwrap()
    }

    fn modifier(slot: &str, attribute: &str, amount: f64, operation: u8, id: &str) -> Modifier {
        Modifier {
            slot: slot.to_owned(),
            attribute: attribute.to_owned(),
            name: String::new(),
            amount,
            operation,
            id: id.to_owned(),
        }
    }

    fn text(line: &TooltipLine) -> String {
        line.spans.iter().map(|span| span.text.as_str()).collect()
    }

    #[test]
    fn a_mods_name_is_told_from_a_tabs() {
        let line = |italic| {
            let mut span = TextSpan::new("Twigs".to_owned(), common::rgb(0x55_55FF));
            span.italic = italic;
            TooltipLine::from_spans(vec![span])
        };
        assert!(names_a_mod(&line(true)));
        assert!(!names_a_mod(&line(false)));
        assert!(!names_a_mod(&TooltipLine::from_spans(Vec::new())));
    }

    #[test]
    fn the_icon_row_reads_as_the_real_client_shows_it() {
        let sword = [
            modifier("mainhand", "generic.attack_damage", 5.0, 0, BASE_DAMAGE),
            modifier(
                "mainhand",
                "generic.attack_speed",
                -2.4000000953674316,
                0,
                BASE_SPEED,
            ),
        ];
        let gear = |modifiers: &[Modifier], sharpness| Gear {
            modifiers: modifiers.to_vec().into(),
            sharpness,
        };
        let sword = gear(&sword, 2.0);
        let rows = super::rows(&icons(), &sword, &Worn::default());
        assert_eq!(rows.len(), 1);
        assert_eq!(text(&rows[0]), "\u{FFFC}8  \u{FFFC}1.6  ");

        let boots = [
            modifier("feet", "generic.armor", 1.0, 0, "a"),
            modifier("feet", "generic.armor_toughness", 0.0, 0, "a"),
            modifier("feet", "mod:thing", 1.0, 0, "b"),
        ];
        let boots = gear(&boots, 0.0);
        let rows = super::rows(&icons(), &boots, &Worn::default());
        assert_eq!(text(&rows[0]), "\u{FFFC}1  [+]");

        // Beside better armour that also has toughness and some weight.
        let worn = [
            modifier("feet", "generic.armor", 3.0, 0, "a"),
            modifier("feet", "generic.knockback_resistance", 0.1, 0, "a"),
        ];
        let stack = ItemStackData::from(ItemKind::DiamondBoots);
        let mut on = Worn::default();
        on.0[3] = Some((stack.clone(), gear(&worn, 0.0)));
        let rows = super::rows(&icons(), &boots, &on);
        assert_eq!(text(&rows[0]), "\u{FFFC}\u{FFFC}1  \u{FFFC}\u{FFFC}0%  [+]");
        assert_eq!(rows[0].spans[2].color, common::rgb(0xFF_5555));

        on.0[3] = Some((stack, boots.clone()));
        let rows = super::rows(&icons(), &boots, &on);
        assert_eq!(text(&rows[0]), "\u{FFFC}1  [+]");
    }

    #[test]
    fn food_is_drumsticks_on_empty_ones() {
        let looks = |nutrition, bad| {
            let (row, _) = food_row(nutrition, 0.0, bad);
            let look = |span: &TextSpan| match &span.inline_object {
                Some(InlineObject::Picture(picture)) => {
                    picture.texture.rsplit('/').next().unwrap().to_owned()
                }
                _ => span.text.to_string(),
            };
            row.iter().map(look).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(looks(2, false), "food_empty food_full");
        assert_eq!(looks(3, false), "food_empty food_full food_empty food_half");
        assert_eq!(looks(1, true), "food_empty_hunger food_half_hunger");
        assert_eq!(looks(8, false).matches("full").count(), 4);
        assert_eq!(looks(9, false), "food_empty food_half x4.5");
        assert_eq!(looks(10, false), "food_empty food_full x5");
        assert_eq!(food_row(4, 0.8, true).1, "quark.misc.bad_saturation4");
        assert_eq!(food_row(8, 12.8, false).1, "quark.misc.saturation0");
        assert!(is_bad(ItemKind::RottenFlesh) && is_bad(ItemKind::Pufferfish));
        assert!(!is_bad(ItemKind::GoldenApple) && !is_bad(ItemKind::Bread));
    }

    #[test]
    fn a_held_key_shows_its_own_lines() {
        let item: Item = serde_json::from_str(
            r#"{"text":["Hold Shift"],"after":["Mod"],"held":{"shift":{"text":["a","b"],"after":["Mod"]}}}"#,
        )
        .unwrap();
        assert_eq!(item.lines(0).0.len(), 1);
        assert_eq!(
            item.lines(1),
            (&item.held["shift"].text[..], &item.after[..])
        );
        // One the item doesn't listen to changes nothing.
        assert_eq!(item.lines(2).0.len(), 1);
        assert_eq!(item.lines(3).0.len(), 2);
    }

    #[test]
    fn efficiency_adds_to_the_mining_speed() {
        let line = serde_json::json!({"text": " ", "extra": [
            {"translate": "speed", "fallback": "%s Mining Speed", "with": ["8"]}]});
        assert_eq!(speed_in(&line, "speed"), Some("8"));
        assert_eq!(speed_in(&line, "other"), None);
        let levels = serde_json::json!({"minecraft:enchantments": {"minecraft:efficiency": 5}});
        let bonus = efficiency(levels.as_object());
        assert_eq!(bonus, 26.0);
        let faster = faster(&line, "speed", bonus);
        assert_eq!(speed_in(&faster, "speed"), Some("34"));
        assert_eq!(efficiency(None), 0.0);
        let odd = serde_json::json!("Mod");
        assert_eq!(super::faster(&odd, "speed", bonus), odd);
    }

    #[test]
    fn custom_effects_join_the_potions_own() {
        let line = |key: &str| serde_json::json!({"translate": key});
        let slow = CustomEffect::read(&serde_json::json!({
            "Id": 99, "forge:id": "minecraft:slowness", "Amplifier": 1, "Duration": 400,
        }));
        let slow = slow.unwrap();
        let drawn = slow.line(1.0);
        assert_eq!(drawn["with"][1], "00:20");
        assert_eq!(drawn["with"][0]["with"][1]["translate"], "potion.potency.1");
        assert_eq!(slow.line(1.0)["color"], "red");
        assert_eq!(slow.line(0.25)["with"][1], "00:05");
        assert_eq!(clock(3661), "01:01:01");

        let modifier = serde_json::json!({
            "translate": "attribute.modifier.take.2",
            "with": ["15", line("attribute.name.generic.movement_speed")],
        });
        let slowness = Potion {
            name: "slowness".to_owned(),
            color: 0,
            drink: vec![
                serde_json::json!({
                    "translate": "potion.withDuration",
                    "with": [line("effect.minecraft.slowness"), "01:30"],
                }),
                serde_json::json!({"text": ""}),
                line(WHEN_DRUNK),
                modifier,
            ],
            lingering: Vec::new(),
            arrow: Vec::new(),
        };
        let modifiers = slow.modifiers([&slowness].into_iter());
        assert_eq!(modifiers[0]["with"][0], "30");

        let effects = || vec![line("new")];
        let own = with_effects(slowness.drink.clone(), effects(), modifiers.clone());
        let keys: Vec<_> = own.iter().map(|line| key_of(line).unwrap_or("")).collect();
        let take = "attribute.modifier.take.2";
        assert_eq!(
            keys,
            ["potion.withDuration", "new", "", WHEN_DRUNK, take, take]
        );
        let alone = with_effects(vec![line("effect.none")], effects(), modifiers);
        assert_eq!(alone.len(), 4);
        assert_eq!(with_effects(Vec::new(), effects(), Vec::new()).len(), 1);
    }

    #[test]
    fn a_potions_line_becomes_its_icon() {
        let line = serde_json::json!({"translate": "attribute.modifier.plus.2",
            "with": ["40", {"translate": "attribute.name.generic.movement_speed"}]});
        let speed = Gear {
            modifiers: vec![modifier_in(&line).unwrap()].into(),
            sharpness: 0.0,
        };
        assert_eq!(
            text(&super::rows(&icons(), &speed, &Worn::default())[0]),
            "\u{FFFC}1.4x  "
        );
    }

    #[test]
    fn a_modifier_survives_the_native_form() {
        let sword = modifier("mainhand", "generic.attack_damage", 5.0, 0, BASE_DAMAGE);
        let back = modifier_of(&modifier_form(&sword)).unwrap();
        assert_eq!((back.attribute, back.id), (sword.attribute, sword.id));
        let reach = modifier_form(&modifier("mainhand", "forge:entity_reach", 2.0, 0, "x"));
        assert_eq!(reach["display"]["value"]["with"][0], "2");
    }
}
