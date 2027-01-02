//! What players wear in Curios' slots. Curios is the slot library most mods
//! use for backpacks, capes and trinkets; its `curios:main` channel says who
//! wears what, which no vanilla packet does.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;

use pomme_item::ItemStack;
use pomme_item::components::MaxDamage;
use pomme_protocol::wire::write_utf;
use pomme_registry::builtin::ItemKind;
use simdnbt::owned::{Nbt, NbtCompound};

use super::NetworkEvent;
use crate::entity::{back_wings, worn};
use crate::renderer::pipelines::entity_renderer::ArmorRenderInfo;

const CHANNEL: &str = "curios:main";
/// The messages' numbers, in the order Curios 5 registers them.
const TOGGLE_RENDER: u8 = 4;
const SYNC_STACK: u8 = 7;
const SYNC_CURIOS: u8 = 9;
const SET_ICONS: u8 = 12;
const SYNC_RENDER: u8 = 13;
/// `SPacketSyncStack.HandlerType.COSMETIC`.
const COSMETIC: i32 = 1;
/// The most slots of a kind, kinds, and wearers kept.
const MAX_INDEX: i32 = 256;
const MAX_KINDS: usize = 256;
const MAX_WEARERS: usize = 4096;
/// How many slots Curios' screen has beside the inventory by default.
const SLOTS_OF_A_PAGE: usize = 48;

/// One slot: its kind and place among those of that kind.
type Slot = (String, i32);

#[derive(Clone, Debug, Default)]
struct Worn {
    item: Item,
    /// Shown instead of the item.
    cosmetic: Item,
    hidden: bool,
}

/// What is in a slot, as far as it matters outside its menu.
#[derive(Clone, Debug, Default)]
pub struct Item {
    /// Its id, without `minecraft:`; empty for none.
    name: String,
    look: Option<ArmorRenderInfo>,
    /// An elytra that isn't about to break.
    glides: bool,
}

/// What one message says.
#[derive(Debug)]
pub enum Change {
    /// Of nobody: the picture in an empty slot of each kind, as `mod:path`.
    Icons(HashMap<String, String>),
    All(Gear),
    Stack {
        slot: Slot,
        cosmetic: bool,
        item: Item,
    },
    Hidden {
        slot: Slot,
        hidden: bool,
    },
}

/// Everything one player has in Curios' slots.
#[derive(Clone, Debug, Default)]
pub struct Gear {
    worn: BTreeMap<Slot, Worn>,
    /// The kinds of slots, in the order a menu has them.
    kinds: Vec<Kind>,
}

#[derive(Clone, Debug)]
struct Kind {
    id: String,
    slots: i32,
    /// Whether menus have it, and whether what is worn there can be hidden.
    visible: bool,
    toggles: bool,
}

/// A slot as a menu has it; some have no eye.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub kind: String,
    pub eye: Option<Eye>,
    pub icon: Option<String>,
}

/// The button beside a slot that shows or hides what is worn there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Eye {
    slot: Slot,
    pub hidden: bool,
}

impl Eye {
    /// The channel and message that turn it over, which the server confirms.
    pub fn press(&self) -> (&'static str, Vec<u8>) {
        let mut data = vec![TOGGLE_RENDER];
        write_utf(&mut data, &self.slot.0);
        data.extend(self.slot.1.to_be_bytes());
        (CHANNEL, data)
    }
}

/// The gear of each player seen, by entity id.
#[derive(Default)]
pub struct Wearers {
    gear: HashMap<i32, Gear>,
    icons: HashMap<String, String>,
}

