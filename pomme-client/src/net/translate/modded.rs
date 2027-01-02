//! What a modded 1.20.1 server sends that vanilla's packets don't cover.
//! Nothing here applies unless the session's version has an active mod pack.
//!
//! - Forge spawns entities and opens menus with its own messages on `fml:play`;
//!   both are rewritten onto the vanilla packet, whose handling of modded ids
//!   then applies, leaving out the data only the mod can read
//! - an item's NBT rides along as `custom_data`, so stacks that differ only by
//!   it stay apart, and goes back out in `set_creative_mode_slot`; what vanilla
//!   reads of it comes along as the components it became (`item_nbt`)
//! - an entity type of a mod's is the vanilla kind `entity::modded` declares it
//!   like, else an interaction, invisible but hittable, which keeps only the
//!   entity data every entity has
//! - entity data a mod's serializer wrote can't be sized, so the entries from
//!   there on are left out rather than the whole packet
//! - an argument type of a mod's reads as a single word, its properties sized
//!   by where the next command node can start
//!
//! TODO: `container_click` hashes its stacks, so 1.20.1 gets them without
//! their NBT and answers by sending the slots again.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use pomme_modpack::Pack;
use pomme_registry::builtin::{EntityKind, MobEffect};

use super::*;
use crate::entity;
use crate::entity::modded::{Look, ModdedEntity};
use crate::entity::modded_mount::State;
use crate::entity::recorded::Cue;
use crate::entity::tether;
use crate::net::old_recipes;
use crate::world::contraptions::Contraption;

/// Where `Entity`'s own data ends and a subclass's begins, on 1.20.1.
const ENTITY_DATA_END: u8 = 8;

/// `Entity.DATA_POSE`, which some mods' animations follow.
pub(super) const POSE_INDEX: u8 = 6;

const TAG_COMPOUND: u8 = 10;

/// Wire ids of the packets Forge's messages stand for or become, and native
/// ids of the ones holding a registry id only the pack can name.
pub(super) struct Modded {
    pack: &'static Pack,
    pub(super) actions: super::actions::Packets,
    custom_payload_old_id: u32,
    add_entity_old_id: u32,
    open_screen_old_id: u32,
    merchant_offers_old_id: u32,
    update_mob_effect_id: u32,
    remove_mob_effect_id: u32,
    /// `recipe` and `place_ghost_recipe`.
    recipe_old_ids: [u32; 2],
    /// The native `place_recipe` and `recipe_book_seen_recipe`.
    recipe_book_ids: [u32; 2],
}

/// The active pack, if it is for `protocol`.
fn pack_for(protocol: i32) -> Option<&'static Pack> {
    pomme_modpack::active()
        .map(AsRef::as_ref)
        .filter(|pack| pack.manifest.protocol == protocol)
}

/// Whether a pack is active, for the walkers without a [`Translation`].
fn has_pack() -> bool {
    pomme_modpack::active().is_some()
}

impl Modded {
    pub(super) fn build(
        protocol: i32,
        table: &PacketTable,
        native: &PacketTable,
    ) -> Option<Modded> {
        let pack = pack_for(protocol)?;
        let id = |table, name| required_id(table, Phase::Game, Direction::Clientbound, name);
        Some(Modded {
            pack,
            actions: super::actions::Packets {
                animate: id(table, "animate"),
                entity_event: id(table, "entity_event"),
                custom_payload: id(table, "custom_payload"),
            },
            custom_payload_old_id: id(table, "custom_payload"),
            add_entity_old_id: id(table, "add_entity"),
            open_screen_old_id: id(table, "open_screen"),
            merchant_offers_old_id: id(table, "merchant_offers"),
            update_mob_effect_id: id(native, "update_mob_effect"),
            remove_mob_effect_id: id(native, "remove_mob_effect"),
            recipe_old_ids: ["recipe", "place_ghost_recipe"].map(|name| id(table, name)),
            recipe_book_ids: ["place_recipe", "recipe_book_seen_recipe"]
                .map(|name| required_id(native, Phase::Game, Direction::Serverbound, name)),
        })
    }

