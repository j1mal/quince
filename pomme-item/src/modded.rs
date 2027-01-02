//! Default components for the active mod pack's items: what a plain item has
//! under the item's own name and model, and what the export's `items.json`
//! says of its stack size, durability and use. An export without that file
//! leaves every item plain.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use pomme_protocol::wire::write_utf;
use pomme_registry::builtin::{DataComponentKind, ItemKind, SoundEvent};
use pomme_registry::{Holder, HolderSet, Identifier, Registry};
use serde::Deserialize;
use serde_json::Value;

use crate::components::*;

/// A component an item has, and its wire bytes.
pub(crate) type Own = (DataComponentKind, Box<[u8]>);
type Defaults = Vec<Own>;

/// `Consumable`'s effects and the sound of a sword's or armour's own code
/// aren't exported: they are the server's to apply.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Properties {
    max_stack_size: Option<i32>,
    max_damage: Option<i32>,
    rarity: Option<String>,
    food: Option<FoodProperties>,
    consume: Option<Consume>,
    tool: Option<ToolProperties>,
    equipment: Option<Equipment>,
    /// The text its name is, if not the one every item of its name has.
    name: Option<Value>,
}

#[derive(Clone, Debug, Deserialize)]
struct FoodProperties {
    nutrition: i32,
    saturation_modifier: f32,
    always_edible: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct Consume {
    ticks: u16,
    animation: String,
    sound: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct ToolProperties {
    sword: bool,
    /// Block tag to mining speed.
    speeds: BTreeMap<String, f32>,
    level: Option<i32>,
    /// The mods' own `needs_*_tool` tags it isn't good enough for.
    #[serde(default)]
    too_hard: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct Equipment {
    slot: String,
    sound: String,
}

/// One item of a mod's that plays a record in a jukebox.
#[derive(Clone, Debug, Deserialize)]
pub struct Record {
    pub sound: String,
    pub ticks: u32,
}

/// How a mod's item is held while in use, until it is let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldUse {
    pub animation: ItemUseAnimation,
    pub ticks: i32,
    /// It only starts with something to shoot.
    pub needs_ammo: bool,
}

#[derive(Deserialize)]
struct Hold {
    ticks: i32,
    animation: String,
    #[serde(default)]
    needs_ammo: bool,
}

impl Hold {
    fn read(&self) -> Option<HeldUse> {
        Some(HeldUse {
            animation: ItemUseAnimation::from_name(&self.animation)?,
            ticks: self.ticks,
            needs_ammo: self.needs_ammo,
        })
    }
}

/// How `item` is held while in use, if it is a mod's.
pub fn held_use(item: ItemKind) -> Option<&'static HeldUse> {
    #[derive(Deserialize)]
    struct Row {
        hold: Option<Hold>,
    }
    static TABLE: OnceLock<HashMap<String, HeldUse>> = OnceLock::new();
    if (item.to_u32() as usize) < ItemKind::ALL.len() {
        return None;
    }
    TABLE
        .get_or_init(|| {
            exported::<Row>()
                .into_iter()
                .filter_map(|(name, row)| Some((name, row.hold?.read()?)))
                .collect()
        })
        .get(item.to_str())
}

/// Whether `item` is the crossbow or a mod's.
pub fn is_crossbow(item: ItemKind) -> bool {
    item == ItemKind::Crossbow
        || held_use(item).is_some_and(|held| held.animation == ItemUseAnimation::Crossbow)
}

/// Whether a block takes the click of one who sneaks with `item`, as
/// Forge's `doesSneakBypassUse` says of mods' tools.
pub fn clicks_sneaking(item: ItemKind) -> bool {
    #[derive(Deserialize)]
    struct Row {
        #[serde(default)]
        sneak_clicks: bool,
    }
    static NAMES: OnceLock<HashSet<String>> = OnceLock::new();
    if (item.to_u32() as usize) < ItemKind::ALL.len() {
        return false;
    }
    NAMES
        .get_or_init(|| {
            let rows = exported::<Row>().into_iter();
            let rows = rows.filter(|(_, row)| row.sneak_clicks);
            rows.map(|(name, _)| name).collect()
        })
        .contains(item.to_str())
}

/// The bars GregTech draws on a tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolBars {
    Plain,
    /// It shows its charge too.
    Electric,
}