impl Wearers {
    pub fn apply(&mut self, entity: i32, change: Change) {
        if let Change::Icons(icons) = change {
            self.icons = icons;
            return;
        }
        if !self.gear.contains_key(&entity) && self.gear.len() >= MAX_WEARERS {
            return;
        }
        let gear = self.gear.entry(entity).or_default();
        match change {
            Change::Icons(_) => {}
            Change::All(all) => *gear = all,
            Change::Stack {
                slot,
                cosmetic,
                item,
            } => gear.change(slot, |worn| {
                if cosmetic {
                    worn.cosmetic = item;
                } else {
                    worn.item = item;
                }
            }),
            Change::Hidden { slot, hidden } => gear.change(slot, |worn| worn.hidden = hidden),
        }
    }

    /// Forgets what the entities `ids` wore.
    pub fn remove(&mut self, ids: &[i32]) {
        for id in ids {
            self.gear.remove(id);
        }
    }

    /// What `CuriosLayer` draws on `entity`.
    pub fn shown(&self, entity: i32) -> Vec<ArmorRenderInfo> {
        let slots = self
            .gear
            .get(&entity)
            .into_iter()
            .flat_map(|gear| gear.worn.values());
        slots
            .filter_map(|worn| {
                let item = worn.item.look.as_ref().filter(|_| !worn.hidden);
                worn.cosmetic.look.as_ref().or(item).cloned()
            })
            .collect()
    }

    /// Everything `entity` has in its slots, shown or not, named as our blocks
    /// are.
    pub fn worn(&self, entity: i32) -> impl Iterator<Item = &str> {
        let slots = self
            .gear
            .get(&entity)
            .into_iter()
            .flat_map(|gear| gear.worn.values());
        slots
            .map(|worn| worn.item.name.as_str())
            .filter(|name| !name.is_empty())
    }

    /// Whether `entity` can glide on what is in its slots, shown or not.
    pub fn glides(&self, entity: i32) -> bool {
        let gear = self.gear.get(&entity);
        gear.is_some_and(|gear| gear.worn.values().any(|worn| worn.item.glides))
    }

    /// `entity`'s slots, as many as a menu has at once: those of `kinds`, or
    /// the ones Curios' own menus have.
    pub fn slots(&self, entity: i32, kinds: &[String]) -> Vec<Shown> {
        let Some(gear) = self.gear.get(&entity) else {
            return Vec::new();
        };
        let named = |id: &String| gear.kinds.iter().find(|kind| kind.id == *id);
        let kinds: Vec<&Kind> = match kinds {
            [] => gear.kinds.iter().filter(|kind| kind.visible).collect(),
            _ => kinds.iter().filter_map(named).collect(),
        };
        let kinds = kinds.into_iter();
        let slots = kinds.flat_map(|kind| (0..kind.slots).map(move |index| (kind, index)));
        slots
            .take(SLOTS_OF_A_PAGE)
            .map(|(kind, index)| {
                let slot = (kind.id.clone(), index);
                let hidden = gear.worn.get(&slot).is_some_and(|worn| worn.hidden);
                let eye = kind.toggles.then_some(Eye { slot, hidden });
                let icon = self.icons.get(&kind.id).cloned();
                let kind = kind.id.clone();
                Shown { kind, eye, icon }
            })
            .collect()
    }
}

impl Gear {
    fn change(&mut self, slot: Slot, change: impl FnOnce(&mut Worn)) {
        if self.worn.contains_key(&slot) || self.worn.len() < MAX_KINDS * 8 {
            change(self.worn.entry(slot).or_default());
        }
    }

