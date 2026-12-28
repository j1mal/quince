//! Items that mods and old versions show on their blocks: `shown_items` in
//! `modded/compat/<mod>.json` says for which block entities, which items, and
//! the steps that lead from the block's corner to an item, as the renderer of
//! that block entity takes them.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::{Mat4, Vec3};
use pomme_item::ItemStackData;
use pomme_item::components::{Damage, EnchantmentGlintOverride};
use pomme_item::defaults::ItemKindExt;
use pomme_registry::Registry;
use pomme_registry::builtin::{BlockEntityKind, ItemKind};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

use super::block::PropMap;
use crate::position::BlockPos;
use crate::recipe::ItemTags;
use crate::util::JavaRandom;

/// More slots than any block shows.
const MAX_SLOTS: usize = 64;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    entities: Vec<String>,
    /// The properties the block must have.
    #[serde(default)]
    when: HashMap<String, String>,
    /// An item it always shows.
    item: Option<String>,
    #[serde(default)]
    glint: bool,
    /// Or where the entity keeps its own: a list of stacks with their slots.
    items: Option<String>,
    /// Lit as the block above it.
    #[serde(default)]
    light_above: bool,
    steps: Vec<Step>,
    /// For an item that looks like a block.
    solid: Option<Solid>,
    /// By a number of the entity's; the first that is right counts.
    #[serde(default)]
    cases: Vec<Case>,
    /// Each item smokes while the block is lit.
    smoke: Option<Smoke>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Smoke {
    /// So many at once.
    pub puffs: usize,
    /// How far over the block's floor.
    pub up: f64,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Solid {
    /// The item tag of those that lie flat all the same.
    unless: Option<String>,
    steps: Vec<Step>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    tag: String,
    is: i64,
    /// The item isn't drawn as one without them.
    #[serde(default)]
    steps: Option<Vec<Step>>,
}

/// One change of the pose. Angles are in degrees, about the axis as given.
#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Move([f32; 3]),
    /// By the item's slot.
    MoveBySlot(Vec<[f32; 3]>),
    Scale(f32),
    TurnX(f32),
    TurnY(f32),
    TurnZ(f32),
    /// So much for each slot before the item's.
    TurnYBySlot(f32),
    /// By the item, or a `#tag` it has.
    TurnZByItem {
        of: Vec<(String, f32)>,
        other: f32,
    },
    /// To the south for a block that faces south, and with it from there.
    Face(String),
    /// While the block has this property.
    TurnYIf {
        property: String,
        is: String,
        by: f32,
    },
    /// Degrees each tick, about the upright.
    Spin(f64),
    /// The same, also between ticks.
    SpinSmoothly(f64),
    /// Up and down: how far, and the ticks its sine's angle is divided by.
    Bob([f32; 2]),
    /// More of the item the more there are in the stack, each this much
    /// higher and up to `spread` to the side.
    Pile {
        rise: f32,
        spread: f32,
        /// One by itself lies in the middle.
        #[serde(default)]
        one_centred: bool,
    },
    /// On the items of the slots before it, each this much higher and turned
    /// from the last by chance.
    Heap(f32),
}

struct Rules {
    all: Vec<Rule>,
    of_entity: HashMap<BlockEntityKind, Vec<usize>>,
}

impl Rules {
    fn new(all: Vec<Rule>) -> Self {
        let mut of_entity: HashMap<_, Vec<usize>> = HashMap::new();
        for (at, rule) in all.iter().enumerate() {
            for entity in &rule.entities {
                if let Ok(kind) = entity.parse() {
                    of_entity.entry(kind).or_default().push(at);
                }
            }
        }
        Self { all, of_entity }
    }

    fn of(&self, kind: BlockEntityKind) -> impl Iterator<Item = &Rule> {
        let rules = self.of_entity.get(&kind).into_iter().flatten();
        rules.map(|at| &self.all[*at])
    }
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let rules = crate::ui::pack_tooltips::sections::<Vec<Rule>>("shown_items");
    Rules::new(rules.flatten().collect())
});

/// One item that a block entity shows.
#[derive(Clone)]
pub struct Shown {
    rule: &'static Rule,
    slot: usize,
    /// What its copies are scattered by.
    seed: i64,
    pub stack: ItemStackData,
}

