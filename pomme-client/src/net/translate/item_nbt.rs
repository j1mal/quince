//! What a 1.20.1 stack's tag says, as the components that replaced it, for
//! sessions with a mod pack. Mods keep their own data in the same tag, so it
//! also stays whole as `custom_data`, which is what goes back to the server.
//!
//! Left out: a block's stored contents, banner patterns, written books,
//! lodestones and instruments. Their items read them from `custom_data`
//! (`ui/tag_tooltips.rs`, `world/block/banner_items.rs`).

use pomme_item::components::{BundleContents, Component as _, NbtComponent, nbt_component};
use pomme_item::hash::Names;
use pomme_item::{ItemStack, ItemStackData};
use pomme_modpack::Pack;
use pomme_registry::builtin::DataComponentKind as Kind;
use pomme_registry::{Identifier, Registry as _};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

use super::components::json_to_nbt;
use crate::world::trim_registry;

/// Stacks within stacks, such as a bundle in a bundle.
const MAX_DEPTH: usize = 4;
/// A container's slots are numbered by a byte.
const MAX_STORED: usize = 256;
/// `ItemLore.MAX_LINES`.
const MAX_LORE: usize = 256;

/// The pack's numbering of what 1.20.1 has no synced registry for.
struct PackNames(&'static Pack);

impl Names for PackNames {
    fn name(&self, registry: &str, id: u32) -> Option<Identifier> {
        self.0.registries.name_of(registry, id).map(Identifier::new)
    }

    fn id(&self, registry: &str, name: &Identifier) -> Option<u32> {
        let name = name.to_short_string();
        self.0.registries.id_of(registry, &name)
    }
}

/// The native components `tag`, a stack of `item`'s, stands for, each with its
/// id and wire form.
pub(super) fn components(item: &str, tag: &NbtCompound) -> Vec<(u32, Box<[u8]>)> {
    let Some(pack) = pomme_modpack::active() else {
        return Vec::new();
    };
    let names = PackNames(pack);
    let mut out = Converted::new(&names, 0);
    out.read(item, tag);
    let mut values = out.values;
    // `MapItem.getMapId`, which has no NBT form here: a var-int.
    if let Some(map) = tag.int("map") {
        let mut value = Vec::new();
        pomme_protocol::wire::write_varint(&mut value, map as u32);
        values.push((Kind::MapId, value.into()));
    }
    values
        .into_iter()
        .map(|(kind, value)| (kind.to_u32(), value))
        .collect()
}

/// The stacks a container's `Items` holds, each with its slot.
pub(crate) fn stored_stacks(container: &NbtCompound) -> Vec<(usize, ItemStackData)> {
    let Some(pack) = pomme_modpack::active() else {
        return Vec::new();
    };
    stored_stacks_with(container, &PackNames(pack))
}

fn stored_stacks_with(container: &NbtCompound, names: &dyn Names) -> Vec<(usize, ItemStackData)> {
    let stacks = compounds(container, "Items").unwrap_or_default().iter();
    let stacks = stacks.take(MAX_STORED).filter_map(|entry| {
        let slot = number(entry, "Slot").unwrap_or(0) & 0xFF;
        let stack = Converted::new(names, 1).stack(entry)?;
        let alone = NbtTag::List(NbtList::Compound(vec![stack]));
        let read = BundleContents::from_nbt(&alone, names)?;
        match read.items.into_iter().next()? {
            ItemStack::Present(stack) => Some((slot as usize, stack)),
            ItemStack::Empty => None,
        }
    });
    stacks.collect()
}

struct Converted<'a> {
    names: &'a dyn Names,
    depth: usize,
    values: Vec<(Kind, Box<[u8]>)>,
    tags: NbtCompound,
}

impl<'a> Converted<'a> {
    fn new(names: &'a dyn Names, depth: usize) -> Self {
        Self {
            names,
            depth,
            values: Vec::new(),
            tags: NbtCompound::new(),
        }
    }

    /// Adds a component in its present saved form, unless that is no good.
    fn put(&mut self, kind: Kind, tag: NbtTag) {
        if let NbtComponent::Value(value) = nbt_component(kind, &tag, self.names) {
            self.values.push((kind, value));
            self.tags.insert(kind.to_str(), tag);
        }
    }