/// The bars `item` has in place of the game's, if it is such a tool.
pub fn tool_bars(item: ItemKind) -> Option<ToolBars> {
    #[derive(Deserialize)]
    struct Row {
        tool_bars: Option<ToolBars>,
    }
    static TABLE: OnceLock<HashMap<String, ToolBars>> = OnceLock::new();
    if (item.to_u32() as usize) < ItemKind::ALL.len() {
        return None;
    }
    let table = TABLE.get_or_init(|| {
        let rows = exported::<Row>().into_iter();
        rows.filter_map(|(name, row)| Some((name, row.tool_bars?)))
            .collect()
    });
    table.get(item.to_str()).copied()
}

/// The export's `items.json` with each value as `T` reads it.
fn exported<T: for<'de> Deserialize<'de>>() -> HashMap<String, T> {
    let Some(pack) = pomme_modpack::active() else {
        return HashMap::new();
    };
    pack.optional_table("items").unwrap_or_default()
}

/// The record the item `name` is, if a mod's.
pub fn record(name: &str) -> Option<&'static Record> {
    #[derive(Deserialize)]
    struct Row {
        record: Option<Record>,
    }
    static TABLE: OnceLock<HashMap<String, Record>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            let rows = exported::<Row>().into_iter();
            rows.filter_map(|(name, row)| Some((name, row.record?)))
                .collect()
        })
        .get(name)
}

/// `item`'s defaults, `item` being past the builtin ones.
pub(crate) fn defaults(item: ItemKind) -> &'static [(DataComponentKind, Box<[u8]>)] {
    static TABLE: OnceLock<Vec<Defaults>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let blocks: HashSet<&str> = pomme_modpack::active()
            .into_iter()
            .flat_map(|pack| pack.registries.modded("block"))
            .collect();
        let properties = exported::<Properties>();
        (ItemKind::ALL.len() as u32..)
            .map_while(ItemKind::from_u32)
            .map(|item| {
                let name = item.to_str();
                let mut defaults = plain(name, blocks.contains(name));
                if let Some(properties) = properties.get(name) {
                    properties.apply(&mut defaults);
                }
                defaults
            })
            .collect()
    });
    table
        .get(item.to_u32() as usize - ItemKind::ALL.len())
        .map_or(&[], Vec::as_slice)
}

/// The defaults of a builtin `item` that is another in the pack: its version
/// or a mod may stack a potion or not let a pie be eaten.
pub(crate) fn changed(item: ItemKind) -> Option<&'static [Own]> {
    static TABLE: OnceLock<HashMap<ItemKind, Defaults>> = OnceLock::new();
    pomme_modpack::active()?;
    let table = TABLE.get_or_init(|| {
        let properties = exported::<Properties>();
        let changed = ItemKind::ALL.iter().filter_map(|item| {
            let own = crate::defaults::vanilla(*item)?;
            // The export names the game's own items without a namespace.
            let properties = properties.get(short(item.to_str()))?;
            let defaults = properties.over(own);
            (defaults != own).then_some((*item, defaults))
        });
        changed.collect()
    });
    table.get(&item).map(Vec::as_slice)
}

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

/// A stick's defaults as the item `name`, which is one of a block if `block`.
fn plain(name: &str, block: bool) -> Defaults {
    crate::defaults::of(ItemKind::Stick)
        .iter()
        .filter(|(kind, _)| *kind != DataComponentKind::CookingFuel)
        .map(|(kind, value)| {
            let value = match kind {
                DataComponentKind::ItemModel => {
                    let mut value = Vec::new();
                    write_utf(&mut value, name);
                    value.into()
                }
                DataComponentKind::ItemName => translated(&description_id(name, block)),
                _ => value.clone(),
            };
            (*kind, value)
        })
        .collect()
}

impl Properties {
    /// `own`, a builtin item's defaults, as the pack has it: how it stacks and
    /// wears, its rarity, its food and that it can be worn. The rest of it
    /// stays, as does how it is eaten, which the export knows less of.
    fn over(&self, own: &[Own]) -> Defaults {
        let mut defaults = own.to_vec();
        let known = Self {
            max_stack_size: self.max_stack_size,
            max_damage: self.max_damage,
            rarity: self.rarity.clone().or(Some("common".to_owned())),
            food: self.food.clone(),
            // Saddles and the like can be, but not as the export means it.
            equipment: self.equipment.clone().filter(|_| {
                let worn =
                    |(kind, _): &(DataComponentKind, _)| *kind == DataComponentKind::Equippable;
                !own.iter().any(worn)
            }),
            ..Self::default()
        };
        if self.food.is_none() {
            let was = defaults.len();
            defaults.retain(|(kind, _)| *kind != DataComponentKind::Food);
            if defaults.len() < was && self.consume.is_none() {
                defaults.retain(|(kind, _)| *kind != DataComponentKind::Consumable);
            }
        }
        known.apply(&mut defaults);
        defaults
    }