    /// The vanilla wire frame a Forge play message stands for; `None` for any
    /// other packet.
    pub(super) fn forge_message(
        &self,
        wire_id: u32,
        payload: &[u8],
        menu_data: &mut Option<Vec<u8>>,
        contraptions: &mut Vec<(i32, Contraption)>,
    ) -> Option<Vec<u8>> {
        if wire_id != self.custom_payload_old_id {
            return None;
        }
        let mut cur = Cursor::new(payload);
        if read_utf(&mut cur)? != "fml:play" {
            return None;
        }
        match read_u8(&mut cur)? {
            0 => {
                let (entity, spawned) = self.spawn_entity(&mut cur)?;
                let data = var_u32(&mut cur).and_then(|len| read_bytes(&mut cur, len as usize));
                let blocks = data.and_then(Contraption::read);
                contraptions.extend(blocks.map(|blocks| (entity as i32, blocks)));
                Some(spawned)
            }
            1 => {
                let screen = self.open_container(&mut cur)?;
                // What the mod's screen starts from, which `open_screen` can't
                // carry.
                let len = var_u32(&mut cur)? as usize;
                *menu_data = Some(read_bytes(&mut cur, len)?.to_vec());
                Some(screen)
            }
            _ => None,
        }
    }

    /// The vanilla wire frame with the offers a trading post now has complete;
    /// `None` for any other packet.
    pub(super) fn trading_post(
        &self,
        wire_id: u32,
        payload: &[u8],
        state: &mut SessionState,
    ) -> Option<Vec<u8>> {
        if wire_id != self.custom_payload_old_id {
            return None;
        }
        let (message, offers) = state.trading_post.read(payload)?;
        state.traders = Some(message);
        let mut out = Vec::new();
        wire::write_varint(&mut out, self.merchant_offers_old_id);
        out.extend_from_slice(&offers?);
        Some(out)
    }

    /// The wire frame that hands a packet naming recipes on to
    /// [`old_recipes`]; `None` for any other packet.
    pub(super) fn unlocked_recipes(&self, wire_id: u32, payload: &[u8]) -> Option<Vec<u8>> {
        let [unlocked, ghost] = self.recipe_old_ids;
        let kind = match wire_id {
            id if id == unlocked => old_recipes::UNLOCKED,
            id if id == ghost => old_recipes::GHOST,
            _ => return None,
        };
        let mut out = Vec::new();
        wire::write_varint(&mut out, self.custom_payload_old_id);
        out.extend(old_recipes::carry(kind, payload));
        Some(out)
    }

    /// The wire frames for the native recipe book's packet `id`, which names
    /// a recipe there; `None` for any other packet.
    pub(super) fn recipe_book(&self, id: u32, old_id: u32, body: &[u8]) -> Option<Vec<Vec<u8>>> {
        let [place, seen] = self.recipe_book_ids;
        let body = match id {
            _ if id == place => old_recipes::place(body),
            _ if id == seen => old_recipes::seen(body),
            _ => return None,
        };
        let frame = body.map(|body| {
            let mut out = Vec::with_capacity(body.len() + 1);
            wire::write_varint(&mut out, old_id);
            out.extend(body);
            out
        });
        Some(frame.into_iter().collect())
    }

    fn spawn_entity(&self, cur: &mut Cursor<&[u8]>) -> Option<(u32, Vec<u8>)> {
        let entity_type = var_u32(cur)?;
        let entity = read_bytes(cur, 4)?
            .try_into()
            .ok()
            .map(u32::from_be_bytes)?;
        let mut out = Vec::with_capacity(64);
        wire::write_varint(&mut out, self.add_entity_old_id);
        wire::write_varint(&mut out, entity);
        out.extend_from_slice(read_bytes(cur, 16)?); // uuid
        wire::write_varint(&mut out, entity_type);
        out.extend_from_slice(read_bytes(cur, 24 + 3)?); // position, pitch, yaw, head yaw
        wire::write_varint(&mut out, 0); // data
        out.extend_from_slice(read_bytes(cur, 6)?); // velocity
        Some((entity, out))
    }

    fn open_container(&self, cur: &mut Cursor<&[u8]>) -> Option<Vec<u8>> {
        let menu = var_u32(cur)?;
        let window = var_u32(cur)?;
        let mut out = Vec::with_capacity(64);
        wire::write_varint(&mut out, self.open_screen_old_id);
        wire::write_varint(&mut out, window);
        wire::write_varint(&mut out, menu);
        copy_utf(cur, &mut out)?; // title
        Some(out)
    }

