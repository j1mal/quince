//! The mobs some recipes are about, such as what one drops. A recording has
//! no more of them than their name in the recipe's text; where they stand and
//! how big they are is in `recipe_mobs` of the mod's file.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use glam::{Mat4, Vec2, Vec3};
use pomme_protocol::registries::{ClientRegistry, RegistryTable};
use pomme_registry::builtin::EntityKind;
use serde::Deserialize;

use crate::entity::villager::VillagerProfession;
use crate::recipe_table::{self, Recipe, RecipeTable, Role};

const EGG: &str = "_spawn_egg";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    /// In the recipe.
    feet: [f32; 2],
    /// Where the pointer is when the mob looks straight ahead.
    looks_from: [f32; 2],
    /// That goes up and down with the feet.
    #[serde(default)]
    looks_with_feet: bool,
    scales: Scales,
    /// How much lower some are, by the type's name.
    #[serde(default)]
    down: HashMap<String, f32>,
    /// The same for the mods' animals.
    #[serde(default)]
    creatures_down: f32,
    #[serde(default)]
    poses: HashMap<String, Pose>,
    /// It is a villager, and its text says of which profession.
    #[serde(default)]
    professions: bool,
    /// All of it turns to the pointer, and it stays tilted by these degrees.
    #[serde(default)]
    turns: Option<f32>,
}

/// By the height of a mob, or by the width of one that is wider than high:
/// the first it is less than counts.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scales {
    tall: Vec<[f32; 2]>,
    tallest: f32,
    wide: Vec<[f32; 2]>,
    widest: f32,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Pose {
    /// Degrees about the axis to the right, then about the one up.
    turn: [f32; 2],
    /// In blocks.
    #[serde(rename = "move")]
    by: [f32; 2],
    scale: f32,
    /// How far over its own body lies: a squid's, measured in a picture.
    body: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            turn: [0.0; 2],
            by: [0.0; 2],
            scale: 1.0,
            body: 0.0,
        }
    }
}

static RULES: LazyLock<HashMap<String, Rule>> = LazyLock::new(|| {
    let files = crate::ui::pack_tooltips::sections::<HashMap<String, Rule>>("recipe_mobs");
    files.flatten().collect()
});

/// The entity types by their name in lower case, in the registry's order.
static NAMES: LazyLock<HashMap<String, Vec<&'static str>>> = LazyLock::new(|| {
    let mut names: HashMap<String, Vec<&str>> = HashMap::new();
    for id in RegistryTable::native().names(ClientRegistry::EntityType) {
        let id = id.strip_prefix("minecraft:").unwrap_or(id);
        let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
        let key = format!("entity.{namespace}.{}", path.replace('/', "."));
        // Without a name of its own, the key itself stands in the recipe.
        let name = crate::lang::translate(&key).unwrap_or(&key).to_lowercase();
        names.entry(name).or_default().push(id);
    }
    names
});

/// The mods' animals. The recordings don't say which are; their file does.
static CREATURES: LazyLock<HashSet<String>> = LazyLock::new(|| {
    #[derive(Default, Deserialize)]
    struct Row {
        #[serde(default)]
        category: String,
    }
    let pack = pomme_modpack::active();
    let rows =
        pack.and_then(|pack| pack.optional_table::<HashMap<String, Row>>("entities/entities"));
    let rows = rows.unwrap_or_default().into_iter();
    rows.filter(|(_, row)| row.category == "creature")
        .map(|(id, _)| id)
        .collect()
});

/// Reads what the first such recipe would wait for.
pub fn prepare() {
    if !RULES.is_empty() {
        LazyLock::force(&CREATURES);
        LazyLock::force(&NAMES);
    }
}

/// The mob of each recipe known by now, by the recipe's place.
#[derive(Default)]
pub(super) struct Mobs {
    found: HashMap<u32, Option<&'static str>>,
}

/// One to draw in the recipe window.
pub struct Mob {
    /// Its type, without `minecraft:`.
    pub id: &'static str,
    pub profession: Option<VillagerProfession>,
    creature: bool,
    rule: &'static Rule,
    /// The recipe's corner and the pointer, in GUI units.
    at: Vec2,
    pointer: Vec2,
}

/// How it stands on the screen.
pub struct Stand {
    pub pose: Mat4,
    pub body_y_rot: f32,
    pub head_y_rot: f32,
    pub head_x_rot: f32,
}