    fn apply(&self, defaults: &mut Defaults) {
        if let Some(count) = self.max_stack_size {
            set(
                defaults,
                &MaxStackSize {
                    count: count.max(1),
                },
            );
        }
        if let Some(amount) = self.max_damage.filter(|max| *max > 0) {
            set(defaults, &MaxDamage { amount });
            set(defaults, &Damage { amount: 0 });
        }
        if let Some(rarity) = self.rarity.as_deref().and_then(Rarity::from_name) {
            set(defaults, &rarity);
        }
        if let Some(food) = &self.food {
            set(
                defaults,
                &Food {
                    nutrition: food.nutrition,
                    // `FoodConstants.saturationByModifier`.
                    saturation: food.nutrition as f32 * food.saturation_modifier * 2.0,
                    can_always_eat: food.always_edible,
                },
            );
        }
        if let Some(consumable) = self.consume.as_ref().and_then(Consume::component) {
            set(defaults, &consumable);
        }
        if let Some(tool) = &self.tool {
            set(defaults, &tool.component());
        }
        if let Some(equippable) = self.equipment.as_ref().and_then(Equipment::component) {
            set(defaults, &equippable);
        }
        if let Some(name) = &self.name {
            let own = defaults.iter_mut();
            for (_, value) in own.filter(|(kind, _)| *kind == DataComponentKind::ItemName) {
                *value = text(name);
            }
        }
    }
}

/// Puts `value` in place, keeping component order.
fn set<T: Component>(defaults: &mut Defaults, value: &T) {
    let value = value.to_bytes();
    match defaults.binary_search_by_key(&T::KIND, |(kind, _)| *kind) {
        Ok(at) => defaults[at].1 = value,
        Err(at) => defaults.insert(at, (T::KIND, value)),
    }
}

fn sound(name: &str) -> Option<Sound> {
    let location: Identifier = name.parse().ok()?;
    Some(match name.parse::<SoundEvent>() {
        Ok(event) => Holder::Reference(event),
        Err(_) => Holder::Direct(CustomSound {
            location,
            fixed_range: None,
        }),
    })
}

impl Consume {
    fn component(&self) -> Option<Consumable> {
        Some(Consumable {
            consume_seconds: seconds(self.ticks),
            animation: ItemUseAnimation::from_name(&self.animation)?,
            sound: sound(&self.sound)?,
            // `LivingEntity.triggerItemUseEffects` only threw crumbs for
            // food being eaten.
            has_consume_particles: self.animation == "eat",
            on_consume_effects: Vec::new(),
        })
    }
}

/// The time `Consumable.consumeTicks` truncates back to `ticks`.
fn seconds(ticks: u16) -> f32 {
    let seconds = f32::from(ticks) / 20.0;
    if (seconds * 20.0) as u16 == ticks {
        seconds
    } else {
        (f32::from(ticks) + 0.5) / 20.0
    }
}

impl ToolProperties {
    /// 1.20.1's `DiggerItem` and `SwordItem` as rules. Its tiers are the
    /// `needs_*_tool` tags, which later versions turned around.
    fn component(&self) -> Tool {
        let rule = |tag: &str, speed, correct_for_drops| ToolRule {
            blocks: HolderSet::Named {
                key: Identifier::new(tag),
                contents: Vec::new(),
            },
            speed,
            correct_for_drops,
        };
        let mut rules = Vec::new();
        if self.sword {
            rules.extend("cobweb".parse().ok().map(|cobweb| ToolRule {
                blocks: HolderSet::Direct {
                    contents: vec![cobweb],
                },
                speed: Some(15.0),
                correct_for_drops: Some(true),
            }));
            rules.push(rule("sword_efficient", Some(1.5), None));
        }
        if let Some(level) = self.level {
            let tiers = ["needs_stone_tool", "needs_iron_tool", "needs_diamond_tool"];
            let missing = (1..).zip(tiers).filter(|(needed, _)| level < *needed);
            rules.extend(missing.map(|(_, tag)| rule(tag, None, Some(false))));
        }
        let too_hard = self.too_hard.iter();
        rules.extend(too_hard.map(|tag| rule(tag, None, Some(false))));
        let speeds = self.speeds.iter();
        rules.extend(speeds.map(|(tag, speed)| rule(tag, Some(*speed), Some(true))));
        Tool {
            rules,
            default_mining_speed: 1.0,
            damage_per_block: if self.sword { 2 } else { 1 },
            can_destroy_blocks_in_creative: !self.sword,
        }
    }
}

