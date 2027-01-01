//! What the player looks at, in the corner of the screen, for a pack that
//! has Jade: its name, the tool it takes, what is in it, and its mod. Laid
//! out as Jade 11 does with the pack's settings, which hide its box.

use glam::DVec3;
use pomme_block::BlockState;
use pomme_item::ItemStackData;
use pomme_registry::builtin::{EntityKind, ItemKind};
use simdnbt::owned::NbtCompound;

use super::common::{self, FONT_SIZE, WHITE};
use super::pack_tooltips;
use super::text::TextSpan;
use crate::attribute::{AttributeKind, AttributeMap};
use crate::entity::EntityStore;
use crate::entity::non_living::NonLivingStore;
use crate::entity::recorded::Recording;
use crate::lang;
use crate::net::jade::{Data, Subject};
use crate::player::interaction::HitResult;
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId};
use crate::tool::stack_tool;
use crate::world::block::FluidKind;
use crate::world::block::block_registry::BlockRegistry;
use crate::world::chunk::ChunkStore;

const GRAY: [f32; 4] = [0.667, 0.667, 0.667, 1.0];
const RED: [f32; 4] = [1.0, 0.333, 0.333, 1.0];
const GREEN: [f32; 4] = [0.333, 1.0, 0.333, 1.0];
const BLUE: [f32; 4] = [0.333, 0.333, 1.0, 1.0];
/// `BiomeSpecialEffects`' usual water.
const WATER: [f32; 4] = [0.247, 0.463, 0.894, 1.0];
const ARROW: [f32; 4] = [0.545, 0.545, 0.545, 1.0];
/// The box's inner corner.
const EDGE: f32 = 5.0;
/// Where lines start beside an icon.
const BESIDE_ICON: f32 = 26.0;
const LINE: f32 = 10.0;
const ITEMS_LINE: f32 = 18.0;
/// Ticks between questions to the server; Jade waits a quarter second.
const ASK_EVERY: u64 = 5;
/// Kinds of item up to which each has a line with its name.
const NAMED_ITEMS: usize = 5;
const ITEMS_IN_LINE: usize = 9;
/// Items shown without the key for more.
const MAX_ITEMS: usize = 9;
/// Health and armour past this are numbers.
const MAX_POINTS: f32 = 40.0;
const TIERS: [&str; 5] = ["wooden", "stone", "iron", "diamond", "netherite"];
/// Jade's own list of what it leaves out, as the mod ships it.
const HIDDEN: [&str; 6] = [
    "barrier",
    "area_effect_cloud",
    "firework_rocket",
    "interaction",
    "text_display",
    "lightning_bolt",
];

/// The mod this stands in for.
pub fn in_pack() -> bool {
    pomme_modpack::active().is_some_and(|pack| pack.has_mod("jade"))
}

/// The last answer, and when the last question was.
#[derive(Default)]
pub struct Jade {
    data: Option<Data>,
    asked: Option<(Subject, u64)>,
    /// The block last asked about.
    block: Option<&'static str>,
}

/// The world as the player sees it.
pub struct Look<'a> {
    pub chunks: &'a ChunkStore,
    pub blocks: &'a BlockRegistry,
    pub entities: &'a EntityStore,
    pub others: &'a NonLivingStore,
    pub eye: DVec3,
    pub creative: bool,
    pub held: Option<&'a ItemStackData>,
}

enum Icon {
    Item(ItemStackData),
    /// With what it is tinted.
    Texture(&'static str, [f32; 4]),
}

enum Part {
    Text(Vec<TextSpan>),
    /// Three quarters of an item's size; whether the held one will do.
    Tool(ItemStackData, Option<bool>),
    /// Half an item's size.
    SmallItem(ItemStackData),
    Item(ItemStackData),
    /// An item's place without one.
    Gap,
    Points(f32, f32, Points),
    /// How far along, of one.
    Arrow(f32),
}

#[derive(Clone, Copy)]
enum Points {
    Health,
    Armor,
}

struct Line {
    parts: Vec<Part>,
    height: f32,
}

impl Line {
    fn text(spans: Vec<TextSpan>) -> Self {
        Self {
            parts: vec![Part::Text(spans)],
            height: LINE,
        }
    }
}

struct Tooltip {
    icon: Option<Icon>,
    lines: Vec<Line>,
}

fn span(text: impl Into<String>, color: [f32; 4]) -> TextSpan {
    TextSpan::new(text.into(), color)
}

/// `key` in the player's language, `value` in the place of its `%s`.
fn labelled(key: &str, value: impl Into<String>, color: [f32; 4]) -> Line {
    let format = lang::translate(key).unwrap_or("%s");
    let (before, after) = format
        .split_once("%s")
        .or_else(|| format.split_once("%d"))
        .unwrap_or((format, ""));
    Line::text(vec![
        span(before, GRAY),
        span(value, color),
        span(after, GRAY),
    ])
}

fn translated(key: &str) -> String {
    lang::translate(key).unwrap_or(key).to_owned()
}

/// `namespace` and the rest of `id`.
fn split(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("minecraft", id))
}

