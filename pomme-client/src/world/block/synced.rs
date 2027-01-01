//! Blocks whose look is in their block entity, as LDLib sends it: GregTech's
//! machines and pipes. The library numbers what it sends; the export's
//! `synced.json` says what the numbers mean. A machine's model file has a part
//! for each of its looks, a pipe's one for each side, and the block entity
//! says which of them to draw.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use pomme_block::BlockState;
use pomme_protocol::codec::Reader;
use pomme_registry::builtin::BlockEntityKind;
use serde::Deserialize;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

use super::condition::Condition;
use super::model::{BakedModel, BakedQuad, Direction};
use super::pipes::{self, Pipe};
use super::render_assets::{BlockRenderView, ModelSeed, Tint};
use super::{BlockStateTable, PropMap, side_pictures};
use crate::net::NetworkEvent;
use crate::net::registry_holder::RegistryHolder;
use crate::position::BlockPos;
use crate::world::block_entity::StoredBlockEntity;
use crate::world::chunk::ChunkStore;

const CHANNEL: &str = "ldlib:networking";
/// `SPacketManagedPayload`'s number in [`CHANNEL`].
const FIELDS: u8 = 2;
/// The compound with the fields in a block entity's data.
const TAG: &str = "sync";
/// A pipe that is no block in the world shows north and south.
const PIPE_ALONE: u8 = 0b1100;
const MAX_TEXT: usize = 1024;
const MAX_STRING: usize = 32767;
const MAX_DEPTH: u32 = 8;
/// What GregTech writes for no material, as one without a frame has.
const NO_MATERIAL: &str = "gtceu:null";
/// The most reasons shown for a machine that does nothing.
const MAX_REASONS: usize = 16;

/// The export's `synced.json`.
#[derive(Deserialize, Default)]
struct Raw {
    /// Lists of field names, in the order of a message's bits.
    #[serde(default)]
    fields: Vec<Vec<String>>,
    /// By block, its place in `fields`.
    #[serde(default)]
    blocks: HashMap<String, usize>,
    /// By block and field, the place in `fields` of the field's own.
    #[serde(default)]
    inside: HashMap<String, HashMap<String, usize>>,
    /// By number, the Java class that reads a value.
    #[serde(default)]
    payloads: HashMap<u8, String>,
    /// By number, what a machine's model is chosen by.
    #[serde(default)]
    looks: Vec<HashMap<String, String>>,
    /// By block, the look of a new machine.
    #[serde(default)]
    first_looks: HashMap<String, usize>,
    /// By block, the colours of an unpainted machine's tint indices, where
    /// they aren't white.
    #[serde(default)]
    colors: HashMap<String, HashMap<u32, u32>>,
    #[serde(default)]
    pipes: HashMap<String, Pipe>,
    #[serde(default)]
    pipe_shapes: Vec<pipes::Shape>,
    /// By item, the kinds of tool it is.
    #[serde(default)]
    tools: HashMap<String, Vec<String>>,
    /// The items that go on a side of a block.
    #[serde(default)]
    cover_items: HashSet<String>,
}

struct Table {
    raw: Raw,
    /// Each name and value in `looks`, which stays for the whole run.
    texts: HashSet<&'static str>,
    looks: Vec<Arc<PropMap>>,
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let raw: Raw = pomme_modpack::active()
        .and_then(|pack| pack.optional_table("synced"))
        .unwrap_or_default();
    Table::new(raw)
});

impl Table {
    fn new(raw: Raw) -> Self {
        let mut texts: HashSet<&'static str> = HashSet::new();
        let looks = raw
            .looks
            .iter()
            .map(|look| {
                let mut keep = |text: &str| -> &'static str {
                    if let Some(kept) = texts.get(text) {
                        return kept;
                    }
                    let kept: &'static str = Box::leak(text.to_owned().into_boxed_str());
                    texts.insert(kept);
                    kept
                };
                let pairs = look.iter().map(|(name, value)| (keep(name), keep(value)));
                Arc::new(PropMap::from_pairs(pairs.collect()))
            })
            .collect();
        Self { raw, texts, looks }
    }

    fn field(&self, block: &str, name: &str) -> Option<usize> {
        let fields = self.raw.fields.get(*self.raw.blocks.get(block)?)?;
        fields.iter().position(|field| field == name)
    }

    /// What the field `inner` of the field `name` holds.
    fn inner<'a>(
        &self,
        block: &str,
        nbt: &'a NbtCompound,
        [name, inner]: [&str; 2],
    ) -> Option<&'a NbtTag> {
        let own = value_of(nbt.compound(TAG)?, self.field(block, name)?)?.compound()?;
        let fields = self.raw.inside.get(block)?.get(name)?;
        let fields = self.raw.fields.get(*fields)?;
        value_of(own, fields.iter().position(|field| field == inner)?)
    }

    fn waits(&self, block: &str, nbt: &NbtCompound, field: &str) -> Option<Vec<String>> {
        let inner = |name: &str| self.inner(block, nbt, [field, name]);
        let text = |tag: &NbtTag| tag.string().map(|text| text.to_str().into_owned());
        let reason = inner("waitingReason").and_then(text);
        let failures = inner("failureReasons").and_then(|tag| tag.list()?.compounds());
        let failures = failures.into_iter().flatten().take(MAX_REASONS);
        let failures: Vec<String> = failures.filter_map(|entry| text(entry.get("p")?)).collect();
        if reason.is_none() && failures.is_empty() {
            return None;
        }
        Some(match inner("status").and_then(text).as_deref() {
            Some("waiting") => reason.into_iter().collect(),
            Some("idle") => failures,
            _ => Vec::new(),
        })
    }

    /// The look a message numbers, or the one a block entity's data spells
    /// out. What the data leaves out is as in `block`'s first look.
    fn look(&self, block: &str, tag: &NbtTag) -> Option<Arc<PropMap>> {
        if let Some(number) = tag.int() {
            return self.looks.get(usize::try_from(number).ok()?).cloned();
        }
        let own = tag.compound()?.compound("Properties");
        let known = |text: &str| self.texts.get(text).copied();
        let own = own.into_iter().flat_map(NbtCompound::iter);
        let own = own.filter_map(|(name, value)| {
            Some((known(&name.to_str())?, known(&value.string()?.to_str())?))
        });
        let first = self.first_look(block);
        let first = first.into_iter().flat_map(|look| look.entries());
        let pairs: HashMap<_, _> = first.chain(own).collect();
        Some(Arc::new(PropMap::from_pairs(pairs.into_iter().collect())))
    }

    fn first_look(&self, block: &str) -> Option<&Arc<PropMap>> {
        self.looks.get(*self.raw.first_looks.get(block)?)
    }
}