    fn read(&mut self, item: &str, tag: &NbtCompound) {
        if let Some(damage) = number(tag, "Damage").filter(|damage| *damage > 0) {
            self.put(Kind::Damage, NbtTag::Int(damage));
        }
        if flag(tag, "Unbreakable") {
            self.put(Kind::Unbreakable, NbtTag::Compound(NbtCompound::new()));
        }
        if let Some(display) = tag.compound("display") {
            self.display(display);
        }
        self.enchantments(Kind::Enchantments, tag, "Enchantments");
        if item == "minecraft:enchanted_book" {
            self.enchantments(Kind::StoredEnchantments, tag, "StoredEnchantments");
        }
        if let Some(number) = number(tag, "CustomModelData") {
            let floats = NbtTag::List(NbtList::Float(vec![number as f32]));
            self.put(Kind::CustomModelData, map([("floats", floats)]));
        }
        if let Some(modifiers) = compounds(tag, "AttributeModifiers") {
            self.attributes(modifiers);
        }
        self.potion(item, tag);
        if let Some(trim) = tag.compound("Trim").and_then(trim) {
            self.put(Kind::Trim, trim);
        }
        if let Some(profile) = tag.get("SkullOwner").and_then(profile) {
            self.put(Kind::Profile, profile);
        }
        if let Some(explosion) = tag.compound("Explosion").and_then(explosion) {
            self.put(Kind::FireworkExplosion, explosion);
        }
        // The arrows stay in an unloaded crossbow's tag.
        if flag(tag, "Charged") {
            self.stacks(Kind::ChargedProjectiles, tag, "ChargedProjectiles");
        }
        if item == "minecraft:bundle" {
            self.stacks(Kind::BundleContents, tag, "Items");
        }
        if let Some(flags) = number(tag, "HideFlags").filter(|flags| *flags != 0) {
            self.hidden(flags);
        }
    }

    fn display(&mut self, display: &NbtCompound) {
        if let Some(name) = display.string("Name").and_then(|name| text(&name.to_str())) {
            self.put(Kind::CustomName, name);
        }
        if let Some(lore) = display.list("Lore").and_then(|lore| lore.strings()) {
            let lines = lore.iter().take(MAX_LORE);
            let lines = lines.filter_map(|line| text(&line.to_str())).map(wrapped);
            let lines = NbtTag::List(NbtList::Compound(lines.collect()));
            self.put(Kind::Lore, lines);
        }
        if let Some(color) = number(display, "color") {
            self.put(Kind::DyedColor, NbtTag::Int(color & 0xFF_FFFF));
        }
    }

    /// Those the server doesn't know are left out, as it does itself.
    fn enchantments(&mut self, kind: Kind, tag: &NbtCompound, key: &str) {
        let Some(entries) = compounds(tag, key).filter(|entries| !entries.is_empty()) else {
            return;
        };
        let mut levels = NbtCompound::new();
        for entry in entries {
            let Some(id) = entry.string("id") else {
                continue;
            };
            let id = Identifier::new(id.to_str());
            let level = number(entry, "lvl").unwrap_or(0).min(255);
            if level > 0 && self.names.id("enchantment", &id).is_some() {
                levels.insert(id.to_string(), NbtTag::Int(level));
            }
        }
        if levels.is_empty() {
            // `ItemStack.isEnchanted` only asks whether the list is empty.
            if kind == Kind::Enchantments {
                self.put(Kind::EnchantmentGlintOverride, NbtTag::Byte(1));
            }
            return;
        }
        self.put(kind, NbtTag::Compound(levels));
    }

    fn attributes(&mut self, modifiers: &[NbtCompound]) {
        let mut kept = Vec::new();
        for modifier in modifiers {
            let entry = || {
                let name = modifier.string("AttributeName")?.to_str();
                let operation = match number(modifier, "Operation")? {
                    0 => "add_value",
                    1 => "add_multiplied_base",
                    2 => "add_multiplied_total",
                    _ => return None,
                };
                let mut entry = NbtCompound::new();
                entry.insert("type", string(attribute(&name)));
                entry.insert("id", string(modifier_id(modifier.int_array("UUID")?)?));
                entry.insert("amount", NbtTag::Double(double(modifier.get("Amount")?)?));
                entry.insert("operation", string(operation));
                if let Some(slot) = modifier.string("Slot") {
                    entry.insert("slot", string(slot.to_str()));
                }
                // One this client lacks would take the others with it.
                let alone = NbtTag::List(NbtList::Compound(vec![entry.clone()]));
                let read = nbt_component(Kind::AttributeModifiers, &alone, self.names);
                matches!(read, NbtComponent::Value(_)).then_some(entry)
            };
            kept.extend(entry());
        }
        let kept = NbtTag::List(NbtList::Compound(kept));
        self.put(Kind::AttributeModifiers, kept);
    }