    /// Adds the slots of kind `id` from its handler's NBT.
    fn read(&mut self, id: &str, tag: &NbtCompound) {
        let set = |name: &str| tag.byte(name) == Some(1);
        let slots = tag.compound("Stacks").and_then(|stacks| stacks.int("Size"));
        self.kinds.push(Kind {
            id: id.to_owned(),
            slots: slots.unwrap_or(0).clamp(0, MAX_INDEX),
            visible: set("Visible"),
            toggles: set("RenderToggle"),
        });
        for (handler, cosmetic) in [("Stacks", false), ("Cosmetics", true)] {
            for item in entries(tag, handler, "Items") {
                let Some(index) = item.int("Slot").filter(|at| (0..MAX_INDEX).contains(at)) else {
                    continue;
                };
                let info = item
                    .string("id")
                    .map(|name| read_item(&name.to_str(), item.compound("tag")))
                    .unwrap_or_default();
                self.change((id.to_owned(), index), |worn| {
                    if cosmetic {
                        worn.cosmetic = info;
                    } else {
                        worn.item = info;
                    }
                });
            }
        }
        for render in entries(tag, "Renders", "Renders") {
            if let (Some(index @ 0..MAX_INDEX), Some(shown)) =
                (render.int("Slot"), render.byte("Render"))
            {
                self.change((id.to_owned(), index), |worn| worn.hidden = shown == 0);
            }
        }
    }
}

/// The compounds of `tag`'s `handler`'s list `list`.
fn entries<'a>(tag: &'a NbtCompound, handler: &str, list: &str) -> Vec<&'a NbtCompound> {
    let list = tag.compound(handler).and_then(|handler| handler.list(list));
    let compounds = list.and_then(|list| list.compounds());
    compounds.map_or_else(Vec::new, |all| all.iter().collect())
}

/// The export leaves the game's own namespace out.
fn with_namespace(name: &str) -> Cow<'_, str> {
    match name.contains(':') {
        true => name.into(),
        false => format!("minecraft:{name}").into(),
    }
}

/// The item `name` in a slot, with its 1.20.1 `tag`: how it shows when worn,
/// with its dye, and whether it is an elytra to glide on.
fn read_item(name: &str, tag: Option<&NbtCompound>) -> Item {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let is_elytra = back_wings::is_elytra(name);
    let asset_id = if worn::curio(name).is_some() {
        name.into()
    } else if is_elytra {
        back_wings::asset(name).into()
    } else {
        return Item {
            name: short.to_owned(),
            ..Default::default()
        };
    };
    let color = tag.and_then(|tag| tag.compound("display")?.int("color"));
    let enchanted = tag.and_then(|tag| tag.list("Enchantments")?.compounds());
    let look = ArmorRenderInfo {
        asset_id,
        dyed_color: color.map(|color| color as u32 & 0x00ff_ffff),
        foil: is_elytra && enchanted.is_some_and(|all| !all.is_empty()),
        ..Default::default()
    };
    let damage = tag.and_then(|tag| tag.int("Damage")).unwrap_or(0);
    Item {
        name: short.to_owned(),
        look: Some(look),
        glides: is_elytra && holds(damage, max_damage(name)),
    }
}

/// `ElytraItem.isFlyEnabled`: the next damage won't break it.
fn holds(damage: i32, max: Option<i32>) -> bool {
    max.is_none_or(|max| damage < max.saturating_sub(1))
}

fn max_damage(name: &str) -> Option<i32> {
    let kind = name.parse::<ItemKind>().ok()?;
    let stack = ItemStack::from(kind);
    Some(stack.component::<MaxDamage>()?.amount)
}

/// The event for a `custom_payload`, if it is one of Curios'.
pub(super) fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    pomme_modpack::active()?;
    let mut cur = Cursor::new(payload);
    if utf(&mut cur)? != CHANNEL {
        return None;
    }
    let kind = byte(&mut cur)?;
    if ![SYNC_STACK, SYNC_CURIOS, SET_ICONS, SYNC_RENDER].contains(&kind) {
        return None;
    }
    let read = read(&mut cur, kind).map(|(entity_id, change)| NetworkEvent::Curios {
        entity_id,
        change: Box::new(change),
    });
    Some(read.ok_or_else(|| format!("message {kind} can't be read")))
}