/// Whether the pack has any such blocks.
pub(super) fn any() -> bool {
    !TABLE.raw.blocks.is_empty()
}

pub fn is_synced(block: &str) -> bool {
    TABLE.raw.blocks.contains_key(block)
}

/// When a part of a model is drawn.
#[derive(Clone, Debug)]
pub enum When {
    Always,
    Look(Condition),
    /// The pipe goes on there.
    Joined(Direction),
    /// It does, but lets nothing through.
    Blocked(Direction),
}

/// A model's parts, each drawn or not by its block entity.
#[derive(Debug)]
pub struct States {
    /// The block the model file is for.
    pub block: String,
    pub parts: Vec<(When, Vec<BakedQuad>)>,
}

/// What a block entity says of how its block looks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placed {
    look: Option<Arc<PropMap>>,
    joined: u8,
    blocked: u8,
    /// The colour it was painted.
    paint: Option<u32>,
    /// Its covers, and where it puts things out.
    pictures: Vec<side_pictures::Picture>,
    /// The sides with a cover.
    covered: u8,
    /// The material of the frame round a pipe.
    frame: Option<String>,
}

impl Placed {
    pub fn is_joined(&self, side: Direction) -> bool {
        self.joined & 1 << side as u8 != 0
    }

    pub fn is_blocked(&self, side: Direction) -> bool {
        self.blocked & 1 << side as u8 != 0
    }

    pub fn is_covered(&self, side: Direction) -> bool {
        self.covered & 1 << side as u8 != 0
    }

    pub fn has_frame(&self) -> bool {
        self.frame.is_some()
    }

    #[cfg(test)]
    pub(super) fn for_test(joined: u8, covered: u8) -> Self {
        Self {
            joined,
            covered,
            ..Self::default()
        }
    }

    /// The frame round a pipe: its block, and that one's model without the
    /// sides that have a cover.
    pub fn frame(
        &self,
        registry: BlockRenderView<'_>,
        seed: ModelSeed,
    ) -> Option<(BlockState, Vec<BakedQuad>)> {
        let name = format!("{}_frame", self.frame.as_ref()?);
        let state = registry.block_state_table().first_state_of(&name)?;
        let covered = |side| self.pictures.iter().any(|picture| picture.covers(side));
        let bare = |quad: &&BakedQuad| !quad.cullface.is_some_and(covered);
        let quads = registry.model_quads(state, seed)?;
        Some((state, quads.into_iter().filter(bare).cloned().collect()))
    }

    /// The value its look has for `name`.
    pub fn look(&self, name: &str) -> Option<&str> {
        self.look.as_ref()?.get(name)
    }
}

impl PartialEq for PropMap {
    fn eq(&self, other: &Self) -> bool {
        self.entries().eq(other.entries())
    }
}

impl std::fmt::Debug for PropMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.entries()).finish()
    }
}