/// The number of the item in 1.20.1 and its damage.
fn seed(stack: &ItemStackData) -> i64 {
    let pack = pomme_modpack::active();
    let id = pack.and_then(|pack| pack.registries.id_of("item", stack.kind.to_str()));
    let damage = stack.component::<Damage>().map_or(0, |it| it.amount);
    i64::from(id.unwrap_or(0)) + i64::from(damage)
}

/// What an item's place depends on.
pub struct Around<'a> {
    pub properties: &'a PropMap,
    pub nbt: &'a NbtCompound,
    pub time: i64,
    pub partial_tick: f32,
    pub pos: BlockPos,
    pub tags: &'a ItemTags,
    /// Whether the item looks like a block.
    pub solid: bool,
}

/// What a block entity of `kind` with this data shows; nothing for most.
pub fn held(kind: BlockEntityKind, nbt: &NbtCompound) -> Vec<Shown> {
    RULES.of(kind).flat_map(|rule| rule.held(nbt)).collect()
}

/// The entity of the block `name`, if it has the block's name and may show
/// items.
pub fn entity_of(name: &str) -> Option<BlockEntityKind> {
    let kind = name.parse().ok()?;
    RULES.of_entity.contains_key(&kind).then_some(kind)
}

impl Rule {
    fn held(&'static self, nbt: &NbtCompound) -> Vec<Shown> {
        let shown = |slot, stack| Shown {
            rule: self,
            slot,
            seed: seed(&stack),
            stack,
        };
        let always = self.item.as_ref().and_then(|item| {
            let stack = ItemStackData::new(item.parse::<ItemKind>().ok()?, 1);
            Some(match self.glint {
                true => stack.with(&EnchantmentGlintOverride { glint: true }),
                false => stack,
            })
        });
        let kept = self.items.as_ref().and_then(|path| list(nbt, path));
        let kept = kept.into_iter().flatten().take(MAX_SLOTS).enumerate();
        let kept = kept.filter_map(|(at, tag)| {
            // A byte in the game's own lists, an int in Forge's.
            let slot = tag.int("Slot").or(tag.byte("Slot").map(i32::from));
            let slot = slot.map_or(Some(at), |slot| usize::try_from(slot).ok())?;
            let stack = crate::net::old_items::of_tag(tag);
            Some(shown(slot, stack.as_present()?.clone()))
        });
        always
            .map(|stack| shown(0, stack))
            .into_iter()
            .chain(kept)
            .collect()
    }
}

fn list<'a>(nbt: &'a NbtCompound, path: &str) -> Option<&'a [NbtCompound]> {
    let mut nbt = nbt;
    let (parents, name) = path.rsplit_once('.').unwrap_or(("", path));
    for parent in parents.split('.').filter(|parent| !parent.is_empty()) {
        nbt = nbt.compound(parent)?;
    }
    match nbt.get(name)? {
        NbtTag::List(NbtList::Compound(list)) => Some(list),
        _ => None,
    }
}

impl Shown {
    pub fn light_above(&self) -> bool {
        self.rule.light_above
    }

    /// Whether a block with these properties shows it.
    pub fn is_on(&self, properties: &PropMap) -> bool {
        let mut when = self.rule.when.iter();
        when.all(|(name, value)| properties.get(name) == Some(value))
    }

    /// Each copy's pose from the block's corner.
    pub fn poses(&self, around: &Around) -> Vec<Mat4> {
        let property = |name: &str| around.properties.get(name);
        let Some(steps) = self.steps(around) else {
            return Vec::new();
        };
        let copies = self.copies(steps);
        let mut random = JavaRandom::new(self.seed);
        let copies = 0..copies;
        let many = copies.end > 1;
        copies
            .map(|copy| {
                let steps = steps.iter().map(|step| {
                    let place = Place {
                        copy,
                        many,
                        random: &mut random,
                    };
                    self.step(step, property, around, place)
                });
                steps.fold(Mat4::IDENTITY, |pose, step| pose * step)
            })
            .collect()
    }