    /// `PotionUtils`.
    fn potion(&mut self, item: &str, tag: &NbtCompound) {
        let mut contents = NbtCompound::new();
        if let Some(name) = tag.string("Potion") {
            let name = Identifier::new(name.to_str()).to_string();
            let known = NbtTag::String(name.as_str().into());
            if let NbtComponent::Value(_) = nbt_component(Kind::PotionContents, &known, self.names)
            {
                contents.insert("potion", known);
            } else if let Some(potion) = crate::ui::pack_tooltips::potion(&name) {
                contents.insert("custom_name", string(&potion.name));
                contents.insert("custom_color", NbtTag::Int(potion.color));
            }
        }
        if let Some(color) = number(tag, "CustomPotionColor") {
            contents.insert("custom_color", NbtTag::Int(color));
        } else if contents.is_empty() && POTIONS.contains(&item) {
            contents.insert("custom_color", NbtTag::Int(NO_POTION));
        }
        let mut effects = Vec::new();
        for effect in compounds(tag, "CustomPotionEffects").unwrap_or_default() {
            let Some(id) = self.effect(effect) else {
                continue;
            };
            let mut entry = NbtCompound::new();
            entry.insert("id", string(id));
            let amplifier = number(effect, "Amplifier").unwrap_or(0) & 0xFF;
            entry.insert("amplifier", NbtTag::Byte(amplifier as i8));
            let duration = number(effect, "Duration").unwrap_or(0);
            entry.insert("duration", NbtTag::Int(duration));
            entry.insert("ambient", byte(flag(effect, "Ambient")));
            let particles = !effect.contains("ShowParticles") || flag(effect, "ShowParticles");
            entry.insert("show_particles", byte(particles));
            let icon = if effect.contains("ShowIcon") {
                flag(effect, "ShowIcon")
            } else {
                particles
            };
            entry.insert("show_icon", byte(icon));
            let alone = NbtTag::List(NbtList::Compound(vec![entry.clone()]));
            let alone = map([("custom_effects", alone)]);
            let read = nbt_component(Kind::PotionContents, &alone, self.names);
            if matches!(read, NbtComponent::Value(_)) {
                effects.push(entry);
            }
        }
        if !effects.is_empty() {
            let effects = NbtTag::List(NbtList::Compound(effects));
            contents.insert("custom_effects", effects);
        }
        if !contents.is_empty() {
            self.put(Kind::PotionContents, NbtTag::Compound(contents));
        }
    }

    /// `ForgeHooks.loadMobEffect`: the name Forge adds, or vanilla's number.
    fn effect(&self, effect: &NbtCompound) -> Option<String> {
        if let Some(id) = effect.string("forge:id").filter(|id| !id.is_empty()) {
            return Some(id.to_string());
        }
        let id = u32::try_from(number(effect, "Id")?).ok()?;
        Some(self.names.name("mob_effect", id)?.to_string())
    }

    fn stacks(&mut self, kind: Kind, tag: &NbtCompound, key: &str) {
        if self.depth >= MAX_DEPTH {
            return;
        }
        let stacks: Vec<_> = compounds(tag, key)
            .unwrap_or_default()
            .iter()
            .filter_map(|stack| {
                let stack = self.stack(stack)?;
                // As above: an unknown item would take the others with it.
                let alone = NbtTag::List(NbtList::Compound(vec![stack.clone()]));
                let read = nbt_component(kind, &alone, self.names);
                matches!(read, NbtComponent::Value(_)).then_some(stack)
            })
            .collect();
        if !stacks.is_empty() {
            self.put(kind, NbtTag::List(NbtList::Compound(stacks)));
        }
    }