impl States {
    /// The parts of one placed as `placed`, or of one alone.
    pub fn quads(&self, placed: Option<&Placed>) -> Vec<BakedQuad> {
        let first = TABLE.first_look(&self.block);
        let look = placed.and_then(|placed| placed.look.as_ref()).or(first);
        let joined = placed.map_or(PIPE_ALONE, |placed| placed.joined);
        let blocked = placed.map_or(0, |placed| placed.blocked);
        let has = |mask: u8, side: Direction| mask & 1 << side as u8 != 0;
        let drawn = |when: &When| match when {
            When::Always => true,
            When::Look(Condition::Always) => true,
            When::Look(condition) => look.is_some_and(|look| condition.matches(look)),
            When::Joined(side) => has(joined, *side),
            When::Blocked(side) => has(joined, *side) && has(blocked, *side),
        };
        let parts = self.parts.iter().filter(|(when, _)| drawn(when));
        let mut quads: Vec<_> = parts.flat_map(|(_, quads)| quads.iter().cloned()).collect();
        // Paint colours what a pipe's material does, and a machine's hull.
        let machine = !self.block.is_empty();
        let paint = placed.and_then(|placed| placed.paint);
        let own = TABLE.raw.colors.get(&self.block);
        for quad in &mut quads {
            let Some(index) = quad.tint_index else {
                continue;
            };
            let painted = index == 1 || !machine && index == 0;
            let color = paint.filter(|_| painted);
            let color = color.or_else(|| own?.get(&index).copied());
            if let Some(color) = color {
                quad.tint = Tint::Constant(color);
            }
        }
        let pictures = placed.map_or(&[][..], |placed| &placed.pictures);
        quads.extend(pictures.iter().flat_map(side_pictures::Picture::quads));
        quads
    }
}

/// The quads of `model` in the world, with what its block entity says, if it
/// said anything yet; `None` for a model that is always the same.
pub fn quads(model: &BakedModel, placed: Option<&Placed>) -> Option<Vec<BakedQuad>> {
    let untold = Placed::default();
    Some(
        model
            .states
            .as_ref()?
            .quads(Some(placed.unwrap_or(&untold))),
    )
}

/// The looks of the blocks in `column`.
pub fn in_column(
    chunks: &ChunkStore,
    states: BlockStateTable,
    column: crate::position::ChunkPos,
) -> HashMap<[i32; 3], Placed> {
    if TABLE.raw.blocks.is_empty() {
        return HashMap::new();
    }
    let middle = |chunk: i32| f64::from(chunk) * 16.0 + 8.0;
    let centre = glam::DVec3::new(middle(column.x), 0.0, middle(column.z));
    let entities = chunks.block_entities.near(centre, 0.0);
    let looks = entities.filter_map(|(pos, entity)| {
        let state = chunks.get_block_state(pos.x, pos.y, pos.z);
        let placed = placed(states.block_state_data(state).id(), &entity.nbt)?;
        Some(([pos.x, pos.y, pos.z], placed))
    });
    looks.collect()
}

/// What the data of `block`'s block entity says of its look.
pub fn placed(block: &str, nbt: &NbtCompound) -> Option<Placed> {
    placed_by(&TABLE, block, nbt)
}

fn placed_by(table: &Table, block: &str, nbt: &NbtCompound) -> Option<Placed> {
    let sync = nbt.compound(TAG)?;
    let value = |name: &str| value_of(sync, table.field(block, name)?);
    // The sides are the lowest six bits.
    let sides = |name: &str| Some(value(name)?.int()? as u8 & 0x3F);
    Some(Placed {
        look: value("renderState").and_then(|tag| table.look(block, tag)),
        joined: sides("connections").unwrap_or(0),
        blocked: sides("blockedConnections").unwrap_or(0),
        paint: value("paintingColor")
            .and_then(NbtTag::int)
            .filter(|&color| color != -1)
            .map(|color| color as u32 & 0xFF_FFFF),
        pictures: pictures(table, block, &value),
        covered: side_pictures::cover_field()
            .and_then(value)
            .and_then(NbtTag::compound)
            .map_or(0, covered),
        frame: value("frameMaterial")
            .and_then(NbtTag::string)
            .map(|name| name.to_str().into_owned())
            .filter(|name| !name.is_empty() && name != NO_MATERIAL),
    })
}

fn pictures<'a>(
    table: &Table,
    block: &str,
    value: &dyn Fn(&str) -> Option<&'a NbtTag>,
) -> Vec<side_pictures::Picture> {
    let outputs = side_pictures::outputs().iter().filter_map(|output| {
        let side = value(&output.side).and_then(side_of)?;
        let auto = value(&output.auto).and_then(number_of) == Some(1);
        Some(output.pictures(side, auto))
    });
    let mut pictures: Vec<_> = outputs.flatten().collect();
    if let Some(covers) = side_pictures::cover_field().and_then(value) {
        let pipe = table.field(block, "connections").is_some();
        let covers = covers.compound();
        pictures.extend(covers.map_or(Vec::new(), |field| side_pictures::covers(field, pipe)));
    }
    pictures
}

/// A side by its number, or by its name as a block entity's data has it.
pub fn side_of(value: &NbtTag) -> Option<Direction> {
    if let Some(name) = value.string() {
        let name = name.to_str().to_lowercase();
        let mut sides = Direction::VALUES.into_iter();
        return sides.find(|side| side.name() == name);
    }
    let number = usize::try_from(number_of(value)?).ok()?;
    Direction::VALUES.get(number).copied()
}

fn number_of(value: &NbtTag) -> Option<i32> {
    value.int().or_else(|| value.byte().map(i32::from))
}