fn read(cur: &mut Cursor<&[u8]>, kind: u8) -> Option<(i32, Change)> {
    if kind == SET_ICONS {
        let count = usize::try_from(int(cur)?).ok()?;
        let mut icons = HashMap::new();
        for _ in 0..count.min(MAX_KINDS) {
            icons.insert(utf(cur)?.to_owned(), utf(cur)?.to_owned());
        }
        return Some((0, Change::Icons(icons)));
    }
    let entity = int(cur)?;
    if kind == SYNC_CURIOS {
        let count = usize::try_from(int(cur)?).ok()?;
        let mut gear = Gear::default();
        for _ in 0..count.min(MAX_KINDS) {
            let id = utf(cur)?.to_owned();
            if let Some(tag) = nbt(cur)? {
                gear.read(&id, &tag);
            }
        }
        return Some((entity, Change::All(gear)));
    }
    let slot = (utf(cur)?.to_owned(), int(cur)?);
    if !(0..MAX_INDEX).contains(&slot.1) {
        return None;
    }
    if kind == SYNC_RENDER {
        let hidden = byte(cur)? == 0;
        return Some((entity, Change::Hidden { slot, hidden }));
    }
    let item = if byte(cur)? == 0 {
        Item::default()
    } else {
        let id = varint(cur)?;
        byte(cur)?; // count
        let tag = nbt(cur)?;
        let pack = pomme_modpack::active()?;
        let name = pack.registries.name_of("item", id);
        name.map(|name| read_item(&with_namespace(name), tag.as_ref()))
            .unwrap_or_default()
    };
    let cosmetic = int(cur)? == COSMETIC;
    Some((
        entity,
        Change::Stack {
            slot,
            cosmetic,
            item,
        },
    ))
}

fn bytes<'a>(cur: &mut Cursor<&'a [u8]>, len: usize) -> Option<&'a [u8]> {
    let at = usize::try_from(cur.position()).ok()?;
    let bytes = cur.get_ref().get(at..at.checked_add(len)?)?;
    cur.set_position((at + len) as u64);
    Some(bytes)
}

fn byte(cur: &mut Cursor<&[u8]>) -> Option<u8> {
    Some(bytes(cur, 1)?[0])
}

fn int(cur: &mut Cursor<&[u8]>) -> Option<i32> {
    Some(i32::from_be_bytes(bytes(cur, 4)?.try_into().ok()?))
}

fn varint(cur: &mut Cursor<&[u8]>) -> Option<u32> {
    let mut value = 0;
    for shift in (0..35).step_by(7) {
        let next = byte(cur)?;
        value |= u32::from(next & 0x7F) << shift;
        if next & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn utf<'a>(cur: &mut Cursor<&'a [u8]>) -> Option<&'a str> {
    let len = varint(cur)? as usize;
    std::str::from_utf8(bytes(cur, len)?).ok()
}