fn type_name(kind: &str, id: &str) -> Option<&'static str> {
    let (namespace, path) = split(id);
    lang::translate(&format!("{kind}.{namespace}.{path}"))
}

fn mod_line(id: &str) -> Line {
    let mut name = span(pack_tooltips::mod_name(split(id).0), BLUE);
    name.italic = true;
    Line::text(vec![name])
}

impl Jade {
    pub fn hear(&mut self, data: Data) {
        self.data = Some(data);
    }

    /// Whether to ask the server about `target` now; `block` is its name, if
    /// it is one.
    pub fn asks(&mut self, target: &HitResult, block: Option<&'static str>, tick: u64) -> bool {
        let subject = Subject::of(target);
        if self.block != block {
            self.block = block;
            self.data = None;
        }
        let waits = self
            .asked
            .is_some_and(|(last, at)| last == subject && tick < at + ASK_EVERY && tick >= at);
        if !waits {
            self.asked = Some((subject, tick));
        }
        !waits
    }

    /// Shows `target`, or a fluid in front of it, or in front of nothing up
    /// to `reach`.
    pub fn build(
        &self,
        elements: &mut Vec<MenuElement>,
        gs: f32,
        target: Option<&HitResult>,
        look: &Look<'_>,
        fluid: Option<BlockState>,
        width: &dyn Fn(&[TextSpan], f32) -> f32,
    ) {
        let data = target.and_then(|target| {
            let data = self.data.as_ref()?;
            (data.subject == Subject::of(target)).then_some(&data.tag)
        });
        let tooltip = match (fluid, target) {
            (Some(state), _) => fluid_tooltip(look, state),
            (None, Some(HitResult::Block(hit))) => {
                let at = hit.block_pos;
                let state = look.chunks.get_block_state(at.x, at.y, at.z);
                let mut tooltip = block_tooltip(look, state, data);
                // What such a frame is picked as.
                let entity = look.chunks.block_entities.get(&at);
                let framed = entity.and_then(|entity| entity.framed.as_deref());
                if let (Some(tooltip), Some(framed)) = (&mut tooltip, framed) {
                    tooltip.icon = Some(Icon::Item(framed.stack.clone()));
                }
                tooltip
            }
            (None, Some(HitResult::Entity(hit))) => entity_tooltip(look, hit.entity_id, data),
            (None, None) => None,
        };
        if let Some(tooltip) = tooltip {
            Pen {
                elements,
                gs,
                width,
            }
            .draw(tooltip);
        }
    }
}

/// The first fluid from the eye towards `dir`, unless the eye is in one.
pub fn fluid_ahead(look: &Look<'_>, dir: DVec3, distance: f64) -> Option<BlockState> {
    const STEP: f64 = 0.05;
    let at = |distance: f64| {
        let point = look.eye + dir * distance;
        let [x, y, z] = point.floor().as_ivec3().to_array();
        let state = look.chunks.get_block_state(x, y, z);
        let fluid = look.blocks.block_state_data(state).fluid();
        let above = look.chunks.get_block_state(x, y + 1, z);
        let above = look.blocks.block_state_data(above).fluid();
        let height = match fluid.kind {
            FluidKind::Empty => 0.0,
            kind if above.kind == kind => 1.0,
            _ => f64::from(fluid.amount) / 9.0,
        };
        (point.y - point.y.floor() < height).then_some(state)
    };
    if at(0.0).is_some() {
        return None;
    }
    let steps = (distance.clamp(0.0, 16.0) / STEP) as u32;
    (1..=steps).find_map(|step| at(f64::from(step) * STEP))
}