/// The sides of the covers in that field.
fn covered(field: &NbtCompound) -> u8 {
    let entries = field.list("l").and_then(|list| list.compounds());
    let sides = entries.into_iter().flatten().filter_map(|entry| {
        let side = entry.compound("d")?.compound("uid")?.int("side")?;
        (0..6).contains(&side).then_some(1 << side)
    });
    sides.fold(0, |all, side: u8| all | side)
}

/// Whether the pack has pipes, whose boxes are in their block entities.
pub fn any_pipes() -> bool {
    !TABLE.raw.pipes.is_empty()
}

/// The pipe that a block or its item is.
pub fn pipe(block: &str) -> Option<&'static Pipe> {
    TABLE.raw.pipes.get(block)
}

pub(super) fn pipe_shape(pipe: &Pipe) -> Option<&'static pipes::Shape> {
    TABLE.raw.pipe_shapes.get(pipe.shape)
}

/// Every picture a tool shows on a pipe.
pub fn pipe_icons() -> HashSet<&'static str> {
    let pipes = TABLE.raw.pipes.values();
    let icons = pipes.flat_map(|pipe| [&pipe.joined_icon, &pipe.free_icon]);
    icons.map(String::as_str).collect()
}

pub fn is_tool(item: &str, kind: &str) -> bool {
    let kinds = TABLE.raw.tools.get(item);
    kinds.is_some_and(|kinds| kinds.iter().any(|own| own == kind))
}

/// Whether `item` goes on a side of a block.
pub fn is_cover(item: &str) -> bool {
    TABLE.raw.cover_items.contains(item)
}

/// The data of the cover on that side of `block`.
fn cover_on<'a>(block: &str, nbt: &'a NbtCompound, side: Direction) -> Option<&'a NbtCompound> {
    let field = TABLE.field(block, side_pictures::cover_field()?)?;
    let covers = value_of(nbt.compound(TAG)?, field)?.compound()?;
    let entries = covers.list("l")?.compounds()?.iter();
    let mut covers = entries.filter_map(|entry| entry.compound("d"));
    covers.find(|own| {
        let uid = own.compound("uid");
        uid.and_then(|uid| uid.int("side")) == Some(side as i32)
    })
}

/// The name of the cover on that side of `block`.
pub fn cover(block: &str, nbt: &NbtCompound, side: Direction) -> Option<String> {
    let own = cover_on(block, nbt, side)?.compound("uid")?;
    Some(own.string("id")?.to_str().into_owned())
}

/// Which of `names` the field numbered `field` of that cover has; their count
/// if it has none.
pub fn cover_choice(
    block: &str,
    nbt: &NbtCompound,
    side: Direction,
    field: usize,
    names: &[String],
) -> Option<usize> {
    let payload = cover_on(block, nbt, side)?.compound("payload")?;
    Some(choice(payload.compound("d")?, field, names))
}

/// The same of the field `name` of the block itself.
pub fn own_choice(block: &str, nbt: &NbtCompound, name: &str, names: &[String]) -> Option<usize> {
    let field = TABLE.field(block, name)?;
    Some(choice(nbt.compound(TAG)?, field, names))
}

/// A field's value is a name in a block entity's data, and a number in a
/// message.
fn choice(fields: &NbtCompound, field: usize, names: &[String]) -> usize {
    let value = value_of(fields, field);
    let found = value.and_then(|value| match value.string() {
        Some(name) => names.iter().position(|own| *own == name.to_str()),
        None => usize::try_from(number_of(value)?).ok(),
    });
    found.unwrap_or(names.len()).min(names.len())
}

/// A number, or a side, in the field `name` of `block`'s block entity.
pub fn number(block: &str, nbt: &NbtCompound, name: &str) -> Option<i32> {
    let value = value_of(nbt.compound(TAG)?, TABLE.field(block, name)?)?;
    match value.string() {
        Some(_) => side_of(value).map(|side| side as i32),
        None => number_of(value),
    }
}

/// Why the recipe logic in `field` of a GregTech machine does nothing, as JSON
/// texts; `None` if there is no reason.
pub fn waits(block: &str, nbt: &NbtCompound, field: &str) -> Option<Vec<String>> {
    TABLE.waits(block, nbt, field)
}

/// Whether LDLib sends `block`'s field `name`.
pub fn has_field(block: &str, name: &str) -> bool {
    TABLE.field(block, name).is_some()
}

/// What the data of `block`'s block entity says of its field `name`.
pub fn field<'a>(block: &str, nbt: &'a NbtCompound, name: &str) -> Option<&'a NbtTag> {
    value_of(nbt.compound(TAG)?, TABLE.field(block, name)?)
}

/// A yes or no: a byte in a block entity's data, a number in a message.
pub fn is_on(value: &NbtTag) -> bool {
    number_of(value).is_some_and(|on| on != 0)
}

/// The bits set in a Java `BitSet`'s bytes.
fn bits(bytes: &[u8]) -> impl Iterator<Item = usize> + '_ {
    (0..bytes.len() * 8).filter(|bit| bytes[bit / 8] & 1 << (bit % 8) != 0)
}