    fn steps(&self, around: &Around) -> Option<&'static [Step]> {
        let is = |case: &&Case| {
            let value = match around.nbt.get(&case.tag) {
                Some(NbtTag::Byte(value)) => i64::from(*value),
                Some(NbtTag::Int(value)) => i64::from(*value),
                _ => 0,
            };
            value == case.is
        };
        if let Some(case) = self.rule.cases.iter().find(is) {
            return case.steps.as_deref();
        }
        let solid = |solid: &&Solid| {
            let flat = solid.unless.as_ref();
            around.solid && !flat.is_some_and(|tag| self.is_tagged(around.tags, tag))
        };
        Some(match self.rule.solid.as_ref().filter(solid) {
            Some(solid) => &solid.steps,
            None => &self.rule.steps,
        })
    }

    /// The smoke it gives off on a block with these properties.
    pub fn smoke(&self, properties: &PropMap) -> Option<&'static Smoke> {
        let lit = properties.get("lit") == Some("true");
        self.rule.smoke.as_ref().filter(|_| lit)
    }

    fn is_tagged(&self, tags: &ItemTags, tag: &str) -> bool {
        let tag = tags.get(tag);
        tag.is_some_and(|tag| tag.contains(&self.stack.kind.to_u32()))
    }

    /// `getModelCount`, as Farmer's Delight counts.
    fn copies(&self, steps: &[Step]) -> usize {
        let piled = steps.iter().any(|step| matches!(step, Step::Pile { .. }));
        if !piled || self.stack.count <= 1 {
            return 1;
        }
        let full = self.stack.kind.max_stack_size().max(1) as f32;
        let more = (self.stack.count as f32 / full * 4.0).ceil();
        1 + more.clamp(0.0, 4.0) as usize
    }

    fn step<'a>(
        &self,
        step: &Step,
        property: impl Fn(&str) -> Option<&'a str>,
        around: &Around,
        place: Place,
    ) -> Mat4 {
        let turn_y = |by: f32| Mat4::from_rotation_y(by.to_radians());
        let time = around.time as f64;
        match step {
            Step::Move(by) => Mat4::from_translation((*by).into()),
            Step::MoveBySlot(by) => {
                let by = by.get(self.slot).copied().unwrap_or_default();
                Mat4::from_translation(by.into())
            }
            Step::Scale(by) => Mat4::from_scale(Vec3::splat(*by)),
            Step::TurnX(by) => Mat4::from_rotation_x(by.to_radians()),
            Step::TurnY(by) => turn_y(*by),
            Step::TurnZ(by) => Mat4::from_rotation_z(by.to_radians()),
            Step::TurnYBySlot(by) => turn_y((by * self.slot as f32) % 360.0),
            Step::TurnZByItem { of, other } => {
                let is = |name: &str| match name.strip_prefix('#') {
                    Some(tag) => self.is_tagged(around.tags, tag),
                    None => name.parse() == Ok(self.stack.kind),
                };
                let of = of.iter().find(|(name, _)| is(name));
                Mat4::from_rotation_z(of.map_or(*other, |(_, by)| *by).to_radians())
            }
            Step::Face(name) => turn_y(-y_rot(property(name))),
            Step::Spin(by) => turn_y(((time * by) % 360.0) as f32),
            Step::SpinSmoothly(by) => {
                let time = time + f64::from(around.partial_tick);
                turn_y(((time * by) % 360.0) as f32)
            }
            Step::TurnYIf {
                property: of,
                is,
                by,
            } => match property(of) == Some(is) {
                true => turn_y(*by),
                false => Mat4::IDENTITY,
            },
            Step::Heap(rise) => {
                let mut random = JavaRandom::new(as_long(around.pos));
                let each = (0..=self.slot.min(MAX_SLOTS)).map(|_| {
                    let turn = random.next_int(360) as f32;
                    Mat4::from_rotation_z(turn.to_radians())
                        * Mat4::from_translation(Vec3::Z * *rise)
                });
                each.fold(Mat4::IDENTITY, |pose, step| pose * step)
            }
            Step::Bob([far, ticks]) => {
                let up = (time / f64::from(*ticks)).sin() as f32 * far;
                Mat4::from_translation(Vec3::Y * up)
            }
            Step::Pile {
                rise,
                spread,
                one_centred,
            } => {
                let mut aside = || match *one_centred && !place.many {
                    true => 0.0,
                    false => (place.random.next_float() * 2.0 - 1.0) * spread,
                };
                let (x, z) = (aside(), aside());
                Mat4::from_translation(Vec3::new(x, rise * (place.copy + 1) as f32, z))
            }
        }
    }
}