fn fluid_tooltip(look: &Look<'_>, state: BlockState) -> Option<Tooltip> {
    let block = look.blocks.block_state_data(state);
    // A block standing in water isn't the water.
    let (id, icon) = match block.fluid().kind {
        // TODO: the biome's own water.
        FluidKind::Water => ("water", Icon::Texture("minecraft:block/water_still", WATER)),
        FluidKind::Lava => ("lava", Icon::Texture("minecraft:block/lava_still", WHITE)),
        _ => return block_tooltip(look, state, None),
    };
    Some(Tooltip {
        icon: Some(icon),
        lines: vec![
            Line::text(vec![span(type_name("block", id)?, WHITE)]),
            mod_line(id),
        ],
    })
}

fn block_tooltip(
    look: &Look<'_>,
    state: BlockState,
    data: Option<&NbtCompound>,
) -> Option<Tooltip> {
    let block = look.blocks.block_state_data(state);
    let id = block.id();
    if block.is_air() || HIDDEN.contains(&id) {
        return None;
    }
    let extra = pack_tooltips::block(id);
    let item = extra.and_then(|block| block.item.as_deref()).unwrap_or(id);
    let item = item.parse::<ItemKind>().ok();
    let name = type_name("block", id)
        .map(str::to_owned)
        .or_else(|| item.map(lang::item_display_name))
        .unwrap_or_else(|| lang::title_case_snake(split(id).1));
    let mut title = Line::text(vec![span(name, WHITE)]);
    title.parts.extend(tools(look, state));
    let mut lines = vec![title];
    let property = |name: &str| block.properties().get(name);
    if let Some(max) = extra.and_then(|block| block.crop).filter(|max| *max > 0) {
        let age: u32 = property("age")
            .and_then(|age| age.parse().ok())
            .unwrap_or(0);
        lines.push(if age < max {
            let grown = format!("{:.0}%", age as f32 / max as f32 * 100.0);
            labelled("tooltip.jade.crop_growth", grown, WHITE)
        } else {
            let mature = translated("tooltip.jade.crop_mature");
            labelled("tooltip.jade.crop_growth", mature, GREEN)
        });
    }
    lines.extend(redstone(id, &property));
    if let Some(honey) = property("honey_level") {
        let color = if honey == "5" { GREEN } else { WHITE };
        lines.push(labelled(
            "jade.beehive.honey",
            format!("{honey} / 5"),
            color,
        ));
        if let Some(bees) = data.and_then(|data| data.byte("Bees")) {
            let full = data.and_then(|data| data.byte("Full")) == Some(1);
            let color = if full { GREEN } else { WHITE };
            lines.push(labelled("jade.beehive.bees", bees.to_string(), color));
        }
    }
    if let Some(data) = data {
        lines.extend(furnace(data));
        lines.extend(contents(data));
    }
    lines.push(mod_line(id));
    Some(Tooltip {
        icon: item.map(|item| Icon::Item(ItemStackData::new(item, 1))),
        lines,
    })
}

fn redstone<'a>(id: &str, property: &dyn Fn(&str) -> Option<&'a str>) -> Option<Line> {
    match id {
        "lever" => Some(if property("powered")? == "true" {
            let on = translated("tooltip.jade.state_on");
            labelled("tooltip.jade.state", on, GREEN)
        } else {
            let off = translated("tooltip.jade.state_off");
            labelled("tooltip.jade.state", off, RED)
        }),
        "repeater" => Some(labelled("tooltip.jade.delay", property("delay")?, WHITE)),
        "comparator" => {
            let mode = match property("mode")? {
                "subtract" => "tooltip.jade.mode_subtractor",
                _ => "tooltip.jade.mode_comparator",
            };
            Some(labelled("tooltip.jade.mode", translated(mode), WHITE))
        }
        _ => Some(labelled("tooltip.jade.power", property("power")?, WHITE)),
    }
}

