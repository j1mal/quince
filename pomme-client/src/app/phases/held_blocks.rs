//! Torches and lanterns that players hold as the blocks they are, for a pack
//! with Amendments.
// TODO: Supplementaries' candle holders, and the player in the inventory.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use glam::{DVec3, EulerRot, Mat4, Quat, Vec3};
use pomme_block::BlockState;
use pomme_item::ItemStackData;
use pomme_registry::builtin::EntityKind;
use serde::Deserialize;

use crate::player::inventory::item_resource_name;
use crate::renderer::Renderer;
use crate::renderer::entity_model::PlayerArmPose;
use crate::renderer::pipelines::entity_renderer::{EntityRenderInfo, NO_OVERLAY, PackShadow};
use crate::renderer::pipelines::hand::{HandMaps, HeldBlock, arm_part, one_handed_arm};
use crate::renderer::pipelines::held_item::{
    HandRenderSelection, arm_to_item, first_person_item_matrix,
};
use crate::renderer::pipelines::item_entity::ItemRenderInfo;
use crate::world::block::BlockStateTable;
use crate::world::block::model::DisplayTransform;
use crate::world::block::render_assets::BlockRenderView;

/// `held_blocks` in `modded/compat/<mod>.json`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    /// Torches and lanterns the blocks' own data doesn't tell.
    torches: HashSet<String>,
    lanterns: HashSet<String>,
    /// Mods whose lanterns don't look like one.
    no_lanterns_of: HashSet<String>,
    /// Blocks drawn as another.
    shown_as: HashMap<String, String>,
    lantern_size: f32,
}

static RULE: LazyLock<Option<Rule>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("held_blocks"));

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Torch,
    Lantern,
}

impl Rule {
    /// `BlockScanner`: how a block is held, by its name and whether it
    /// `hangs` as a `LanternBlock` may.
    fn form(&self, name: &str, hangs: bool, has_wall_torch: bool) -> Option<Form> {
        let (space, path) = name.split_once(':').unwrap_or(("minecraft", name));
        let lantern = path.contains("lantern") && hangs && !self.no_lanterns_of.contains(space);
        if lantern || self.lanterns.contains(name) {
            Some(Form::Lantern)
        } else if has_wall_torch || self.torches.contains(name) {
            Some(Form::Torch)
        } else {
            None
        }
    }

    fn held(&self, view: BlockRenderView<'_>, stack: &ItemStackData) -> Option<(Form, BlockState)> {
        let name = item_resource_name(stack.kind);
        let table = view.block_state_table();
        let state = default_state(table, &name)?;
        let properties = table.block_state_data(state).properties();
        let hangs = ["hanging", "waterlogged"]
            .iter()
            .all(|name| properties.get(name).is_some());
        let wall_torch = crate::player::pick::has_wall_torch(&name);
        let form = self.form(&name, hangs, wall_torch)?;
        let shown = self
            .shown_as
            .get(&*name)
            .and_then(|other| default_state(table, other));
        Some((form, shown.unwrap_or(state)))
    }
}

/// `Block.defaultBlockState` of a torch or lantern, standing.
// TODO: the way a copper lantern's `axis` goes.
fn default_state(table: BlockStateTable, name: &str) -> Option<BlockState> {
    let first = table.first_state_of(name)?;
    let off = ["hanging", "waterlogged", "powered", "attached"].into_iter();
    Some(off.fold(first, |state, property| {
        table
            .with_property(state, property, "false")
            .unwrap_or(state)
    }))
}

/// Raises the arms of the players among `entities` that hold something so.
pub fn raise_arms(view: BlockRenderView<'_>, entities: &mut [EntityRenderInfo]) {
    let Some(rule) = RULE.as_ref() else { return };
    for info in entities {
        if info.entity_kind != EntityKind::Player {
            continue;
        }
        for arm in 0..2 {
            let hand = usize::from((arm == 0) == info.player_arms.left_handed);
            let pose = &mut info.player_arms.poses[hand];
            if *pose != PlayerArmPose::Item {
                continue;
            }
            let held = info.held_items[arm].as_ref();
            match held.and_then(|stack| rule.held(view, stack)) {
                Some((Form::Torch, _)) => *pose = PlayerArmPose::HoldsTorch,
                Some((Form::Lantern, _)) => *pose = PlayerArmPose::HoldsLantern,
                None => {}
            }
        }
    }
}

/// Draws what the players among `entities` hold so in third person.
pub fn in_third_person(
    renderer: &mut Renderer,
    view: BlockRenderView<'_>,
    items: &mut Vec<ItemRenderInfo>,
    anchor: DVec3,
    entities: &mut [EntityRenderInfo],
) {
    let Some(rule) = RULE.as_ref() else { return };
    for info in entities {
        // The camera's own player is only there for its shadow.
        let unseen = info.pack_shadow == PackShadow::FirstPersonPlayer;
        if info.entity_kind != EntityKind::Player || unseen {
            continue;
        }
        let held = info
            .held_items
            .each_ref()
            .map(|stack| rule.held(view, stack.as_ref()?));
        if held == [None; 2] {
            continue;
        }
        let Some((body, arms)) = renderer.body_and_arm_frames(info, anchor) else {
            continue;
        };
        for (arm, held) in held.into_iter().enumerate() {
            let Some((form, state)) = held else { continue };
            let Some(block) = renderer.block_model(view, state) else {
                continue;
            };
            let place = match form {
                Form::Torch => arms[arm] * torch_in_arm(arm == 0),
                Form::Lantern => {
                    body * lantern_on_body(body.inverse() * arms[arm], arm == 0)
                        * Mat4::from_scale(Vec3::splat(rule.lantern_size))
                        * lantern_from_handle()
                }
            };
            items.push(ItemRenderInfo {
                item_name: block.mesh,
                outline_color: info.outline_color,
                tints: block.tints,
                model_matrix: place,
                light: info.light,
                overlay: NO_OVERLAY,
            });
            info.held_items[arm] = None;
        }
    }
}