impl Equipment {
    fn component(&self) -> Option<Equippable> {
        Some(Equippable {
            slot: EquipmentSlot::from_name(&self.slot)?,
            equip_sound: sound(&self.sound)?,
            asset_id: None,
            camera_overlay: None,
            allowed_entities: None,
            dispensable: true,
            swappable: true,
            damage_on_hurt: true,
            equip_on_interact: false,
            can_be_sheared: false,
            shearing_sound: sound("item.shears.snip")?,
        })
    }
}

/// Vanilla `Util.makeDescriptionId`.
fn description_id(name: &str, block: bool) -> String {
    let prefix = if block { "block" } else { "item" };
    format!("{prefix}.{}", name.replace([':', '/'], "."))
}

/// The network NBT of the component `{translate: key}`.
fn translated(key: &str) -> Box<[u8]> {
    text(&serde_json::json!({ "translate": key }))
}

const COMPOUND: u8 = 10;

/// The network NBT of a component that is written as JSON.
fn text(component: &Value) -> Box<[u8]> {
    let mut out = vec![COMPOUND];
    push_text(&mut out, component, 0);
    out.into()
}

/// What is in the compound of such a component, up to its end.
fn push_text(out: &mut Vec<u8>, component: &Value, depth: usize) {
    const BYTE: u8 = 1;
    const STRING: u8 = 8;
    const LIST: u8 = 9;
    const DEEPEST: usize = 16;
    fn push_string(out: &mut Vec<u8>, text: &str) {
        let end = text.floor_char_boundary(usize::from(u16::MAX));
        out.extend_from_slice(&(end as u16).to_be_bytes());
        out.extend_from_slice(&text.as_bytes()[..end]);
    }
    let field = |out: &mut Vec<u8>, kind, name: &str| {
        out.push(kind);
        push_string(out, name);
    };
    match component {
        Value::Object(fields) => {
            for (name, value) in fields {
                match value {
                    Value::String(value) => {
                        field(out, STRING, name);
                        push_string(out, value);
                    }
                    Value::Bool(value) => {
                        field(out, BYTE, name);
                        out.push(u8::from(*value));
                    }
                    Value::Array(parts) if !parts.is_empty() && depth < DEEPEST => {
                        field(out, LIST, name);
                        out.push(COMPOUND);
                        out.extend_from_slice(&(parts.len() as u32).to_be_bytes());
                        for part in parts {
                            push_text(out, part, depth + 1);
                        }
                    }
                    _ => {}
                }
            }
        }
        Value::String(value) => {
            field(out, STRING, "text");
            push_string(out, value);
        }
        other => {
            field(out, STRING, "text");
            push_string(out, &other.to_string());
        }
    }
    out.push(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(json: &str) -> Defaults {
        let mut defaults = plain("mod:thing", false);
        let properties: Properties = serde_json::from_str(json).unwrap();
        properties.apply(&mut defaults);
        assert!(defaults.is_sorted_by_key(|(kind, _)| *kind));
        defaults
    }

    #[test]
    fn a_name_can_be_made_of_others() {
        let own = applied(
            r#"{"name": {"translate": "tagprefix.dust", "with": [{"translate": "material.tin"}, 2]}}"#,
        );
        let name = read::<ItemName>(&own).unwrap().name;
        let json = format!("{:?}", name.component());
        assert!(
            json.contains("tagprefix.dust") && json.contains("material.tin"),
            "{json}"
        );
        let plain = read::<ItemName>(&applied("{}")).unwrap().name;
        assert_ne!(plain, name);
    }

    fn read<T: Component>(defaults: &Defaults) -> Option<T> {
        let (_, value) = defaults.iter().find(|(kind, _)| *kind == T::KIND)?;
        T::from_bytes(value)
    }

    /// Vanilla items as 1.20.1's exporter writes them read as the game's own.
    #[test]
    fn exported_food_and_armour_are_the_games_components() {
        use DataComponentKind as Kind;
        let same = |item: ItemKind, json: &str, kinds: &[DataComponentKind]| {
            let ours = applied(json);
            for kind in kinds {
                let ours = ours.iter().find(|(k, _)| k == kind).map(|(_, v)| &**v);
                assert!(ours.is_some(), "{item} {kind:?}");
                assert_eq!(ours, crate::defaults::get(item, *kind), "{item} {kind:?}");
            }
        };
        let kelp = r#"{"max_stack_size":64,"food":{"nutrition":1,"saturation_modifier":0.3,
            "always_edible":false},"consume":{"ticks":16,"animation":"eat","sound":"entity.generic.eat"}}"#;
        same(
            ItemKind::DriedKelp,
            kelp,
            &[Kind::MaxStackSize, Kind::Food, Kind::Consumable],
        );
        same(
            ItemKind::IronHelmet,
            r#"{"max_stack_size":1,"max_damage":165}"#,
            &[Kind::MaxStackSize, Kind::MaxDamage, Kind::Damage],
        );
        same(
            ItemKind::MusicDiscCat,
            r#"{"rarity":"uncommon"}"#,
            &[Kind::Rarity],
        );
    }

    #[test]
    fn a_pack_changes_the_games_own_items() {
        let over = |item: ItemKind, json: &str| {
            let properties: Properties = serde_json::from_str(json).unwrap();
            let own = crate::defaults::vanilla(item).unwrap();
            let defaults = properties.over(own);
            assert!(defaults.is_sorted_by_key(|(kind, _)| *kind));
            (defaults == own, defaults)
        };
        let (_, pie) = over(ItemKind::PumpkinPie, r#"{"max_stack_size":64}"#);
        assert_eq!(read::<Food>(&pie), None);
        assert_eq!(read::<Consumable>(&pie), None);
        let drink = r#"{"max_stack_size":16,"consume":{"ticks":32,"animation":"drink",
            "sound":"entity.generic.drink"}}"#;
        let (_, potion) = over(ItemKind::Potion, drink);
        assert_eq!(read(&potion), Some(MaxStackSize { count: 16 }));
        assert!(read::<Consumable>(&potion).is_some());
        // The export has a splash potion be drunk, which it can't be.
        let (_, splash) = over(ItemKind::SplashPotion, drink);
        assert_eq!(read::<Consumable>(&splash), None);
        let (_, apple) = over(ItemKind::GoldenApple, r#"{"rarity":"rare"}"#);
        assert_eq!(read(&apple), Some(Rarity::Rare));
        let (_, sherd) = over(ItemKind::HeartPotterySherd, r#"{"max_stack_size":64}"#);
        assert_eq!(read(&sherd), Some(Rarity::Common));
        let shell = r#"{"max_stack_size":64,"max_damage":130,
            "equipment":{"slot":"head","sound":"entity.shulker.close"}}"#;
        let (_, shell) = over(ItemKind::ShulkerShell, shell);
        assert!(read::<Equippable>(&shell).is_some());
        assert_eq!(read(&shell), Some(MaxDamage { amount: 130 }));
        // One that is the same stays as it is.
        let bread = r#"{"max_stack_size":64,"food":{"nutrition":5,"saturation_modifier":0.6,
            "always_edible":false},"consume":{"ticks":32,"animation":"eat","sound":"entity.generic.eat"}}"#;
        assert!(over(ItemKind::Bread, bread).0);
    }

    #[test]
    fn a_tools_level_is_the_tags_it_fails_on() {
        let defaults = applied(r#"{"tool":{"speeds":{"mineable/pickaxe":6.0},"level":2}}"#);
        let tool: Tool = read(&defaults).unwrap();
        let rules: Vec<_> = tool
            .rules
            .iter()
            .map(|rule| (&rule.blocks, rule.speed, rule.correct_for_drops))
            .collect();
        let named = |name: &str| HolderSet::Named {
            key: Identifier::new(name),
            contents: Vec::new(),
        };
        assert_eq!(
            rules,
            [
                (&named("needs_diamond_tool"), None, Some(false)),
                (&named("mineable/pickaxe"), Some(6.0), Some(true)),
            ]
        );
    }

    #[test]
    fn values_nothing_can_read_leave_the_item_plain() {
        let odd = applied(
            r#"{"rarity":"mythic","max_damage":0,"consume":{"ticks":9,"animation":"chew",
            "sound":"x"},"equipment":{"slot":"tail","sound":"y"}}"#,
        );
        assert_eq!(odd, plain("mod:thing", false));
    }

    #[test]
    fn a_bow_is_held_for_an_hour() {
        let row = r#"{"ticks":72000,"animation":"bow","needs_ammo":true}"#;
        let bow = serde_json::from_str::<Hold>(row).unwrap().read().unwrap();
        assert_eq!((bow.ticks, bow.animation), (72000, ItemUseAnimation::Bow));
        assert!(bow.needs_ammo);
    }

    #[test]
    fn eating_takes_the_exported_ticks() {
        for ticks in 0..2000 {
            assert_eq!((seconds(ticks) * 20.0) as u16, ticks);
        }
    }

    #[test]
    fn a_translated_name_is_written_as_the_games() {
        let stone = crate::defaults::get(ItemKind::Stone, DataComponentKind::ItemName);
        assert_eq!(
            Some(&*translated(&description_id("minecraft:stone", true))),
            stone
        );
    }
}