/// Jade's `HarvestToolProvider`: the least tool of each kind that works, and
/// whether the held one does where the block asks for a tool.
fn tools(look: &Look<'_>, state: BlockState) -> Vec<Part> {
    let block = look.blocks.block(state).block_data();
    if look.creative || block.destroy_time < 0.0 {
        return Vec::new();
    }
    let id = look.blocks.block_state_data(state).id();
    let (tags, protocol) = (look.blocks.tags(), look.blocks.protocol());
    let needed = block.requires_correct_tool_for_drops;
    let works = |stack: &ItemStackData| {
        stack_tool(stack, protocol).is_some_and(|tool| tool.correct_for_drops(id, tags, protocol))
    };
    let suits = |stack: &ItemStackData| {
        let tool = stack_tool(stack, protocol);
        tool.is_some_and(|tool| tool.mining_speed(id, tags) > 1.0) && (!needed || works(stack))
    };
    let mut found = Vec::new();
    for kind in ["pickaxe", "axe", "shovel", "hoe"] {
        let mut tiers = TIERS.iter().filter_map(|tier| {
            let item = format!("{tier}_{kind}").parse::<ItemKind>().ok()?;
            Some(ItemStackData::new(item, 1))
        });
        found.extend(tiers.find(suits));
    }
    let shears = ItemStackData::new(ItemKind::Shears, 1);
    if suits(&shears) {
        found.push(shears);
    }
    let fits = needed.then(|| look.held.is_some_and(works));
    let last = found.len().saturating_sub(1);
    let parts = found.into_iter().enumerate();
    parts
        .map(|(at, tool)| Part::Tool(tool, fits.filter(|_| at == last)))
        .collect()
}

/// A stack as `ItemStack.save` writes it, without its tag.
// TODO: the tag, for enchanted and named items.
fn stack(tag: &NbtCompound) -> Option<ItemStackData> {
    let kind = tag.string("id")?.to_str().parse::<ItemKind>().ok()?;
    let count = tag
        .int("NewCount")
        .or_else(|| tag.byte("Count").map(i32::from))
        .unwrap_or(1);
    (kind != ItemKind::Air && count > 0).then(|| ItemStackData::new(kind, count))
}

fn furnace(data: &NbtCompound) -> Option<Line> {
    let list = data.list("furnace")?.compounds()?;
    let mut items = list.iter().take(3).map(stack);
    let mut next = || items.next().flatten().map_or(Part::Gap, Part::Item);
    let (input, fuel) = (next(), next());
    let total = data.int("total").filter(|total| *total > 0);
    let progress = data.int("progress").unwrap_or(0) as f32;
    let done = total.map_or(0.0, |total| progress / total as f32);
    Some(Line {
        parts: vec![input, fuel, Part::Arrow(done.clamp(0.0, 1.0)), next()],
        height: ITEMS_LINE,
    })
}

fn contents(data: &NbtCompound) -> Vec<Line> {
    let note = |key: &str| vec![Line::text(vec![span(translated(key), GRAY)])];
    if data.byte("Loot") == Some(1) {
        return note("jade.not_generated");
    }
    if data.byte("Locked") == Some(1) {
        return note("jade.locked");
    }
    let groups = data
        .list("JadeItemStorage")
        .and_then(|list| list.compounds());
    let items: Vec<_> = groups
        .into_iter()
        .flatten()
        .filter_map(|group| group.list("Views")?.compounds())
        .flatten()
        .filter_map(stack)
        .take(MAX_ITEMS)
        .collect();
    if items.len() < NAMED_ITEMS {
        let named = items.into_iter().map(|item| {
            let name = common::item_display_name(&item);
            let text = span(format!("{}× {name}", item.count), GRAY);
            Line {
                parts: vec![Part::SmallItem(item), Part::Text(vec![text])],
                height: LINE,
            }
        });
        return named.collect();
    }
    let lines = items.chunks(ITEMS_IN_LINE).map(|line| Line {
        parts: line.iter().cloned().map(Part::Item).collect(),
        height: ITEMS_LINE,
    });
    lines.collect()
}

/// What is known of a mob, a vanilla one or a mod's.
struct Mob<'a> {
    health: f32,
    max_health: f32,
    attributes: &'a AttributeMap,
}