    /// A saved stack in its present form.
    fn stack(&self, stack: &NbtCompound) -> Option<NbtCompound> {
        let item = Identifier::new(stack.string("id")?.to_str()).to_string();
        let count = number(stack, "Count").filter(|count| (1..=99).contains(count))?;
        let mut inner = Self::new(self.names, self.depth + 1);
        if let Some(tag) = stack.compound("tag") {
            inner.read(&item, tag);
            inner.put(Kind::CustomData, NbtTag::Compound(tag.clone()));
        }
        Some(NbtCompound::from_values(vec![
            ("id".into(), string(&item)),
            ("count".into(), NbtTag::Int(count)),
            ("components".into(), NbtTag::Compound(inner.tags)),
        ]))
    }

    /// `ItemStack.TooltipPart`'s bits.
    fn hidden(&mut self, flags: i32) {
        const PARTS: [&[&str]; 8] = [
            &["enchantments"],
            &["attribute_modifiers"],
            &["unbreakable"],
            &["can_break"],
            &["can_place_on"],
            &["stored_enchantments", "potion_contents"],
            &["dyed_color"],
            &["trim"],
        ];
        let names = PARTS
            .iter()
            .enumerate()
            .filter(|(bit, _)| flags >> bit & 1 != 0)
            .flat_map(|(_, names)| *names)
            .map(|&name| name.into())
            .collect();
        let hidden = NbtTag::List(NbtList::String(names));
        self.put(Kind::TooltipDisplay, map([("hidden_components", hidden)]));
    }
}

/// A saved text, JSON in a string; vanilla ignores one that isn't.
fn text(json: &str) -> Option<NbtTag> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    (!value.is_null()).then(|| json_to_nbt(&value))
}

/// A list's texts are all of one type, so each is a compound.
fn wrapped(text: NbtTag) -> NbtCompound {
    match text {
        NbtTag::Compound(text) => text,
        other => {
            let mut text = NbtCompound::new();
            match other {
                NbtTag::List(NbtList::Compound(parts)) => {
                    text.insert("text", string(""));
                    text.insert("extra", NbtTag::List(NbtList::Compound(parts)));
                }
                other => text.insert("text", other),
            }
            text
        }
    }
}

/// 1.21.2 dropped the prefixes of vanilla's attributes.
fn attribute(name: &str) -> &str {
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    ["generic.", "player.", "zombie.", "horse."]
        .iter()
        .find_map(|prefix| bare.strip_prefix(prefix))
        .unwrap_or(name)
}

/// A modifier's name in place of its UUID; the two an item's own damage and
/// speed have are known to the tooltip.
fn modifier_id(uuid: &[i32]) -> Option<String> {
    let &[a, b, c, d] = uuid else {
        return None;
    };
    let uuid = [a, b, c, d]
        .into_iter()
        .fold(0u128, |uuid, part| uuid << 32 | u128::from(part as u32));
    Some(match uuid {
        0xCB3F55D3_645C_4F38_A497_9C13A33DB5CF => "minecraft:base_attack_damage".to_owned(),
        0xFA233E1C_4180_4865_B01B_BCCE9785ACA3 => "minecraft:base_attack_speed".to_owned(),
        uuid => format!("minecraft:{uuid:032x}"),
    })
}

/// Vanilla's `trim_material` descriptions.
const TRIM_COLORS: [(&str, &str); 10] = [
    ("quartz", "#E3D4C4"),
    ("iron", "#ECECEC"),
    ("netherite", "#625859"),
    ("redstone", "#971607"),
    ("copper", "#B4684D"),
    ("gold", "#DEB12D"),
    ("emerald", "#11A036"),
    ("diamond", "#6EECD2"),
    ("lapis", "#416E97"),
    ("amethyst", "#9A5CC6"),
];