/// 1.20.1's NBT, its root named; `Some(None)` for none.
fn nbt(cur: &mut Cursor<&[u8]>) -> Option<Option<NbtCompound>> {
    Some(match simdnbt::owned::read(cur).ok()? {
        Nbt::Some(base) => Some(base.as_compound()),
        Nbt::None => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str) -> Item {
        Item {
            look: Some(ArmorRenderInfo {
                asset_id: name.into(),
                ..Default::default()
            }),
            glides: false,
            ..Default::default()
        }
    }

    fn slot() -> Slot {
        ("back".to_owned(), 0)
    }

    #[test]
    fn cosmetics_show_over_items_and_hidden_ones_do_not() {
        let mut wearers = Wearers::default();
        let shown = |wearers: &Wearers| -> Vec<String> {
            let shown = wearers.shown(3).into_iter();
            shown.map(|info| info.asset_id.to_string()).collect()
        };
        let stack = |wearers: &mut Wearers, cosmetic, item| {
            let slot = slot();
            wearers.apply(
                3,
                Change::Stack {
                    slot,
                    cosmetic,
                    item,
                },
            );
        };
        stack(&mut wearers, false, item("mod:pack"));
        assert_eq!(shown(&wearers), ["mod:pack"]);
        stack(&mut wearers, true, item("mod:cape"));
        assert_eq!(shown(&wearers), ["mod:cape"]);
        stack(&mut wearers, true, Item::default());
        wearers.apply(
            3,
            Change::Hidden {
                slot: slot(),
                hidden: true,
            },
        );
        assert!(shown(&wearers).is_empty());
        wearers.remove(&[3]);
        assert!(wearers.gear.is_empty());
    }

    #[test]
    fn eyes_follow_the_slots_in_the_servers_order() {
        let kind = |visible: i8, toggles: i8, size: i32| {
            let mut stacks = NbtCompound::new();
            stacks.insert("Size", size);
            let mut tag = NbtCompound::new();
            tag.insert("Stacks", stacks);
            tag.insert("Visible", visible);
            tag.insert("RenderToggle", toggles);
            tag
        };
        let mut gear = Gear::default();
        gear.read("ring", &kind(1, 1, 2));
        gear.read("secret", &kind(0, 1, 1));
        gear.read("charm", &kind(1, 0, 1));
        gear.read("back", &kind(1, 1, i32::MAX));
        let mut wearers = Wearers::default();
        assert!(wearers.slots(3, &[]).is_empty());
        wearers.apply(3, Change::All(gear));
        let slot = ("ring".to_owned(), 1);
        wearers.apply(3, Change::Hidden { slot, hidden: true });
        let mut icons = vec![0, 0, 0, 1, 4];
        icons.extend(b"ring\x05a:b/c");
        let icons = super::read(&mut Cursor::new(&icons), SET_ICONS);
        wearers.apply(0, icons.unwrap().1);
        let secret = wearers.slots(3, &["secret".to_owned(), "gone".to_owned()]);
        assert_eq!(secret.len(), 1);
        let slots = wearers.slots(3, &[]);
        assert_eq!(slots.len(), SLOTS_OF_A_PAGE);
        let icon = |at: usize| slots[at].icon.as_deref();
        assert_eq!((icon(1), icon(2)), (Some("a:b/c"), None));
        let eyes: Vec<_> = slots.iter().map(|slot| slot.eye.clone()).collect();
        let of = |at: usize| {
            eyes[at]
                .as_ref()
                .map(|eye| (&*eye.slot.0, eye.slot.1, eye.hidden))
        };
        assert_eq!(of(0), Some(("ring", 0, false)));
        assert_eq!(of(1), Some(("ring", 1, true)));
        assert_eq!(of(2), None);
        assert_eq!(of(3), Some(("back", 0, false)));
        let press = eyes[1].as_ref().map(Eye::press);
        let data = [&[4, 4][..], b"ring", &[0, 0, 0, 1]].concat();
        assert_eq!(press, Some(("curios:main", data)));
    }

    #[test]
    fn an_elytra_in_a_slot_glides_even_when_hidden() {
        let mut wearers = Wearers::default();
        let item = Item {
            glides: true,
            ..item("minecraft:elytra")
        };
        let change = Change::Stack {
            slot: slot(),
            cosmetic: false,
            item,
        };
        wearers.apply(3, change);
        let (slot, hidden) = (slot(), true);
        wearers.apply(3, Change::Hidden { slot, hidden });
        assert!(wearers.glides(3) && !wearers.glides(4));
        assert!(holds(430, Some(432)) && !holds(431, Some(432)));
    }

    #[test]
    fn messages_cut_short_are_refused() {
        let mut message = 3i32.to_be_bytes().to_vec();
        message.extend([4, b'b', b'a', b'c', b'k', 0, 0, 0, 0, 1]);
        let read = |bytes: &[u8]| read(&mut Cursor::new(bytes), SYNC_RENDER);
        assert!(matches!(
            read(&message),
            Some((3, Change::Hidden { hidden: false, .. }))
        ));
        for length in 0..message.len() {
            assert!(read(&message[..length]).is_none());
        }
    }
}