    /// The payload of native packet `id` with its effect in native ids,
    /// `Some(None)` when that is unknown; `None` for any other packet.
    pub(super) fn remap_effect(&self, id: u32, payload: &[u8]) -> Option<Option<Vec<u8>>> {
        if id != self.update_mob_effect_id && id != self.remove_mob_effect_id {
            return None;
        }
        // An export without the registry says nothing of its ids.
        if self.pack.registries.names("mob_effect").is_empty() {
            return None;
        }
        Some(self.native_effect(payload))
    }

    fn native_effect(&self, payload: &[u8]) -> Option<Vec<u8>> {
        let mut cur = Cursor::new(payload);
        let mut out = Vec::with_capacity(payload.len());
        copy_varint(&mut cur, &mut out)?; // entity
        let name = self
            .pack
            .registries
            .name_of("mob_effect", var_u32(&mut cur)?)?;
        let native = match name.parse::<MobEffect>() {
            Ok(effect) => effect.to_u32(),
            Err(_) => crate::mob_effect::modded_id(name)?,
        };
        wire::write_varint(&mut out, native);
        out.extend_from_slice(&payload[cur.position() as usize..]);
        Some(out)
    }
}

pub(super) fn read_bytes<'a>(cur: &mut Cursor<&'a [u8]>, len: usize) -> Option<&'a [u8]> {
    let at = cur.position() as usize;
    advance(cur, len)?;
    Some(&cur.get_ref()[at..at + len])
}

pub(super) fn read_utf<'a>(cur: &mut Cursor<&'a [u8]>) -> Option<&'a str> {
    let len = var_u32(cur)? as usize;
    std::str::from_utf8(read_bytes(cur, len)?).ok()
}

/// What is declared of a mod's entity type, `id` in native numbering.
pub(super) fn declared_entity(id: u32) -> Option<&'static ModdedEntity> {
    entity::modded::of_type(RegistryTable::native().name_of(ClientRegistry::EntityType, id)?)
}

/// What a mod's entity type, `id` in native numbering, spawns as; `None` for
/// an id nothing has.
pub fn modded_entity(id: u32) -> Option<(EntityKind, Option<Look>)> {
    if let Some(entity) = declared_entity(id) {
        return Some((entity.kind, Some(Look::new(entity))));
    }
    let name = RegistryTable::native().name_of(ClientRegistry::EntityType, id)?;
    tracing::debug!("Standing an interaction in for {name}");
    Some((EntityKind::Interaction, None))
}

/// The recording a mod's undeclared entity type, `id` on the wire, is drawn
/// with.
pub fn recorded_entity(id: u32) -> Option<&'static entity::recorded::Recording> {
    pomme_modpack::active()?;
    let id = native_id(ClientRegistry::EntityType, id)?;
    if declared_entity(id).is_some() {
        return None;
    }
    entity::recorded::of_type(RegistryTable::native().name_of(ClientRegistry::EntityType, id)?)
}

/// Whether a vanilla type, `id` in native numbering, is drawn as a mod's is:
/// the export records those the native version draws otherwise.
pub fn is_recorded_vanilla(id: u32) -> bool {
    RegistryTable::native()
        .name_of(ClientRegistry::EntityType, id)
        // A recorded shulker never opens and a recorded camel never sits; the
        // native ones are the same.
        .is_some_and(|name| {
            !name.contains(':')
                && !matches!(name, "shulker" | "camel" | "frog")
                && entity::recorded::of_type(name).is_some()
        })
}

/// Whether `value` is one whole varint.
fn is_varint(value: &[u8]) -> bool {
    let end = value.iter().position(|byte| byte & 0x80 == 0);
    value.len() <= 5 && end.is_some_and(|end| end + 1 == value.len())
}

/// An entity of a mod's type: the data only the mod reads, which picks one of
/// the looks its recording has.
pub(super) struct Placeholder {
    recording: Option<&'static entity::recorded::Recording>,
    data: HashMap<u8, Vec<u8>>,
    look: usize,
    /// The health the last entity data gave, as the server wrote it.
    health: Option<[u8; 4]>,
    /// The action the last entity data began, or `None` for having ended it.
    action: Option<Option<usize>>,
    /// The painted layers' data that changed, by its native index.
    paint: Vec<(u8, Vec<u8>)>,
    /// What its data says of it as a mount.
    mount: State,
    /// And of its chain from another entity.
    tether: tether::State,
}