/// The value of the field numbered `field`.
fn value_of(sync: &NbtCompound, field: usize) -> Option<&NbtTag> {
    let set = sync.byte_array("c")?;
    let place = bits(set).position(|bit| bit == field)?;
    sync.list("l")?.compounds()?.get(place)?.get("d")
}

/// Fields that changed, with their numbers.
#[derive(Debug)]
pub struct Changes {
    pub pos: BlockPos,
    /// The type of the block entity.
    pub kind: Option<BlockEntityKind>,
    fields: Vec<(usize, NbtTag)>,
}

/// The event for a `custom_payload`, if it is LDLib's with changed fields.
pub fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    let mut data = Reader::new(payload);
    if data.utf(MAX_TEXT).ok()? != CHANNEL || data.u8().ok()? != FIELDS {
        return None;
    }
    let changes = changes(&mut data, &TABLE.raw.payloads);
    Some(changes.map(|changes| NetworkEvent::SyncedFields(Box::new(changes))))
}

fn changes(data: &mut Reader, kinds: &HashMap<u8, String>) -> Result<Changes, String> {
    let text = |error: pomme_protocol::codec::DecodeError| error.to_string();
    let (x, y, z) = data.block_pos().map_err(text)?;
    let pos = BlockPos { x, y, z };
    let kind = data.utf(MAX_TEXT).map_err(text)?.parse().ok();
    let length = data.varint().map_err(text)? as usize;
    let set = data.bytes(length).map_err(text)?.to_vec();
    let mut fields = Vec::new();
    for field in bits(&set) {
        // What follows a value nobody can read can't be found either; the
        // fields a look needs come first.
        let Some(value) = value(data, kinds, 0) else {
            tracing::debug!("{pos:?}: synced field {field} can't be read");
            break;
        };
        if let Some(value) = value {
            fields.push((field, value));
        }
    }
    Ok(Changes { pos, kind, fields })
}

/// One value: `None` if it can't be read, `Some(None)` for nothing.
fn value(data: &mut Reader, kinds: &HashMap<u8, String>, depth: u32) -> Option<Option<NbtTag>> {
    let (package, kind) = kinds.get(&data.u8().ok()?)?.rsplit_once('.')?;
    let tag = match kind {
        "PrimitiveTypedPayload$NullPayload" => return Some(None),
        "PrimitiveTypedPayload$BooleanPayload" | "PrimitiveTypedPayload$BytePayload" => {
            NbtTag::Int(i32::from(data.i8().ok()?))
        }
        "PrimitiveTypedPayload$ShortPayload" => NbtTag::Int(i32::from(data.i16().ok()?)),
        "PrimitiveTypedPayload$CharPayload" => NbtTag::Int(i32::from(data.u16().ok()?)),
        "PrimitiveTypedPayload$IntPayload" | "EnumValuePayload" | "MachineRenderStatePayload" => {
            NbtTag::Int(data.var_i32().ok()?)
        }
        "PrimitiveTypedPayload$LongPayload" => NbtTag::Long(data.varlong().ok()? as i64),
        "PrimitiveTypedPayload$FloatPayload" => NbtTag::Float(data.f32().ok()?),
        "PrimitiveTypedPayload$DoublePayload" => NbtTag::Double(data.f64().ok()?),
        "StringPayload" | "MaterialPayload" => NbtTag::String(data.utf(MAX_STRING).ok()?.into()),
        "BlockPosPayload" => NbtTag::Long(data.i64().ok()?),
        "UUIDPayload" => {
            data.bytes(16).ok()?;
            return Some(None);
        }
        "FriendlyBufPayload" => {
            let length = data.varint().ok()?;
            data.bytes(length as usize).ok()?;
            return Some(None);
        }
        "ArrayPayload" => {
            if depth >= MAX_DEPTH {
                return None;
            }
            for _ in 0..data.varint().ok()? {
                value(data, kinds, depth + 1)?;
            }
            return Some(None);
        }
        "ItemStackPayload" => {
            if data.bool().ok()? {
                data.varint().ok()?;
                data.i8().ok()?;
                named_nbt(data)?;
            }
            return Some(None);
        }
        // LDLib's own names the fluid, Forge's numbers it.
        "FluidStackPayload" => {
            data.utf(MAX_STRING).ok()?;
            if !package.starts_with("com.lowdragmc") {
                data.varint().ok()?;
            }
            data.varlong().ok()?;
            named_nbt(data)?;
            return Some(None);
        }
        "NbtTagPayload" => {
            let whole = data.bool().ok()?;
            let compound = named_nbt(data)??;
            if whole {
                NbtTag::Compound(compound)
            } else {
                return Some(compound.get("d").cloned());
            }
        }
        _ => return None,
    };
    Some(Some(tag))
}