fn entity_tooltip(look: &Look<'_>, id: i32, data: Option<&NbtCompound>) -> Option<Tooltip> {
    let (type_id, custom_name, mob) = if let Some(living) = look.entities.living.get(&id) {
        let kind = living.entity_type;
        let mob = (kind != EntityKind::ArmorStand).then_some(Mob {
            health: living.health,
            max_health: living.max_health,
            attributes: &living.attributes,
        });
        (kind.to_str(), living.custom_name_spans.clone(), mob)
    } else {
        let other = look.others.get(id)?;
        let recording = other.recording;
        let type_id = recording.map_or(other.kind.to_str(), Recording::name);
        let mob = recording.filter(|recording| recording.living).map(|_| {
            let max = other.attributes.value(AttributeKind::MaxHealth);
            let own = pack_tooltips::entity(type_id).max_health;
            let max_health = max.map_or(own, |max| max as f32);
            Mob {
                health: other.health.unwrap_or(max_health),
                max_health,
                attributes: &other.attributes,
            }
        });
        (type_id, other.custom_name.clone(), mob)
    };
    if HIDDEN.contains(&type_id.strip_prefix("minecraft:").unwrap_or(type_id)) {
        return None;
    }
    let living = look.entities.living.get(&id);
    let profession = living
        .filter(|living| living.entity_type == EntityKind::Villager)
        .map(|living| format!("{:?}", living.villager_profession).to_lowercase());
    let player = living.and_then(|living| living.profile_name.clone());
    let name = match custom_name {
        Some(name) if !name.is_empty() => name,
        _ => {
            let job = profession.as_deref().filter(|job| *job != "none");
            let job = job.and_then(|job| type_name("entity", &format!("villager.{job}")));
            let name = job.or_else(|| type_name("entity", type_id));
            let name = player
                .or_else(|| name.map(str::to_owned))
                .unwrap_or_else(|| lang::title_case_snake(split(type_id).1));
            vec![span(name, WHITE)]
        }
    };
    let mut lines = vec![Line::text(name)];
    if let Some(mob) = mob {
        lines.extend(mob_lines(type_id, &mob));
    }
    if let Some(job) = profession {
        let job = translated(&format!("entity.minecraft.villager.{job}"));
        lines.push(Line::text(vec![span(job, GRAY)]));
    }
    if let Some(data) = data {
        lines.extend(entity_data(data));
        lines.extend(contents(data));
    }
    lines.push(mod_line(type_id));
    Some(Tooltip { icon: None, lines })
}

fn mob_lines(type_id: &str, mob: &Mob<'_>) -> Vec<Line> {
    let armor = mob.attributes.value(AttributeKind::Armor);
    let own = pack_tooltips::entity(type_id).armor;
    let armor = armor.map_or(own, |armor| armor as f32);
    let mut lines = vec![points(mob.health, mob.max_health, Points::Health)];
    if armor >= 1.0 {
        lines.push(points(armor.floor(), 20.0, Points::Armor));
    }
    lines
}

fn points(value: f32, max: f32, kind: Points) -> Line {
    let mut parts = vec![Part::Points(value, max, kind)];
    if max.max(value) > MAX_POINTS {
        let text = match kind {
            Points::Health => format!("{:.0}/{:.0}", value.ceil(), max.ceil()),
            Points::Armor => format!("{value:.0}"),
        };
        parts.push(Part::Text(vec![span(text, GRAY)]));
    }
    // Ten to a row.
    let rows = match max.max(value) > MAX_POINTS {
        true => 1.0,
        false => (max.max(value) / 20.0).ceil().max(1.0),
    };
    Line {
        parts,
        height: LINE * rows,
    }
}

fn entity_data(data: &NbtCompound) -> Vec<Line> {
    let mut lines = Vec::new();
    if let Some(owner) = data.string("OwnerName") {
        lines.push(labelled("jade.owner", owner.to_str(), WHITE));
    }
    for (key, label) in [
        ("GrowingTime", "jade.mobgrowth.time"),
        ("BreedingCD", "jade.mobbreeding.time"),
        ("NextEggIn", "jade.nextEgg"),
    ] {
        if let Some(ticks) = data.int(key).filter(|ticks| *ticks != 0) {
            let seconds = ticks.unsigned_abs() / 20;
            lines.push(labelled(label, format!("{seconds}s"), WHITE));
        }
    }
    lines
}