impl Placeholder {
    /// The longest value kept; none that picks a look is near it.
    const MAX_VALUE: usize = 1024;

    /// For an entity of type `id`, in native numbering.
    pub(super) fn new(id: u32) -> Self {
        let name = RegistryTable::native().name_of(ClientRegistry::EntityType, id);
        Self {
            recording: name.and_then(entity::recorded::of_type),
            data: HashMap::new(),
            look: 0,
            health: None,
            action: None,
            paint: Vec::new(),
            mount: State::default(),
            tether: tether::State::default(),
        }
    }

    pub(super) fn set(&mut self, index: u8, value: &[u8]) {
        if self.recording.is_none() || value.len() > Self::MAX_VALUE {
            return;
        }
        let old = self.data.insert(index, value.to_vec());
        if old.as_deref() == Some(value) {
            return;
        }
        if index == LIVING_HEALTH && self.recording.is_some_and(|recording| recording.living) {
            self.health = value.try_into().ok();
        }
        if let Some(recording) = self.recording
            && is_varint(value)
        {
            let places = recording.painted_places(index);
            self.paint.extend(places.map(|at| (at, value.to_vec())));
        }
        let action = |value: &[u8]| self.action(&Cue::Data(index, value.to_vec()));
        if let Some(begun) = action(value) {
            self.action = Some(Some(begun));
        } else if old.is_some_and(|old| action(&old).is_some()) {
            self.action.get_or_insert(None);
        }
    }

    /// The recorded action that `cue` starts.
    pub(super) fn action(&self, cue: &Cue) -> Option<usize> {
        self.recording?.action(cue)
    }

    pub(super) fn take_action(&mut self) -> Option<Option<usize>> {
        self.action.take()
    }

    /// See [`entity::recorded::Recording::known_value`].
    pub(super) fn known_value(&self, index: u8, data: &[u8]) -> Option<usize> {
        self.recording?.known_value(index, data)
    }

    /// Adds the look and the health to native entity data if they have changed.
    pub(super) fn write_look(&mut self, out: &mut Vec<u8>) {
        let Some(recording) = self.recording else {
            return;
        };
        let look = recording.look_for(&self.data);
        if look != self.look {
            self.look = look;
            out.extend_from_slice(&[entity::modded::VARIANT_INDEX, INT_SERIALIZER]);
            wire::write_varint(out, look as u32);
        }
        if let Some(health) = self.health.take() {
            out.extend_from_slice(&[entity::modded::HEALTH_INDEX, FLOAT_SERIALIZER]);
            out.extend_from_slice(&health);
        }
        if let Some(spec) = entity::modded_mount::of_type(recording.name()) {
            let added = AddedData::of("minecraft:pig");
            let state = State::read(spec, |index| {
                Some(self.data.get(&added.with_mods(index)?)?.as_slice())
            });
            if state != self.mount {
                self.mount = state;
                out.extend_from_slice(&[entity::modded_mount::STATE_INDEX, INT_SERIALIZER]);
                wire::write_varint(out, state.pack() as u32);
            }
        }
        if let Some(spec) = tether::of_type(recording.name()) {
            let added = match recording.living {
                true => AddedData::of("minecraft:pig"),
                false => AddedData(&[]),
            };
            let state = tether::State::read(spec, |index| {
                Some(self.data.get(&added.with_mods(index)?)?.as_slice())
            });
            let old = std::mem::replace(&mut self.tether, state);
            if state.from != old.from {
                out.extend_from_slice(&[tether::FROM_INDEX, INT_SERIALIZER]);
                wire::write_varint(out, state.from as u32);
            }
            if state.progress != old.progress {
                out.extend_from_slice(&[tether::PROGRESS_INDEX, FLOAT_SERIALIZER]);
                out.extend_from_slice(&state.progress.to_be_bytes());
            }
            if state.flags() != old.flags() {
                out.extend_from_slice(&[tether::FLAGS_INDEX, INT_SERIALIZER]);
                wire::write_varint(out, state.flags() as u32);
            }
        }
        for (index, value) in self.paint.drain(..) {
            out.extend_from_slice(&[index, INT_SERIALIZER]);
            out.extend_from_slice(&value);
        }
    }
}