/// `TorchRendererExtension.renderThirdPersonItem`: from an arm to the middle
/// of the torch's block.
fn torch_in_arm(right: bool) -> Mat4 {
    arm_to_item(right, false) * Mat4::from_translation(Vec3::new(0.0, 0.1875, 0.125))
}

/// `LanternRendererExtension.renderThirdPersonItem`: the hand of an arm that is
/// at `arm` in the body's space, upright whatever the arm's turn.
fn lantern_on_body(arm: Mat4, right: bool) -> Mat4 {
    let near = 0.03125;
    let side = if right { -1.0 } else { 1.0 };
    let (z, _, x) = Quat::from_mat4(&arm).to_euler(EulerRot::ZYX);
    Mat4::from_translation(Vec3::new(-near, 0.0, 0.0))
        * arm
        * Mat4::from_translation(Vec3::new(near + side / 16.0, 0.625, 0.0625))
        * Mat4::from_rotation_y(z)
        * Mat4::from_rotation_x(-x)
}

fn lantern_from_handle() -> Mat4 {
    Mat4::from_rotation_z(std::f32::consts::PI)
        * Mat4::from_translation(Vec3::new(0.0, -0.1875, 0.0))
}

/// Puts what the player holds so in first person among its `maps`, the main
/// hand's stack first.
pub fn in_first_person(
    renderer: &mut Renderer,
    view: BlockRenderView<'_>,
    maps: &mut HandMaps,
    stacks: [Option<&ItemStackData>; 2],
    shown: HandRenderSelection,
    swing: [f32; 2],
    main_right: bool,
) {
    let Some(rule) = RULE.as_ref() else { return };
    for hand in 0..2 {
        let held = stacks[hand]
            .filter(|_| [shown.main, shown.off][hand])
            .and_then(|stack| rule.held(view, stack));
        let Some((form, state)) = held else { continue };
        let Some(block) = renderer.block_model(view, state) else {
            continue;
        };
        let right = main_right == (hand == 0);
        let place = match form {
            Form::Torch => torch_before_eyes(swing[hand], right),
            Form::Lantern => {
                let arm = lantern_arm(swing[hand], right);
                maps.arms.push((arm, right));
                arm * lantern_in_hand(right)
            }
        };
        maps.blocks[hand] = Some(HeldBlock {
            mesh: block.mesh,
            tints: block.tints,
            place,
        });
    }
}

/// `TorchRendererExtension.renderFirstPersonItem`.
fn torch_before_eyes(swing: f32, right: bool) -> Mat4 {
    let side = if right { 1.0 } else { -1.0 };
    let display = DisplayTransform {
        rotation: Vec3::new(0.0, -90.0, 25.0),
        translation: Vec3::new(0.0, 2.0, 1.25) / 16.0,
        scale: Vec3::splat(0.68),
    };
    let display = if right { display } else { display.mirrored() };
    first_person_item_matrix(swing, side)
        * display.to_matrix()
        * Mat4::from_translation(Vec3::new(side * 0.03125, 0.103125, -0.0625))
}

/// `LanternRendererExtension.renderFirstPersonItem`: the arm that holds it.
fn lantern_arm(swing: f32, right: bool) -> Mat4 {
    let side = if right { 1.0 } else { -1.0 };
    Mat4::from_translation(Vec3::new(side * -0.025, 0.125, 0.0))
        * Mat4::from_rotation_z((side * 10.0_f32).to_radians())
        * one_handed_arm(swing, right)
}

/// From that arm to the middle of the lantern's block, which goes by where the
/// arm hangs from.
fn lantern_in_hand(right: bool) -> Mat4 {
    let side = if right { 1.0 } else { -1.0 };
    let turn = Quat::from_xyzw(0.2077, side * -0.6488, side * 0.4433, 0.5825).normalize();
    arm_part(side).inverse()
        * Mat4::from_translation(
            Vec3::new(-0.5 - 0.25 * side, 0.15, -0.463)
                + Vec3::new(0.066 * side, -0.033, 0.024)
                + Vec3::splat(0.5),
        )
        * Mat4::from_quat(turn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule() -> Rule {
        let json = include_str!("../../../../modded/compat/amendments.json");
        let file: serde_json::Value = serde_json::from_str(json).unwrap();
        serde_json::from_value(file["held_blocks"].clone()).unwrap()
    }

    #[test]
    fn blocks_tell_torches_and_lanterns_by_what_they_are() {
        let rule = rule();
        assert_eq!(rule.form("torch", false, true), Some(Form::Torch));
        assert_eq!(rule.form("lantern", true, false), Some(Form::Lantern));
        assert_eq!(rule.form("sea_lantern", false, false), None);
        assert_eq!(rule.form("supplementaries:fire_pit", true, false), None);
        assert_eq!(rule.form("galosphere:lantern", true, false), None);
        let sconce = rule.form("supplementaries:sconce", false, false);
        assert_eq!(sconce, Some(Form::Torch));
    }

    #[test]
    fn a_lantern_hangs_upright_from_an_arm_however_it_is_raised() {
        for (x, z) in [(-1.2, 0.0), (-0.5, 0.3)] {
            let arm = Mat4::from_rotation_z(z) * Mat4::from_rotation_x(x);
            let hangs = lantern_on_body(arm, true) * lantern_from_handle();
            // The body's own frame is upside down.
            let up = hangs.transform_vector3(Vec3::Y);
            assert!(up.y < -0.95, "{up}");
        }
    }
}
