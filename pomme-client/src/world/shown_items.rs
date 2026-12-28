//! Items that mods show on their blocks: `shown_items` in
//! `modded/compat/<mod>.json` says which blocks, which item, and the steps
//! that lead from the block's corner to the item, as the mod's own renderer
//! takes them.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::{Mat4, Vec3};
use pomme_item::ItemStackData;
use pomme_item::components::EnchantmentGlintOverride;
use pomme_registry::builtin::ItemKind;

use super::block::BlockStateData;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    blocks: Vec<String>,
    /// The properties a block must have.
    #[serde(default)]
    when: HashMap<String, String>,
    item: String,
    #[serde(default)]
    glint: bool,
    steps: Vec<Step>,
}

/// One change of the pose. Angles are in degrees, about the axis as given.
#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Step {
    Move([f32; 3]),
    Scale(f32),
    TurnX(f32),
    /// To the south for a block that faces south, and with it from there.
    Face(String),
    /// Degrees each tick, about the upright.
    Spin(f64),
    /// Up and down: how far, and the ticks its sine's angle is divided by.
    Bob([f32; 2]),
}

/// An item to show, with the pose from its block's corner.
pub struct Shown<'a> {
    pub stack: &'a ItemStackData,
    pub pose: Mat4,
}

struct Known {
    rule: Rule,
    stack: ItemStackData,
}

struct Rules {
    all: Vec<Known>,
    of_block: HashMap<String, Vec<usize>>,
}

impl Rules {
    /// A rule whose item doesn't exist is left out.
    fn new(rules: Vec<Rule>) -> Self {
        let mut of_block: HashMap<String, Vec<usize>> = HashMap::new();
        let mut all = Vec::new();
        for rule in rules {
            let Ok(kind) = rule.item.parse::<ItemKind>() else {
                continue;
            };
            let mut stack = ItemStackData::new(kind, 1);
            if rule.glint {
                stack = stack.with(&EnchantmentGlintOverride { glint: true });
            }
            for block in &rule.blocks {
                of_block.entry(block.clone()).or_default().push(all.len());
            }
            all.push(Known { rule, stack });
        }
        Self { all, of_block }
    }

    fn on(&self, block: &BlockStateData, time: i64) -> impl Iterator<Item = Shown<'_>> {
        let rules = self.of_block.get(block.id()).into_iter().flatten();
        rules.filter_map(move |rule| {
            let Known { rule, stack } = &self.all[*rule];
            let property = |name: &str| block.properties().get(name);
            let mut when = rule.when.iter();
            when.all(|(name, value)| property(name) == Some(value))
                .then(|| Shown {
                    stack,
                    pose: pose(&rule.steps, property, time),
                })
        })
    }
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let rules = crate::ui::pack_tooltips::section("shown_items");
    Rules::new(rules.unwrap_or_default())
});

/// What `block` shows at the world's `time`.
pub fn on(block: &BlockStateData, time: i64) -> impl Iterator<Item = Shown<'static>> {
    RULES.on(block, time)
}

/// Whether the block `name` ever shows an item.
pub fn shows(name: &str) -> bool {
    RULES.of_block.contains_key(name)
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

fn pose<'a>(steps: &[Step], property: impl Fn(&str) -> Option<&'a str>, time: i64) -> Mat4 {
    let steps = steps.iter().map(|step| match step {
        Step::Move(by) => Mat4::from_translation((*by).into()),
        Step::Scale(by) => Mat4::from_scale(Vec3::splat(*by)),
        Step::TurnX(by) => Mat4::from_rotation_x(by.to_radians()),
        Step::Face(name) => Mat4::from_rotation_y(-y_rot(property(name)).to_radians()),
        Step::Spin(by) => {
            let angle = (time as f64 * by) % 360.0;
            Mat4::from_rotation_y((angle as f32).to_radians())
        }
        Step::Bob([far, ticks]) => {
            let up = (time as f64 / f64::from(*ticks)).sin() as f32 * far;
            Mat4::from_translation(Vec3::Y * up)
        }
    });
    steps.fold(Mat4::IDENTITY, |pose, step| pose * step)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every file's rules, whatever mods are there.
    fn every_rule() -> Vec<Rule> {
        #[derive(serde::Deserialize)]
        struct File {
            #[serde(default)]
            shown_items: Vec<Rule>,
        }
        let files = crate::compat::FILES.iter();
        files
            .flat_map(|(id, json)| {
                let file: File = serde_json::from_str(json).unwrap_or_else(|e| panic!("{id}: {e}"));
                file.shown_items
            })
            .collect()
    }

    #[test]
    fn a_portstone_has_its_stone_on_the_side_it_faces() {
        let rules = every_rule();
        let has = |rule: &&Rule| rule.blocks.iter().any(|b| b == "waystones:portstone");
        let rule = rules.iter().find(has).unwrap();
        let at = |facing: &'static str| {
            let pose = pose(&rule.steps, |_| Some(facing), 0);
            pose.transform_point3(Vec3::ZERO) - Vec3::new(0.5, 1.0, 0.5)
        };
        assert!(at("south").z > 0.1);
        assert!(at("north").z < -0.1);
        assert!(at("east").x > 0.1);
        assert!(at("west").x < -0.1);
    }

    #[test]
    fn a_sharestones_stone_turns_and_bobs() {
        let steps = [Step::Bob([0.025, 8.0]), Step::Spin(-0.5)];
        let at = |time| pose(&steps, |_| None, time);
        assert_eq!(at(0), Mat4::IDENTITY);
        assert!((at(180).transform_vector3(Vec3::X) - Vec3::Z).length() < 1e-4);
        let up = at(720).transform_point3(Vec3::ZERO).y;
        assert!((up - 0.025 * 90.0_f32.sin()).abs() < 1e-6);
    }

    #[test]
    fn an_item_that_is_not_there_is_not_shown() {
        let rule = |item: &str| Rule {
            blocks: vec!["a:b".into()],
            when: HashMap::new(),
            item: item.into(),
            glint: true,
            steps: Vec::new(),
        };
        let rules = Rules::new(vec![rule("no:such"), rule("minecraft:apple")]);
        assert_eq!(rules.all.len(), 1);
        assert_eq!(rules.of_block["a:b"], [0]);
    }
}