/// The numbers of the entity data mods add to a vanilla entity, in order.
#[derive(Clone, Copy)]
pub(super) struct AddedData(&'static [u8]);

impl AddedData {
    /// For an entity of type `id`, in native numbering.
    pub(super) fn of_type(id: u32) -> Self {
        let native = RegistryTable::native();
        let name = native.name_of(ClientRegistry::EntityType, id);
        Self::of(name.unwrap_or_default())
    }

    pub(super) fn of(name: &str) -> Self {
        static ALL: OnceLock<HashMap<String, Vec<u8>>> = OnceLock::new();
        let Some(pack) = pomme_modpack::active() else {
            return Self(&[]);
        };
        let load = || pack.optional_table("entity_data").unwrap_or_default();
        let name = if name.contains(':') {
            Cow::Borrowed(name)
        } else {
            Cow::Owned(format!("minecraft:{name}"))
        };
        Self(ALL.get_or_init(load).get(&*name).map_or(&[], Vec::as_slice))
    }

    /// The number the data that is `index` with no mods has with them.
    fn with_mods(self, index: u8) -> Option<u8> {
        (index..=u8::MAX).find(|&at| self.vanilla(at) == Some(index))
    }

    /// The number vanilla has for the data at `index`, `None` if a mod added
    /// it.
    pub(super) fn vanilla(self, index: u8) -> Option<u8> {
        if self.0.contains(&index) {
            return None;
        }
        let before = self.0.iter().filter(|added| **added < index).count();
        index.checked_sub(u8::try_from(before).ok()?)
    }
}

/// Native `EntityDataSerializers.INT`.
const INT_SERIALIZER: u8 = 1;
/// Native `EntityDataSerializers.FLOAT`.
const FLOAT_SERIALIZER: u8 = 3;
/// 1.20.1's `LivingEntity.DATA_HEALTH_ID`.
const LIVING_HEALTH: u8 = 9;

/// Whether entity data at `index` means nothing on a placeholder.
pub(super) fn is_mod_entity_data(index: u8) -> bool {
    index >= ENTITY_DATA_END
}

/// Ends the entity data in `out` before the entry begun at `entry`, which
/// can't be read past. `None`, failing the packet, without a pack.
pub(super) fn end_entity_data(
    mut out: Vec<u8>,
    entry: usize,
    placeholder: Option<&mut Placeholder>,
) -> Option<Vec<u8>> {
    if !has_pack() {
        return None;
    }
    tracing::debug!("Leaving out entity data from an entry only a mod can read");
    out.truncate(entry);
    if let Some(placeholder) = placeholder {
        placeholder.write_look(&mut out);
    }
    out.push(0xFF);
    Some(out)
}

/// Whether a particle type is a mod's whose options, if it has any, can't be
/// sized. An export that doesn't say makes every one of a mod's so.
pub(super) fn is_opaque_particle(name: &str) -> bool {
    #[derive(serde::Deserialize)]
    struct Row {
        simple: bool,
    }
    static TYPES: std::sync::LazyLock<HashMap<String, Row>> = std::sync::LazyLock::new(|| {
        pomme_modpack::active()
            .and_then(|pack| pack.optional_table("particles"))
            .unwrap_or_default()
    });
    name.contains(':') && !TYPES.get(name).is_some_and(|row| row.simple)
}

/// The attribute the game itself has now for one Forge had first, and what to
/// add to its base: Forge's step height comes on top of the entity's own, here
/// the player's, as only theirs is used.
// TODO: `forge:entity_gravity`. Forge's slow falling is a modifier of it that
// the real client adds and removes by itself every tick.
pub(super) fn forge_attribute(name: &str) -> Option<(u32, f64)> {
    let (now, more) = match name {
        "forge:block_reach" => ("block_interaction_range", 0.0),
        "forge:entity_reach" => ("entity_interaction_range", 0.0),
        "forge:step_height_addition" => ("step_height", 0.6),
        _ => return None,
    };
    let names = RegistryTable::native().names(ClientRegistry::Attribute);
    let id = names.iter().position(|name| *name == now)?;
    Some((id as u32, more))
}

/// Whether an attribute the native version lacks is left out by itself.
pub(super) fn skips_unknown_attributes() -> bool {
    has_pack()
}

/// Moves `cur` past the properties of a mod's argument type and writes a
/// `brigadier:string` single word in its place. `None` without a pack or for
/// an id it leaves unused, which has no name.
/// Only the mod knows how long its properties are, so `ahead` finds where the
/// packet reads on; the caller checks that it then ends where it should.
pub(super) fn stand_in_parser(
    cur: &mut Cursor<&[u8]>,
    out: &mut Vec<u8>,
    name: &str,
    ahead: NodesAhead<'_>,
) -> Option<()> {
    if !has_pack() || name.is_empty() {
        return None;
    }
    if name == "forge:enum" {
        skip_utf(cur)?; // the enum's class
    } else {
        let at = cur.position() as usize;
        let length = (0..=NodesAhead::MAX_PROPERTIES).find(|&length| {
            let mut probe = Cursor::new(*cur.get_ref());
            probe.set_position(at as u64);
            advance(&mut probe, length).is_some() && ahead.follow(&mut probe).is_some()
        })?;
        advance(cur, length)?;
    }
    let string =
        RegistryTable::native().id_of(ClientRegistry::CommandArgumentType, "brigadier:string")?;
    wire::write_varint(out, string);
    wire::write_varint(out, 0); // SINGLE_WORD
    Some(())
}

/// What comes after a mod's argument type in the `commands` packet.
pub(super) struct NodesAhead<'a> {
    pub(super) registries: &'a RegistryTable,
    /// The nodes of the whole packet, and those after this one.
    pub(super) count: u32,
    pub(super) left: u32,
    /// Whether this node ends with a suggestion provider.
    pub(super) suggestions: bool,
}