/// A compound as 1.20.1 writes it, with a name; `Some(None)` for none.
/// 1.20.1's NBT with a name at its root; `Some(None)` for an empty one.
pub(crate) fn named_nbt(data: &mut Reader) -> Option<Option<NbtCompound>> {
    let start = data.pos();
    let kind = data.u8().ok()?;
    if kind == 0 {
        return Some(None);
    }
    let name = data.u16().ok()?;
    data.bytes(usize::from(name)).ok()?;
    data.skip_nbt_payload(kind, 0).ok()?;
    let nbt = simdnbt::owned::read(&mut std::io::Cursor::new(data.since(start))).ok()?;
    match nbt {
        simdnbt::owned::Nbt::Some(nbt) => Some(Some(nbt.as_compound())),
        simdnbt::owned::Nbt::None => Some(None),
    }
}

/// Takes `changes` in, and says whether the block must be drawn again. Like
/// the game, drops those of a block that isn't there.
pub fn take(
    chunks: &mut ChunkStore,
    states: BlockStateTable,
    registries: &RegistryHolder,
    changes: &Changes,
) -> bool {
    let at = changes.pos;
    let state = chunks.get_block_state(at.x, at.y, at.z);
    let block = states.block_state_data(state).id();
    if !is_synced(block) {
        return false;
    }
    // One just placed tells of itself before the server sends its data.
    let known = chunks.block_entities.get(&at);
    if let Some(kind) = changes.kind
        && known.is_none_or(|known| known.kind != kind)
    {
        let entity = StoredBlockEntity::loaded(kind, NbtCompound::new(), registries);
        chunks.block_entities.insert(at, entity);
    }
    let entity = chunks.block_entities.get_mut(&at);
    entity.is_some_and(|entity| apply(block, &mut entity.nbt, changes))
}

/// Writes `changes` into the data of `block`'s block entity, and says whether
/// the block looks different now.
fn apply(block: &str, nbt: &mut NbtCompound, changes: &Changes) -> bool {
    let before = placed(block, nbt);
    merge(nbt, changes);
    placed(block, nbt) != before
}

/// `new` over `old`. What has fields of its own only sends those that changed,
/// and so does a cover in one of them.
fn merged(old: &NbtTag, new: &NbtTag, depth: u32) -> NbtTag {
    let (Some(was), Some(now)) = (old.compound(), new.compound()) else {
        return new.clone();
    };
    if depth >= MAX_DEPTH {
        return new.clone();
    }
    let entries = |of: &NbtCompound| -> Option<Vec<(usize, NbtCompound)>> {
        let values = of.list("l")?.compounds()?.iter().cloned();
        Some(bits(of.byte_array("c")?).zip(values).collect())
    };
    if let (Some(mut fields), Some(changed)) = (entries(was), entries(now)) {
        for (bit, mut value) in changed {
            let Some((_, own)) = fields.iter_mut().find(|(old, _)| *old == bit) else {
                fields.push((bit, value));
                continue;
            };
            if let (Some(old), Some(new)) = (own.get("d"), value.get("d")) {
                let whole = merged(old, new, depth + 1);
                value.remove("d");
                value.insert("d", whole);
            }
            *own = value;
        }
        return NbtTag::Compound(managed(fields));
    }
    // Another cover shares nothing with the one before.
    let same = was.get("uid").is_some() && was.get("uid") == now.get("uid");
    if let (true, Some(old), Some(new)) = (same, was.get("payload"), now.get("payload")) {
        let whole = merged_payload(old, new, depth + 1);
        let mut result = now.clone();
        result.remove("payload");
        result.insert("payload", whole);
        return NbtTag::Compound(result);
    }
    new.clone()
}

fn merged_payload(old: &NbtTag, new: &NbtTag, depth: u32) -> NbtTag {
    let inner = |tag: &NbtTag| tag.compound()?.get("d").cloned();
    let (Some(was), Some(now), Some(whole)) = (inner(old), inner(new), new.compound()) else {
        return new.clone();
    };
    let mut result = whole.clone();
    result.remove("d");
    result.insert("d", merged(&was, &now, depth));
    NbtTag::Compound(result)
}

/// Fields by their numbers as LDLib saves them: a bit for each, and a list.
fn managed(mut fields: Vec<(usize, NbtCompound)>) -> NbtCompound {
    fields.sort_by_key(|(field, _)| *field);
    let bytes = fields.last().map_or(0, |(last, _)| last / 8 + 1);
    let mut set = vec![0u8; bytes];
    for (field, _) in &fields {
        set[field / 8] |= 1 << (field % 8);
    }
    let values = fields.into_iter().map(|(_, value)| value).collect();
    let mut whole = NbtCompound::new();
    whole.insert("c", NbtTag::ByteArray(set));
    whole.insert("l", NbtTag::List(NbtList::Compound(values)));
    whole
}