/// `ArmorTrim`, written out: the connection's numbers aren't known here.
fn trim(trim: &NbtCompound) -> Option<NbtTag> {
    let part = |key: &str| Some(Identifier::new(trim.string(key)?.to_str()));
    let (material, pattern) = (part("material")?, part("pattern")?);
    let known = trim_registry::of_material(&material);
    let palette = known
        .as_ref()
        .map(|known| Identifier::new(&known.asset_name));
    let picture = trim_registry::picture_of(&pattern).unwrap_or_else(|| pattern.clone());
    let named = |kind: &str, id: &Identifier| {
        let key = format!("{kind}.{}.{}", id.namespace(), id.path());
        // The name's colour is the material's own.
        let own = TRIM_COLORS
            .iter()
            .find(|(name, _)| *name == material.path());
        let told = known.as_ref().and_then(|known| known.color.as_deref());
        let color = told.or(own.map(|(_, color)| *color)).unwrap_or("#AAAAAA");
        map([("translate", string(&key)), ("color", string(color))])
    };
    Some(map([
        (
            "material",
            map([
                (
                    "palette_id",
                    string(palette.as_ref().unwrap_or(&material).to_string()),
                ),
                ("description", named("trim_material", &material)),
            ]),
        ),
        (
            "pattern",
            map([
                ("asset_id", string(picture.to_string())),
                ("description", named("trim_pattern", &pattern)),
            ]),
        ),
    ]))
}

/// `PlayerHeadItem`'s owner: a name alone, or a whole profile.
fn profile(owner: &NbtTag) -> Option<NbtTag> {
    let owner = match owner {
        NbtTag::String(name) => return Some(map([("name", NbtTag::String(name.clone()))])),
        NbtTag::Compound(owner) => owner,
        _ => return None,
    };
    let mut profile = NbtCompound::new();
    if let Some(name) = owner.string("Name").filter(|name| !name.is_empty()) {
        profile.insert("name", NbtTag::String(name.to_owned()));
    }
    if let Some(id) = owner.int_array("Id") {
        profile.insert("id", NbtTag::IntArray(id.to_vec()));
    }
    let textures = owner
        .compound("Properties")
        .and_then(|properties| compounds(properties, "textures"));
    let properties: Vec<_> = textures
        .unwrap_or_default()
        .iter()
        .filter_map(|texture| {
            let mut property = NbtCompound::new();
            property.insert("name", string("textures"));
            property.insert("value", NbtTag::String(texture.string("Value")?.to_owned()));
            if let Some(signature) = texture.string("Signature") {
                property.insert("signature", NbtTag::String(signature.to_owned()));
            }
            Some(property)
        })
        .collect();
    if !properties.is_empty() {
        profile.insert("properties", NbtTag::List(NbtList::Compound(properties)));
    }
    Some(NbtTag::Compound(profile))
}

fn explosion(explosion: &NbtCompound) -> Option<NbtTag> {
    const SHAPES: [&str; 5] = ["small_ball", "large_ball", "star", "creeper", "burst"];
    let shape = usize::try_from(number(explosion, "Type").unwrap_or(0)).ok()?;
    let colors =
        |key: &str| NbtTag::IntArray(explosion.int_array(key).unwrap_or_default().to_vec());
    Some(map([
        ("shape", string(SHAPES.get(shape).unwrap_or(&SHAPES[0]))),
        ("colors", colors("Colors")),
        ("fade_colors", colors("FadeColors")),
        ("has_trail", byte(flag(explosion, "Trail"))),
        ("has_twinkle", byte(flag(explosion, "Flicker"))),
    ]))
}

fn map<const N: usize>(values: [(&str, NbtTag); N]) -> NbtTag {
    let values = values.into_iter().map(|(key, value)| (key.into(), value));
    NbtTag::Compound(NbtCompound::from_values(values.collect()))
}

fn string(text: impl AsRef<str>) -> NbtTag {
    NbtTag::String(text.as_ref().into())
}

fn byte(on: bool) -> NbtTag {
    NbtTag::Byte(i8::from(on))
}

const POTIONS: [&str; 4] = [
    "minecraft:potion",
    "minecraft:splash_potion",
    "minecraft:lingering_potion",
    "minecraft:tipped_arrow",
];
/// `PotionUtils.getColor` without a potion, whatever effects are added.
const NO_POTION: i32 = 0xF8_00F8;

/// `CompoundTag.getInt`: any number does.
fn number(tag: &NbtCompound, key: &str) -> Option<i32> {
    pomme_item::components::nbt_int(tag.get(key)?)
}

fn flag(tag: &NbtCompound, key: &str) -> bool {
    number(tag, key).is_some_and(|value| value != 0)
}