impl Mobs {
    /// The mob of the recipe at `place` of a category, whose corner is `at`.
    pub fn of(
        &mut self,
        table: &RecipeTable,
        place: u32,
        at: [f32; 2],
        pointer: (f32, f32),
    ) -> Option<Mob> {
        let (category, recipe) = table.at(place)?;
        let rule = RULES.get(category)?;
        let found = self.found.entry(place);
        let id = (*found.or_insert_with(|| match rule.professions {
            true => villager(table, recipe),
            false => named(table, place),
        }))?;
        Some(Mob {
            id,
            profession: rule
                .professions
                .then(|| profession(table, recipe))
                .flatten(),
            creature: CREATURES.contains(id),
            rule,
            at: at.into(),
            pointer: pointer.into(),
        })
    }
}

fn title<'t>(table: &'t RecipeTable, recipe: &Recipe) -> Option<&'t str> {
    let texts = &table.drawing(recipe)?.texts;
    Some(texts.first()?.text.trim())
}

/// By its spawn egg, else by its name. Of several with one name, the recipes
/// have them in the registry's order too.
fn named(table: &RecipeTable, place: u32) -> Option<&'static str> {
    let egg = |recipe: &Recipe| {
        let slots = recipe.slots.iter();
        let mut eggs = slots.filter(|slot| slot.role == Role::Catalyst);
        let (stack, _) = eggs.find_map(|slot| table.options(slot).first()?.item())?;
        let id = recipe_table::old_name(stack.kind.to_str());
        let id = id.strip_suffix(EGG)?.to_owned();
        let id = id.strip_prefix("minecraft:").unwrap_or(&id);
        let all = RegistryTable::native().names(ClientRegistry::EntityType);
        let known = all
            .iter()
            .map(|name| name.strip_prefix("minecraft:").unwrap_or(name));
        known.into_iter().find(|name| *name == id)
    };
    let recipe = table.recipe(place)?;
    if let Some(id) = egg(recipe) {
        return Some(id);
    }
    let name = title(table, recipe)?.to_lowercase();
    let same = match NAMES.get(&name) {
        Some(same) => same,
        // `Sheep (White)`.
        None => NAMES.get(name.rsplit_once(" (")?.0)?,
    };
    let category = table.category_at(place)?;
    let before = (0..place).rev();
    let before = before.take_while(|&other| table.category_at(other) == Some(category));
    let twins = before.filter(|&other| {
        let other = table.recipe(other).filter(|other| egg(other).is_none());
        let other = other.and_then(|other| title(table, other));
        other.is_some_and(|other| other.to_lowercase() == name)
    });
    same.get(twins.count()).or(same.last()).copied()
}

fn villager(table: &RecipeTable, recipe: &Recipe) -> Option<&'static str> {
    let trader = crate::lang::translate("entity.minecraft.wandering_trader")?;
    let texts = &table.drawing(recipe)?.texts;
    let is_trader = texts.iter().any(|text| text.text.trim() == trader);
    Some(if is_trader {
        "wandering_trader"
    } else {
        "villager"
    })
}

fn profession(table: &RecipeTable, recipe: &Recipe) -> Option<VillagerProfession> {
    use VillagerProfession::*;
    const KINDS: [(&str, VillagerProfession); 13] = [
        ("armorer", Armorer),
        ("butcher", Butcher),
        ("cartographer", Cartographer),
        ("cleric", Cleric),
        ("farmer", Farmer),
        ("fisherman", Fisherman),
        ("fletcher", Fletcher),
        ("leatherworker", Leatherworker),
        ("librarian", Librarian),
        ("mason", Mason),
        ("shepherd", Shepherd),
        ("toolsmith", Toolsmith),
        ("weaponsmith", Weaponsmith),
    ];
    // TODO: the mods' own professions; those stand there without their clothes.
    let texts = &table.drawing(recipe)?.texts;
    // By its name, or by its id.
    let says = |(kind, _): &(&str, _)| {
        let key = format!("entity.minecraft.villager.{kind}");
        let name = crate::lang::translate(&key);
        let mut texts = texts.iter().map(|text| text.text.trim());
        texts.any(|text| text == *kind || Some(text) == name)
    };
    Some(KINDS.into_iter().find(says)?.1)
}

impl Scales {
    fn of(&self, (width, height): (f32, f32)) -> f32 {
        let (rows, last, side) = match width > height {
            true => (&self.wide, self.widest, width),
            false => (&self.tall, self.tallest, height),
        };
        let row = rows.iter().find(|[less_than, _]| side < *less_than);
        row.map_or(last, |[_, scale]| *scale)
    }
}

impl Mob {
    /// The kind it has in this client, if it isn't a mod's.
    pub fn kind(&self) -> Option<EntityKind> {
        self.id.parse().ok()
    }