impl NodesAhead<'_> {
    const MAX_PROPERTIES: usize = 64;
    /// How many nodes have to read well for the place to count.
    const PROBED: u32 = 6;

    /// Whether the packet reads on from `cur`, as far as the next argument
    /// type that is a mod's.
    fn follow(&self, cur: &mut Cursor<&[u8]>) -> Option<()> {
        if self.suggestions {
            Self::name(cur)?;
        }
        for _ in 0..self.left.min(Self::PROBED) {
            let flags = read_u8(cur)?;
            let children = var_u32(cur)?;
            // Only the root is of type 0, and it is written first.
            if !matches!(flags & 0x03, 1 | 2) || flags >= 0x20 || children >= self.count {
                return None;
            }
            for _ in 0..children + u32::from(flags & 0x08 != 0) {
                (var_u32(cur)? < self.count).then_some(())?;
            }
            Self::name(cur)?;
            if flags & 0x03 == 2 {
                let parser = var_u32(cur)?;
                let name = self
                    .registries
                    .name_of(ClientRegistry::CommandArgumentType, parser)
                    .filter(|name| !name.is_empty())?;
                if name.contains(':') && !name.starts_with("brigadier:") {
                    return Some(());
                }
                skip_parser_properties(cur, name)?;
                if flags & 0x10 != 0 {
                    Self::name(cur)?;
                }
            }
        }
        if self.left <= Self::PROBED {
            let root = var_u32(cur)?;
            return (root < self.count && cur.position() as usize == cur.get_ref().len())
                .then_some(());
        }
        Some(())
    }

    /// Moves past a string that can be a node's name.
    fn name(cur: &mut Cursor<&[u8]>) -> Option<()> {
        let len = var_u32(cur)? as usize;
        let at = cur.position() as usize;
        advance(cur, len)?;
        let name = std::str::from_utf8(&cur.get_ref()[at..at + len]).ok()?;
        (!name.is_empty() && !name.contains(char::is_control)).then_some(())
    }
}

fn custom_data_id() -> Option<u32> {
    RegistryTable::native().id_of(ClientRegistry::DataComponentType, "custom_data")
}