fn merge(nbt: &mut NbtCompound, changes: &Changes) {
    let sync = nbt.compound(TAG);
    let mut fields: Vec<(usize, NbtTag)> = sync
        .and_then(|sync| {
            let values = sync.list("l")?.compounds()?;
            let values = values.iter().map(|value| value.get("d").cloned());
            let set = bits(sync.byte_array("c")?).zip(values);
            Some(set.filter_map(|(bit, value)| Some((bit, value?))).collect())
        })
        .unwrap_or_default();
    for (field, new) in &changes.fields {
        match fields.iter_mut().find(|(old, _)| old == field) {
            Some((_, old)) => *old = merged(old, new, 0),
            None => fields.push((*field, new.clone())),
        }
    }
    let fields = fields.into_iter().map(|(field, value)| {
        let mut entry = NbtCompound::new();
        entry.insert("d", value);
        (field, entry)
    });
    let sync = managed(fields.collect());
    nbt.remove(TAG);
    nbt.insert(TAG, NbtTag::Compound(sync));
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE_JSON: &str = r#"{
        "fields": [["progress", "paintingColor", "renderState"], ["connections", "blockedConnections"]],
        "blocks": {"a:machine": 0, "a:pipe": 1},
        "payloads": {"1": "a.PrimitiveTypedPayload$IntPayload", "2": "a.MachineRenderStatePayload",
            "3": "a.ArrayPayload", "4": "a.UnknownPayload", "5": "a.NbtTagPayload",
            "6": "com.lowdragmc.FluidStackPayload", "7": "com.gregtechceu.FluidStackPayload"},
        "looks": [{"active": "false", "formed": "false"}, {"active": "true", "formed": "false"}],
        "first_looks": {"a:machine": 0}
    }"#;

    #[test]
    fn a_machine_says_why_it_waits() {
        let table = Table::new(
            serde_json::from_str(
                r#"{"fields": [["a", "logic"], ["status", "waitingReason", "failureReasons"]],
                "blocks": {"a:m": 0}, "inside": {"a:m": {"logic": 1}}}"#,
            )
            .unwrap(),
        );
        let waits = |own: &str| {
            let text = format!("{{{TAG}:{{c:[B;2b],l:[{{d:{own}}}]}}}}");
            let nbt = crate::ui::snbt::read(&text).unwrap();
            table.waits("a:m", &nbt, "logic")
        };
        let why = Some(vec!["why".to_owned()]);
        assert_eq!(waits("{c:[B;3b],l:[{d:'waiting'},{d:'why'}]}"), why);
        // Nothing, which has no value, and a list with nothing in it.
        assert_eq!(waits("{c:[B;7b],l:[{d:'idle'},{t:0b},{d:[]}]}"), None);
        let failed = "{c:[B;5b],l:[{d:'idle'},{d:[{t:15b,p:'why'}]}]}";
        assert_eq!(waits(failed), why);
        let works = "{c:[B;5b],l:[{d:'working'},{d:[{t:15b,p:'why'}]}]}";
        assert_eq!(waits(works), Some(Vec::new()));
    }

    fn table() -> Table {
        Table::new(serde_json::from_str(TABLE_JSON).unwrap())
    }

    /// A message with the bits `set` and the values `values`.
    fn message(set: &[u8], values: &[u8]) -> Vec<u8> {
        let mut bytes = ((-8i64) << 38 | (10 << 12) | (-60i64 & 0xFFF))
            .to_be_bytes()
            .to_vec();
        bytes.extend([1, b'x', set.len() as u8]);
        bytes.extend(set);
        bytes.extend(values);
        bytes
    }

    fn read(table: &Table, bytes: &[u8]) -> Result<Changes, String> {
        changes(&mut Reader::new(bytes), &table.raw.payloads)
    }

    #[test]
    fn a_message_changes_only_the_fields_it_has() {
        let table = table();
        let mut nbt = NbtCompound::new();
        let first = read(&table, &message(&[0b110], &[1, 0xD6, 0xE8, 0x48, 2, 0])).unwrap();
        assert_eq!((first.pos.x, first.pos.y, first.pos.z), (-8, -60, 10));
        merge(&mut nbt, &first);
        let working = read(&table, &message(&[0b100], &[2, 1])).unwrap();
        merge(&mut nbt, &working);
        let placed = placed_by(&table, "a:machine", &nbt).unwrap();
        assert_eq!(placed.paint, Some(0x12_3456));
        assert_eq!(placed.look.unwrap().get("active"), Some("true"));
    }

    #[test]
    fn values_before_the_look_are_passed_over() {
        let table = table();
        // `{d: 5b}` with an empty name, as a packed value; water, 1000, no tag.
        let nbt = [5, 0, 10, 0, 0, 1, 0, 1, b'd', 5, 0, 2, 1];
        let named = [6, 1, b'w', 0xE8, 7, 0, 2, 1];
        let numbered = [7, 1, b'f', 3, 0xE8, 7, 0, 2, 1];
        for values in [&nbt[..], &named, &numbered] {
            let changes = read(&table, &message(&[0b101], values)).unwrap();
            assert_eq!(changes.fields.last(), Some(&(2, NbtTag::Int(1))));
        }
        // Not painted is -1, in five bytes.
        let bare = [1, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F];
        let changes = read(&table, &message(&[0b10], &bare)).unwrap();
        assert_eq!(changes.fields, [(1, NbtTag::Int(-1))]);
    }

    #[test]
    fn a_look_is_read_from_its_names() {
        let table = table();
        let mut properties = NbtCompound::new();
        properties.insert("active", "true");
        properties.insert("unheard", "of");
        let mut look = NbtCompound::new();
        look.insert("Properties", properties);
        let look = table.look("a:machine", &NbtTag::Compound(look)).unwrap();
        assert_eq!(look.get("active"), Some("true"));
        assert_eq!(look.get("formed"), Some("false"));
        assert_eq!(look.get("unheard"), None);
        assert!(table.look("a:machine", &NbtTag::Int(-1)).is_none());
        assert!(table.look("a:machine", &NbtTag::Int(99)).is_none());
    }

    #[test]
    fn bad_messages_are_errors_or_end_early() {
        let table = table();
        // A set longer than the message.
        assert!(read(&table, &message(&[], &[])[..10]).is_err());
        let mut long = message(&[], &[]);
        *long.last_mut().unwrap() = 0x7F;
        assert!(read(&table, &long).is_err());
        // An unknown kind, and lists in lists without end.
        assert!(
            read(&table, &message(&[1], &[4, 0]))
                .unwrap()
                .fields
                .is_empty()
        );
        let deep = [3, 1].repeat(100_000);
        assert!(
            read(&table, &message(&[1], &deep))
                .unwrap()
                .fields
                .is_empty()
        );
        // A list that claims to be huge.
        let huge = [3, 0xFF, 0xFF, 0xFF, 0xFF, 7];
        assert!(
            read(&table, &message(&[1], &huge))
                .unwrap()
                .fields
                .is_empty()
        );
    }

    #[test]
    fn a_choice_is_a_name_or_a_number() {
        let read = |text: &str| crate::ui::snbt::read(text).unwrap();
        let names = ["MACHINE", "COVER_UP"].map(str::to_owned);
        let of = |text: &str| choice(&read(text), 1, &names);
        assert_eq!(of("{c:[B;2b],l:[{d:'COVER_UP'}]}"), 1);
        assert_eq!(of("{c:[B;3b],l:[{d:9},{d:0}]}"), 0);
        // None, one that isn't known, and a number that is too high.
        assert_eq!(of("{c:[B;2b],l:[{t:0b}]}"), 2);
        assert_eq!(of("{c:[B;2b],l:[{d:'else'}]}"), 2);
        assert_eq!(of("{c:[B;2b],l:[{d:77}]}"), 2);
    }

    #[test]
    fn a_change_of_one_cover_keeps_the_others() {
        let read = |text: &str| NbtTag::Compound(crate::ui::snbt::read(text).unwrap());
        let old = read(
            "{c:[B;3b],l:[{t:11,d:{uid:{id:'a'},payload:{d:{c:[B;3b],l:[{d:1},{d:2}]}}}},{d:'up'}]}",
        );
        let new = read("{c:[B;1b],l:[{t:11,d:{uid:{id:'a'},payload:{d:{c:[B;2b],l:[{d:5}]}}}}]}");
        let whole = merged(&old, &new, 0);
        let fields = whole.compound().unwrap().list("l").unwrap();
        let [cover, other] = fields.compounds().unwrap() else {
            panic!("not two");
        };
        assert_eq!(other.string("d").unwrap().to_str(), "up");
        let own = cover.compound("d").unwrap().compound("payload").unwrap();
        let own = own.compound("d").unwrap().list("l").unwrap();
        let own: Vec<_> = own
            .compounds()
            .unwrap()
            .iter()
            .map(|own| own.int("d"))
            .collect();
        assert_eq!(own, [Some(1), Some(5)]);
        // One that was taken off leaves its place empty.
        let gone = merged(&whole, &read("{c:[B;1b],l:[{t:0b}]}"), 0);
        let fields = gone.compound().unwrap().list("l").unwrap();
        assert!(fields.compounds().unwrap()[0].get("d").is_none());
    }

    #[test]
    fn a_pipe_draws_its_arms_and_covers_blocked_ones() {
        let part = |when, x: f32| {
            let quad = BakedQuad {
                positions: [[x; 3]; 4],
                uvs: [[0.0; 2]; 4],
                texture: super::super::model::TextureId::intern("test"),
                cullface: None,
                tint: Tint::None,
                tint_index: None,
                shade_light: 1.0,
                shade_face: None,
                emission: 0,
                ambient_occlusion: true,
            };
            (when, vec![quad])
        };
        let states = States {
            block: String::new(),
            parts: vec![
                part(When::Always, 0.0),
                part(When::Joined(Direction::North), 1.0),
                part(When::Joined(Direction::Up), 2.0),
                part(When::Blocked(Direction::North), 3.0),
                part(When::Blocked(Direction::Up), 4.0),
            ],
        };
        let shown = |placed: Option<Placed>| -> Vec<f32> {
            let quads = states.quads(placed.as_ref());
            quads.iter().map(|quad| quad.positions[0][0]).collect()
        };
        assert_eq!(shown(None), [0.0, 1.0]);
        // One in the world that said nothing yet has no ends.
        assert_eq!(shown(Some(Placed::default())), [0.0]);
        let north = 1 << Direction::North as u8;
        let up = 1 << Direction::Up as u8;
        let placed = Placed {
            joined: up,
            blocked: north | up,
            ..Placed::default()
        };
        assert_eq!(shown(Some(placed)), [0.0, 2.0, 4.0]);
    }
}
