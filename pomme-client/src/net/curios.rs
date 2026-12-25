//! What players wear in Curios' slots. Curios is the slot library most mods
//! use for backpacks, capes and trinkets; its `curios:main` channel says who
//! wears what, which no vanilla packet does.

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;

use simdnbt::owned::{Nbt, NbtCompound};

use super::NetworkEvent;
use crate::entity::worn;
use crate::renderer::pipelines::entity_renderer::ArmorRenderInfo;

const CHANNEL: &str = "curios:main";
/// The messages' numbers, in the order Curios 5 registers them.
const SYNC_STACK: u8 = 7;
const SYNC_CURIOS: u8 = 9;
const SYNC_RENDER: u8 = 13;
/// `SPacketSyncStack.HandlerType.COSMETIC`.
const COSMETIC: i32 = 1;
/// The most slots of a kind, kinds, and wearers kept.
const MAX_INDEX: i32 = 256;
const MAX_KINDS: usize = 256;
const MAX_WEARERS: usize = 4096;

/// One slot: its kind and place among those of that kind.
type Slot = (String, i32);

#[derive(Clone, Debug, Default)]
struct Worn {
    item: Option<ArmorRenderInfo>,
    /// Shown instead of the item.
    cosmetic: Option<ArmorRenderInfo>,
    hidden: bool,
}

/// What one message says.
#[derive(Debug)]
pub enum Change {
    All(Gear),
    Stack {
        slot: Slot,
        cosmetic: bool,
        item: Option<ArmorRenderInfo>,
    },
    Hidden {
        slot: Slot,
        hidden: bool,
    },
}

/// Everything one player has in Curios' slots.
#[derive(Clone, Debug, Default)]
pub struct Gear(BTreeMap<Slot, Worn>);

/// The gear of each player seen, by entity id.
#[derive(Default)]
pub struct Wearers(HashMap<i32, Gear>);

impl Wearers {
    pub fn apply(&mut self, entity: i32, change: Change) {
        if !self.0.contains_key(&entity) && self.0.len() >= MAX_WEARERS {
            return;
        }
        let gear = self.0.entry(entity).or_default();
        match change {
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
            self.0.remove(id);
        }
    }

    /// What `CuriosLayer` draws on `entity`.
    pub fn shown(&self, entity: i32) -> Vec<ArmorRenderInfo> {
        let slots = self
            .0
            .get(&entity)
            .into_iter()
            .flat_map(|gear| gear.0.values());
        slots
            .filter_map(|worn| {
                let item = worn.item.as_ref().filter(|_| !worn.hidden);
                worn.cosmetic.as_ref().or(item).cloned()
            })
            .collect()
    }
}

impl Gear {
    fn change(&mut self, slot: Slot, change: impl FnOnce(&mut Worn)) {
        if self.0.contains_key(&slot) || self.0.len() < MAX_KINDS * 8 {
            change(self.0.entry(slot).or_default());
        }
    }

    /// Adds the slots of kind `id` from its handler's NBT.
    fn read(&mut self, id: &str, tag: &NbtCompound) {
        for (handler, cosmetic) in [("Stacks", false), ("Cosmetics", true)] {
            for item in entries(tag, handler, "Items") {
                let Some(index) = item.int("Slot").filter(|at| (0..MAX_INDEX).contains(at)) else {
                    continue;
                };
                let info = item
                    .string("id")
                    .and_then(|name| shown_item(&name.to_str(), item.compound("tag")));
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

/// How the item `name` shows when worn, with the dye its 1.20.1 `tag` has.
fn shown_item(name: &str, tag: Option<&NbtCompound>) -> Option<ArmorRenderInfo> {
    worn::curio(name)?;
    let color = tag.and_then(|tag| tag.compound("display")?.int("color"));
    Some(ArmorRenderInfo {
        asset_id: name.into(),
        dyed_color: color.map(|color| color as u32 & 0x00ff_ffff),
        ..Default::default()
    })
}

/// The event for a `custom_payload`, if it is one of Curios'.
pub(super) fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    pomme_modpack::active()?;
    let mut cur = Cursor::new(payload);
    if utf(&mut cur)? != CHANNEL {
        return None;
    }
    let kind = byte(&mut cur)?;
    if ![SYNC_STACK, SYNC_CURIOS, SYNC_RENDER].contains(&kind) {
        return None;
    }
    let read = read(&mut cur, kind).map(|(entity_id, change)| NetworkEvent::Curios {
        entity_id,
        change: Box::new(change),
    });
    Some(read.ok_or_else(|| format!("message {kind} can't be read")))
}

fn read(cur: &mut Cursor<&[u8]>, kind: u8) -> Option<(i32, Change)> {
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
        None
    } else {
        let id = varint(cur)?;
        byte(cur)?; // count
        let tag = nbt(cur)?;
        let pack = pomme_modpack::active()?;
        let name = pack.registries.name_of("item", id);
        name.and_then(|name| shown_item(name, tag.as_ref()))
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

    fn item(name: &str) -> Option<ArmorRenderInfo> {
        Some(ArmorRenderInfo {
            asset_id: name.into(),
            ..Default::default()
        })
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
        stack(&mut wearers, true, None);
        wearers.apply(
            3,
            Change::Hidden {
                slot: slot(),
                hidden: true,
            },
        );
        assert!(shown(&wearers).is_empty());
        wearers.remove(&[3]);
        assert!(wearers.0.is_empty());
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