fn double(tag: &NbtTag) -> Option<f64> {
    match tag {
        NbtTag::Double(value) => Some(*value),
        NbtTag::Float(value) => Some(f64::from(*value)),
        other => pomme_item::components::nbt_int(other).map(f64::from),
    }
}

fn compounds<'a>(tag: &'a NbtCompound, key: &str) -> Option<&'a [NbtCompound]> {
    tag.list(key)?.compounds()
}

/// The `registry_data` body that numbers the pack's enchantments, which
/// 1.20.1 doesn't send because both sides know them.
pub(super) fn enchantment_registry() -> Option<Vec<u8>> {
    let pack = pomme_modpack::active()?;
    let names = pack.registries.names("enchantment");
    if names.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    pomme_protocol::wire::write_utf(&mut out, crate::net::ENCHANTMENT_REGISTRY);
    pomme_protocol::wire::write_varint(&mut out, names.len() as u32);
    for (id, name) in names.iter().enumerate() {
        // A gap still takes up its number.
        let name = match name {
            Some(name) => Identifier::new(name.as_str()).to_string(),
            None => format!("pomme:unused_{id}"),
        };
        pomme_protocol::wire::write_utf(&mut out, &name);
        out.push(1);
        NbtTag::Compound(NbtCompound::new()).write(&mut out);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use pomme_item::components::PotionContents;
    use pomme_registry::builtin::ItemKind;

    use super::*;

    /// 1.20.1's own numbers for two effects.
    struct Vanilla;

    impl Names for Vanilla {
        fn name(&self, registry: &str, id: u32) -> Option<Identifier> {
            let name = match (registry, id) {
                ("mob_effect", 1) => "speed",
                ("mob_effect", 2) => "slowness",
                _ => return None,
            };
            Some(Identifier::new(name))
        }

        fn id(&self, _: &str, _: &Identifier) -> Option<u32> {
            None
        }
    }

    #[test]
    fn an_effect_may_have_only_its_number() {
        let effect = |id: NbtTag, name: Option<&str>| {
            let mut effect = NbtCompound::new();
            effect.insert("Id", id);
            effect.insert("Duration", NbtTag::Int(40));
            if let Some(name) = name {
                effect.insert("forge:id", string(name));
            }
            effect
        };
        let effects = vec![
            effect(NbtTag::Byte(2), None),
            effect(NbtTag::Int(1), Some("minecraft:haste")),
            effect(NbtTag::Int(-7), None),
            effect(NbtTag::Int(1), Some("")),
        ];
        let effects = NbtTag::List(NbtList::Compound(effects));
        let tag = NbtCompound::from_values(vec![("CustomPotionEffects".into(), effects)]);
        let mut converted = Converted::new(&Vanilla, 0);
        converted.potion("minecraft:potion", &tag);
        let contents = converted.tags.get("minecraft:potion_contents").unwrap();
        let contents = PotionContents::from_nbt(contents, &Vanilla).unwrap();
        let text = format!("{contents:?}").to_lowercase();
        let place = |name: &str| text.find(name).unwrap_or_else(|| panic!("{name}: {text}"));
        assert!(place("slowness") < place("haste") && place("haste") < place("speed"));
        assert_eq!(text.matches("duration").count(), 3);
    }

    #[test]
    fn stored_stacks_keep_their_slots() {
        let stack = |id: &str, slot: i8, count: i8| {
            NbtCompound::from_values(vec![
                ("id".into(), string(id)),
                ("Slot".into(), NbtTag::Byte(slot)),
                ("Count".into(), NbtTag::Byte(count)),
            ])
        };
        let stacks = vec![
            stack("minecraft:stone", 3, 5),
            stack("nobody:knows", 4, 1),
            stack("minecraft:dirt", 26, 0),
            stack("minecraft:dirt", -1, 1),
        ];
        let items = NbtTag::List(NbtList::Compound(stacks));
        let stored = NbtCompound::from_values(vec![("Items".into(), items)]);
        let stacks = stored_stacks_with(&stored, &Vanilla);
        let found: Vec<_> = stacks
            .iter()
            .map(|(slot, s)| (*slot, s.kind, s.count))
            .collect();
        assert_eq!(found, [(3, ItemKind::Stone, 5), (255, ItemKind::Dirt, 1)]);
    }
}