    /// One that is drawn mirrored has its normals turned around.
    pub fn lit_from_below(&self) -> bool {
        self.rule.turns.is_none()
    }

    pub fn body_tilt(&self) -> f32 {
        self.rule.poses.get(self.id).map_or(0.0, |pose| pose.body)
    }

    /// `RenderHelper.renderEntity` of Just Enough Resources, for one of that
    /// size on a screen with `gs` pixels to the unit.
    pub fn stand(&self, size: (f32, f32), gs: f32) -> Stand {
        let rule = self.rule;
        let creature = self.creature;
        let down = rule.down.get(self.id).copied();
        let down = down.unwrap_or(if creature { rule.creatures_down } else { 0.0 });
        let feet = self.at + Vec2::from(rule.feet) + Vec2::Y * down;
        let mut from = self.at + Vec2::from(rule.looks_from);
        if rule.looks_with_feet {
            from.y += down;
        }
        let away = (from - self.pointer) / 40.0;
        let pitch = rule.turns.unwrap_or(-away.y.atan() * 20.0);
        let own = rule.poses.get(self.id).copied().unwrap_or_default();
        let scale = rule.scales.of(size) * gs;
        let turned = Mat4::from_rotation_x(own.turn[0].to_radians())
            * Mat4::from_rotation_y(own.turn[1].to_radians());
        let mirrored = if rule.turns.is_some() { 1.0 } else { -1.0 };
        let pose = Mat4::from_translation((feet * gs).extend(0.0))
            * Mat4::from_scale(Vec3::new(mirrored * scale, scale, scale))
            * Mat4::from_translation(Vec2::from(own.by).extend(0.0))
            * turned
            * Mat4::from_scale(Vec3::splat(own.scale))
            * Mat4::from_rotation_z(std::f32::consts::PI)
            * Mat4::from_rotation_x(pitch.to_radians());
        match rule.turns {
            None => Stand {
                pose,
                body_y_rot: 0.0,
                head_y_rot: away.x.atan() * 40.0,
                head_x_rot: pitch,
            },
            Some(_) => Stand {
                pose,
                body_y_rot: -away.x * 20.0,
                head_y_rot: -away.x * 20.0,
                head_x_rot: 0.0,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> HashMap<String, Rule> {
        let files = crate::compat::FILES.iter();
        let mut files = files.filter(|(id, _)| *id == "jeresources");
        let mut file: serde_json::Value = serde_json::from_str(files.next().unwrap().1).unwrap();
        serde_json::from_value(file["recipe_mobs"].take()).unwrap()
    }

    #[test]
    fn they_stand_where_the_mod_has_them() {
        let rule: &Rule = Box::leak(Box::new(rules().remove("jeresources:mob").unwrap()));
        let mob = |id, creature| Mob {
            id,
            creature,
            profession: None,
            rule,
            at: Vec2::new(100.0, 50.0),
            pointer: Vec2::new(138.0, 120.0),
        };
        let stand = mob("zombie", false).stand((0.6, 1.95), 2.0);
        assert_eq!((stand.head_y_rot, stand.head_x_rot), (0.0, 0.0));
        let feet = stand.pose.transform_point3(Vec3::ZERO);
        assert!((feet - Vec3::new(274.0, 310.0, 0.0)).length() < 1e-3);
        // A block up is 32 units of the screen's up, and it faces the viewer.
        let up = stand.pose.transform_point3(Vec3::Y);
        assert!((up - Vec3::new(274.0, 246.0, 0.0)).length() < 1e-3);
        assert!(stand.pose.transform_vector3(Vec3::Z).z > 0.0);
        // An animal stands lower, and then the pointer is above its eyes.
        let cow = mob("a:cow", true).stand((0.9, 1.4), 1.0);
        assert!((cow.pose.transform_point3(Vec3::ZERO).y - 175.0).abs() < 1e-3);
        assert!(cow.head_x_rot < 0.0);
    }

    #[test]
    fn the_scale_goes_by_the_longer_side() {
        let rules = rules();
        let scales = &rules["jeresources:mob"].scales;
        assert_eq!(scales.of((0.4, 0.7)), 50.0);
        assert_eq!(scales.of((0.9, 0.9)), 35.0);
        assert_eq!(scales.of((1.4, 2.7)), 24.0);
        assert_eq!(scales.of((3.0, 5.0)), 10.0);
        assert_eq!(scales.of((1.4, 0.9)), 27.0);
        assert_eq!(scales.of((16.0, 8.0)), 9.0);
        assert_eq!(rules["jeresources:villager"].scales.of((0.6, 1.95)), 36.0);
    }
}