/// The component patch of a present 1.20.1 `stack`, the bytes of its item
/// form: its NBT as `custom_data` and the components that says, or nothing
/// without a pack.
pub(super) fn write_item_patch(out: &mut Vec<u8>, stack: &[u8], named_nbt: bool) {
    let nbt = || {
        let mut cur = Cursor::new(stack);
        advance(&mut cur, 1)?; // present
        let item = var_u32(&mut cur)?;
        advance(&mut cur, 1)?; // count
        let mut nbt = Vec::new();
        copy_unnamed_nbt(&mut cur, &mut nbt, named_nbt)?;
        (nbt.first() == Some(&TAG_COMPOUND)).then_some((custom_data_id()?, item, nbt))
    };
    match has_pack().then(nbt).flatten() {
        Some((id, item, nbt)) => {
            let meaning = item_components(item, &nbt).unwrap_or_default();
            wire::write_varint(out, 1 + meaning.len() as u32); // added
            wire::write_varint(out, 0); // removed
            wire::write_varint(out, id);
            out.extend_from_slice(&nbt);
            for (id, value) in meaning {
                wire::write_varint(out, id);
                out.extend_from_slice(&value);
            }
        }
        None => out.extend_from_slice(&[0, 0]),
    }
}

fn item_components(item: u32, nbt: &[u8]) -> Option<Vec<(u32, Box<[u8]>)>> {
    let item = pomme_modpack::active()?.registries.name_of("item", item)?;
    named_item_components(&pomme_registry::Identifier::new(item).to_string(), nbt)
}

fn named_item_components(item: &str, nbt: &[u8]) -> Option<Vec<(u32, Box<[u8]>)>> {
    match simdnbt::owned::read_tag(&mut Cursor::new(nbt)).ok()? {
        simdnbt::owned::NbtTag::Compound(tag) => Some(item_nbt::components(item, &tag)),
        _ => None,
    }
}

/// The components a 1.20.1 stack of `item` with `tag` has here, the tag itself
/// among them.
pub(crate) fn item_patch(
    item: &str,
    tag: &simdnbt::owned::NbtCompound,
) -> pomme_protocol::item::ComponentPatch {
    let mut nbt = vec![TAG_COMPOUND];
    tag.write(&mut nbt);
    let own = custom_data_id().map(|id| (id, nbt.into()));
    let mut added: Vec<(u32, Box<[u8]>)> = own.into_iter().collect();
    added.extend(item_nbt::components(item, tag));
    pomme_protocol::item::ComponentPatch {
        added,
        removed: Vec::new(),
    }
}

/// One `item`, `name` to the pack, with the tag that `nbt` is as a file, as it
/// would come from the server.
pub fn tagged_stack(
    item: pomme_registry::builtin::ItemKind,
    name: &str,
    nbt: &[u8],
) -> Option<pomme_item::ItemStackData> {
    use pomme_registry::builtin::DataComponentKind;
    let mut tag = Vec::new();
    copy_unnamed_nbt(&mut Cursor::new(nbt), &mut tag, true)?;
    if tag.first() != Some(&TAG_COMPOUND) {
        return None;
    }
    let mut stack = pomme_item::ItemStackData::new(item, 1);
    for (id, value) in named_item_components(name, &tag)? {
        let kind = DataComponentKind::from_u32(id)?;
        stack.component_patch.set(kind, value);
    }
    stack
        .component_patch
        .set(DataComponentKind::CustomData, tag);
    Some(stack)
}

/// Takes the `custom_data` [`write_item_patch`] added back out of `patch`,
/// and with it the components it stood for.
pub(super) fn take_item_nbt(
    patch: &mut pomme_protocol::item::ComponentPatch,
) -> Option<(u32, Box<[u8]>)> {
    let id = custom_data_id().filter(|_| has_pack())?;
    let at = patch.added.iter().position(|(added, _)| *added == id)?;
    let nbt = patch.added.swap_remove(at);
    patch.added.clear();
    patch.removed.clear();
    Some(nbt)
}

/// Gives the 1.20.1 stack ending `out` the NBT of the patch at `cur`, if
/// [`take_item_nbt`] left one there.
pub(super) fn append_item_nbt(cur: &mut Cursor<&[u8]>, out: &mut Vec<u8>) -> Option<()> {
    let added = var_u32(cur)?;
    varint_span(cur)?; // removed
    if added == 0 {
        return Some(());
    }
    varint_span(cur)?; // custom_data
    let len = var_u32(cur)? as usize;
    let (tag, payload) = read_bytes(cur, len)?.split_first()?;
    out.pop(); // the absent NBT
    out.extend_from_slice(&[*tag, 0, 0]); // with an empty root name
    out.extend_from_slice(payload);
    Some(())
}

#[cfg(test)]
mod tests;