struct Pen<'a> {
    elements: &'a mut Vec<MenuElement>,
    gs: f32,
    width: &'a dyn Fn(&[TextSpan], f32) -> f32,
}

impl Pen<'_> {
    fn part_width(&self, part: &Part) -> f32 {
        match part {
            Part::Text(spans) => (self.width)(spans, FONT_SIZE),
            Part::Tool(..) => 10.0,
            Part::SmallItem(_) => 10.0,
            Part::Item(_) | Part::Gap => 18.0,
            Part::Points(value, max, _) if max.max(*value) > MAX_POINTS => 16.0,
            Part::Points(value, max, _) => (max.max(*value) / 2.0).ceil().min(10.0) * 8.0,
            Part::Arrow(_) => 26.0,
        }
    }

    fn draw(&mut self, tooltip: Tooltip) {
        let left = match tooltip.icon {
            Some(Icon::Item(_)) => BESIDE_ICON,
            Some(Icon::Texture(..)) => BESIDE_ICON - 2.0,
            None => EDGE,
        };
        let line_width = |line: &Line| {
            let tools = line.parts.iter().any(|part| matches!(part, Part::Tool(..)));
            let parts = line.parts.iter().map(|part| self.part_width(part));
            parts.sum::<f32>() + if tools { 5.0 } else { 0.0 }
        };
        let right = left + tooltip.lines.iter().map(line_width).fold(0.0, f32::max);
        match tooltip.icon {
            Some(Icon::Item(stack)) => self.item(6.0, 6.0, 16.0, &stack),
            Some(Icon::Texture(texture, tint)) => {
                let mut picture = pack_tooltips::picture(texture);
                picture.color = tint;
                picture.shadow_color = Some([0.0; 4]);
                self.spans(EDGE, EDGE + 2.0, vec![picture], 2.0);
            }
            None => {}
        }
        let mut y = EDGE;
        for line in tooltip.lines {
            let tools = line.parts.iter();
            let tools = tools.filter(|part| matches!(part, Part::Tool(..))).count();
            let mut x = left;
            let mut tool_x = right - 10.0 * tools as f32;
            for part in line.parts {
                let width = self.part_width(&part);
                if let Part::Tool(..) = part {
                    self.part(tool_x, y, part);
                    tool_x += width;
                } else {
                    self.part(x, y, part);
                    x += width;
                }
            }
            y += line.height;
        }
    }

    fn part(&mut self, x: f32, y: f32, part: Part) {
        match part {
            Part::Text(spans) => self.spans(x, y, spans, 1.0),
            Part::Tool(tool, fits) => {
                self.item(x, y - 2.0, 12.0, &tool);
                if let Some(fits) = fits {
                    let (mark, color) = if fits { ("✔", GREEN) } else { ("✕", RED) };
                    self.spans(x + 7.0, y + 4.0, vec![span(mark, color)], 0.75);
                }
            }
            Part::SmallItem(item) => {
                self.item(x + 1.0, y, 8.0, &ItemStackData::new(item.kind, 1));
            }
            Part::Item(item) => {
                self.item(x + 1.0, y + 1.0, 16.0, &ItemStackData::new(item.kind, 1));
                if item.count > 1 {
                    let count = vec![span(item.count.to_string(), WHITE)];
                    let width = (self.width)(&count, FONT_SIZE) * 0.75;
                    self.spans(x + 17.5 - width, y + 10.5, count, 0.75);
                }
            }
            Part::Gap => {}
            Part::Points(value, max, kind) => self.points(x, y, value, max, kind),
            Part::Arrow(done) => self.arrow(x + 2.0, y, done),
        }
    }

    fn points(&mut self, x: f32, y: f32, value: f32, max: f32, kind: Points) {
        let (empty, half, full) = match kind {
            Points::Health => (
                SpriteId::HeartContainer,
                SpriteId::HeartHalf,
                SpriteId::HeartFull,
            ),
            Points::Armor => (
                SpriteId::ArmorEmpty,
                SpriteId::ArmorHalf,
                SpriteId::ArmorFull,
            ),
        };
        let numbered = max.max(value) > MAX_POINTS;
        let count = if numbered {
            1
        } else {
            (max.max(value) / 2.0).ceil() as u32
        };
        for i in 0..count {
            let (at_x, at_y) = (x + (i % 10) as f32 * 8.0, y + (i / 10) as f32 * LINE);
            let left = value.ceil() - i as f32 * 2.0;
            self.sprite(at_x, at_y, empty);
            if numbered || left >= 2.0 {
                self.sprite(at_x, at_y, full);
            } else if left >= 1.0 {
                self.sprite(at_x, at_y, half);
            }
        }
    }

    /// Jade's `ProgressArrowElement`: its outline fills with white.
    fn arrow(&mut self, x: f32, y: f32, done: f32) {
        const SHAFT: f32 = 14.0;
        const HEAD: f32 = 8.0;
        for (color, to) in [(ARROW, SHAFT + HEAD), (WHITE, (SHAFT + HEAD) * done)] {
            self.rect(x, y + 6.0, to.min(SHAFT), 3.0, color);
            for step in 0..HEAD as u32 {
                let step = step as f32;
                if SHAFT + step < to {
                    let half = 7.5 - step;
                    self.rect(x + SHAFT + step, y + 7.5 - half, 1.0, half * 2.0, color);
                }
            }
        }
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        if w <= 0.0 {
            return;
        }
        let gs = self.gs;
        self.elements.push(MenuElement::Rect {
            x: x * gs,
            y: y * gs,
            w: w * gs,
            h: h * gs,
            corner_radius: 0.0,
            color,
        });
    }

    fn sprite(&mut self, x: f32, y: f32, sprite: SpriteId) {
        let gs = self.gs;
        self.elements.push(MenuElement::Image {
            x: x * gs,
            y: y * gs,
            w: 8.0 * gs,
            h: 8.0 * gs,
            sprite,
            tint: WHITE,
        });
    }

    fn item(&mut self, x: f32, y: f32, size: f32, stack: &ItemStackData) {
        let gs = self.gs;
        common::push_item_icon(
            self.elements,
            x * gs,
            y * gs,
            size * gs,
            gs * size / 16.0,
            stack,
        );
    }

    fn spans(&mut self, x: f32, y: f32, spans: Vec<TextSpan>, scale: f32) {
        let gs = self.gs;
        self.elements.push(MenuElement::TextSpans {
            x: x * gs,
            y: y * gs,
            spans,
            scale: FONT_SIZE * scale * gs,
            centered: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, count: i8) -> NbtCompound {
        let mut tag = NbtCompound::new();
        tag.insert("id", simdnbt::owned::NbtTag::String(id.into()));
        tag.insert("Count", simdnbt::owned::NbtTag::Byte(count));
        tag
    }

    fn storage(items: Vec<NbtCompound>) -> NbtCompound {
        use simdnbt::owned::{NbtList, NbtTag};
        let mut group = NbtCompound::new();
        group.insert("Views", NbtTag::List(NbtList::Compound(items)));
        let mut data = NbtCompound::new();
        data.insert(
            "JadeItemStorage",
            NbtTag::List(NbtList::Compound(vec![group])),
        );
        data
    }

    #[test]
    fn few_items_are_named_and_many_are_pictures() {
        let few = storage(vec![item("minecraft:apple", 3), item("minecraft:stick", 1)]);
        assert_eq!(contents(&few).len(), 2);
        let many = storage(vec![item("minecraft:apple", 3); 12]);
        let lines = contents(&many);
        assert_eq!((lines.len(), lines[0].parts.len()), (1, 9));
        let bad = storage(vec![item("gone:item", 3), item("minecraft:apple", -1)]);
        assert!(contents(&bad).is_empty());
    }

    #[test]
    fn the_same_target_is_asked_about_now_and_then() {
        let target = |entity_id| {
            HitResult::Entity(crate::player::interaction::EntityHitResult {
                entity_id,
                location: DVec3::ZERO,
                entity_pos: DVec3::ZERO,
            })
        };
        let mut jade = Jade::default();
        assert!(jade.asks(&target(1), None, 10));
        assert!(!jade.asks(&target(1), None, 11));
        assert!(jade.asks(&target(2), None, 11));
        assert!(jade.asks(&target(2), None, 11 + ASK_EVERY));
    }
}