/// `BlockPos.asLong`.
fn as_long(at: BlockPos) -> i64 {
    let side = |at: i32| i64::from(at) & 0x3FF_FFFF;
    side(at.x) << 38 | side(at.z) << 12 | i64::from(at.y) & 0xFFF
}

/// Which copy of an item it is.
struct Place<'a> {
    copy: usize,
    many: bool,
    random: &'a mut JavaRandom,
}

/// `Direction.toYRot`; south's for anything that isn't level.
pub fn y_rot(facing: Option<&str>) -> f32 {
    match facing {
        Some("west") => 90.0,
        Some("north") => 180.0,
        Some("east") => 270.0,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule of `entity`, from whatever file has it.
    fn rule(entity: &str) -> &'static Rule {
        #[derive(serde::Deserialize)]
        struct File {
            #[serde(default)]
            shown_items: Vec<Rule>,
        }
        let files = crate::compat::FILES.iter();
        let mut rules = files.flat_map(|(id, json)| {
            let file: File = serde_json::from_str(json).unwrap_or_else(|e| panic!("{id}: {e}"));
            file.shown_items
        });
        let has = |rule: &Rule| rule.entities.iter().any(|name| name == entity);
        Box::leak(Box::new(rules.find(has).unwrap()))
    }

    fn shown(entity: &str, slot: usize, stack: ItemStackData) -> Shown {
        Shown {
            rule: rule(entity),
            slot,
            seed: 0,
            stack,
        }
    }

    fn poses(shown: &Shown, facing: &'static str, nbt: &NbtCompound, solid: bool) -> Vec<Mat4> {
        let around = Around {
            properties: &PropMap::from_pairs(vec![("facing", facing)]),
            nbt,
            time: 0,
            partial_tick: 0.0,
            pos: BlockPos::new(0, 0, 0),
            tags: &ItemTags::default(),
            solid,
        };
        shown.poses(&around)
    }

    fn middle(pose: &Mat4) -> Vec3 {
        pose.transform_point3(Vec3::ZERO)
    }

    fn apple(count: i32) -> ItemStackData {
        ItemStackData::new(ItemKind::Apple, count)
    }

    #[test]
    fn a_portstone_has_its_stone_on_the_side_it_faces() {
        let shown = shown("waystones:portstone", 0, apple(1));
        let at = |facing| {
            let pose = poses(&shown, facing, &NbtCompound::new(), false)[0];
            middle(&pose) - Vec3::new(0.5, 1.0, 0.5)
        };
        assert!(at("south").z > 0.1);
        assert!(at("north").z < -0.1);
        assert!(at("east").x > 0.1);
        assert!(at("west").x < -0.1);
    }

    #[test]
    fn a_campfires_items_lie_on_its_corners() {
        let at = |slot, facing| {
            let shown = shown("minecraft:campfire", slot, apple(1));
            let pose = poses(&shown, facing, &NbtCompound::new(), false)[0];
            // Flat on its back.
            assert!(pose.transform_vector3(Vec3::Z).normalize().y < -0.99);
            middle(&pose)
        };
        let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-4;
        let first = at(0, "south");
        assert!(
            near(first, Vec3::new(0.1875, 0.449_218_75, 0.1875)),
            "{first}"
        );
        let second = at(1, "south");
        assert!(
            near(second, Vec3::new(0.8125, 0.449_218_75, 0.1875)),
            "{second}"
        );
        // Turned by one side, the next slot is where the first was.
        assert!(near(at(0, "west"), second));
    }

    #[test]
    fn a_stoves_items_lie_in_two_rows() {
        let at = |slot| {
            let shown = shown("farmersdelight:stove", slot, apple(1));
            middle(&poses(&shown, "north", &NbtCompound::new(), false)[0])
        };
        assert!(shown("farmersdelight:stove", 0, apple(1)).light_above());
        assert!((at(1) - at(4)).length() > 0.39);
        assert!((at(0) - at(2)).length() > 0.59);
        assert!((0..6).all(|slot| (at(slot).y - 1.02).abs() < 1e-4));
    }

    #[test]
    fn a_skillet_shows_more_the_fuller_it_is() {
        let count = |count| {
            let shown = shown("farmersdelight:skillet", 0, apple(count));
            let poses = poses(&shown, "north", &NbtCompound::new(), false);
            for (at, pose) in poses.iter().enumerate() {
                let up = 0.1 + 0.03 * (at + 1) as f32;
                assert!((middle(pose).y - up).abs() < 1e-4);
            }
            poses.len()
        };
        assert_eq!([1, 2, 16, 17, 64, 9999].map(count), [1, 2, 2, 3, 5, 5]);
    }

    #[test]
    fn a_cutting_board_holds_flat_solid_and_carved_items() {
        let shown = shown("farmersdelight:cutting_board", 0, apple(1));
        let none = NbtCompound::new();
        let flat = poses(&shown, "north", &none, false)[0];
        assert!((middle(&flat) - Vec3::new(0.5, 0.11, 0.5)).length() < 1e-4);
        assert!(flat.transform_vector3(Vec3::Z).normalize().y.abs() > 0.99);
        let solid = poses(&shown, "north", &none, true)[0];
        assert!((middle(&solid) - Vec3::new(0.5, 0.3, 0.5)).length() < 1e-4);
        assert!(solid.transform_vector3(Vec3::Y).normalize().y > 0.99);
        let carved = NbtCompound::from_values(vec![("IsItemCarved".into(), NbtTag::Byte(1))]);
        let carved = poses(&shown, "north", &carved, false)[0];
        assert!((middle(&carved) - Vec3::new(0.5, 0.23, 0.5)).length() < 1e-4);
        assert!(carved.transform_vector3(Vec3::Y).normalize().y < -0.99);
    }

    #[test]
    fn a_pedestal_shows_a_sword_upright_and_no_crystal() {
        let shown = shown("supplementaries:pedestal", 0, apple(1));
        let of = |kind| {
            let tag = NbtCompound::from_values(vec![("Type".into(), NbtTag::Int(kind))]);
            poses(&shown, "north", &tag, false)
        };
        let up = |pose: &Mat4, along: Vec3| pose.transform_vector3(along).normalize().y;
        assert!(up(&of(0)[0], Vec3::Y) > 0.99);
        // The corner with the blade's end, as a frame shows the picture.
        let blade = Vec3::new(-1.0, 1.0, 0.0);
        assert!(up(&of(2)[0], blade) < -0.99);
        assert!(up(&of(3)[0], blade) > 0.99);
        assert!(of(4).is_empty());
    }

    #[test]
    fn a_shelfs_item_stands_at_its_back() {
        let shown = shown("supplementaries:item_shelf", 0, apple(1));
        let at = |solid| middle(&poses(&shown, "south", &NbtCompound::new(), solid)[0]);
        assert!((at(false) - Vec3::new(0.5, 0.5, 0.093_75)).length() < 1e-4);
        assert!((at(true) - Vec3::new(0.5, 0.375, 0.093_75)).length() < 1e-4);
    }

    #[test]
    fn a_jars_cookies_are_piled_up() {
        let at = |slot| {
            let shown = shown("supplementaries:jar", slot, apple(1));
            middle(&poses(&shown, "north", &NbtCompound::new(), false)[0])
        };
        for slot in 0..12 {
            let up = 0.0625 * (slot + 1) as f32;
            assert!((at(slot) - Vec3::new(0.5, up, 0.5)).length() < 1e-3);
        }
    }

    #[test]
    fn slots_are_read_from_either_kind_of_list() {
        let stack = |slot: NbtTag, id: &str| {
            NbtCompound::from_values(vec![
                ("Slot".into(), slot),
                ("id".into(), NbtTag::String(id.into())),
                ("Count".into(), NbtTag::Byte(1)),
            ])
        };
        let list = vec![
            stack(NbtTag::Byte(3), "minecraft:apple"),
            stack(NbtTag::Int(1), "minecraft:beef"),
            stack(NbtTag::Int(-1), "minecraft:beef"),
            stack(NbtTag::Int(2), "no:such"),
        ];
        let items = NbtCompound::from_values(vec![(
            "Items".into(),
            NbtTag::List(NbtList::Compound(list)),
        )]);
        let slots = |held: Vec<Shown>| held.iter().map(|it| it.slot).collect::<Vec<_>>();
        assert_eq!(slots(rule("minecraft:campfire").held(&items)), [3, 1]);
        let inner = NbtCompound::from_values(vec![("Inventory".into(), items.into())]);
        assert_eq!(slots(rule("farmersdelight:stove").held(&inner)), [3, 1]);
        assert!(
            rule("farmersdelight:stove")
                .held(&NbtCompound::new())
                .is_empty()
        );
    }
}
