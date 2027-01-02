//! Torches, lanterns and candle holders that players hold as the blocks they
//! are, for a pack with Amendments.
// TODO: the flames of other mods' soul, ender and copper candles.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use glam::{DVec3, EulerRot, Mat3, Mat4, Quat, Vec3};
use pomme_block::BlockState;
use pomme_item::ItemStackData;
use pomme_registry::builtin::EntityKind;
use serde::Deserialize;

use crate::player::inventory::item_resource_name;
use crate::renderer::Renderer;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::entity_model::PlayerArmPose;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};
use crate::renderer::pipelines::entity_renderer::{EntityRenderInfo, NO_OVERLAY, PackShadow};
use crate::renderer::pipelines::hand::{HandMaps, HeldBlock, arm_part, one_handed_arm};
use crate::renderer::pipelines::held_item::{
    HandRenderSelection, arm_to_item, first_person_item_matrix,
};
use crate::renderer::pipelines::item_entity::ItemRenderInfo;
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
    /// Candle holders, each with its dyed kinds (`name_red`), and how high in
    /// the block the flame of one candle is.
    candle_holders: HashMap<String, f32>,
    candle_size: f32,
}

static RULE: LazyLock<Option<Rule>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("held_blocks"));

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Torch,
    Lantern,
    /// With its flame so high over the middle of the block.
    Candle(f32),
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
            self.flame_of(name).map(|height| Form::Candle(height - 0.5))
        }
    }

    fn flame_of(&self, name: &str) -> Option<f32> {
        let of = |(plain, height): (&String, &f32)| {
            let dye = name.strip_prefix(&**plain)?;
            (dye.is_empty() || dye.starts_with('_')).then_some(*height)
        };
        self.candle_holders.iter().find_map(of)
    }

    /// Candles are out while who holds them is `wet`.
    fn held(
        &self,
        view: BlockRenderView<'_>,
        stack: &ItemStackData,
        wet: bool,
    ) -> Option<(Form, BlockState)> {
        let name = item_resource_name(stack.kind);
        let table = view.block_state_table();
        let state = table.default_state_of(&name)?;
        let properties = table.block_state_data(state).properties();
        let hangs = ["hanging", "waterlogged"]
            .iter()
            .all(|name| properties.get(name).is_some());
        let wall_torch = crate::player::pick::has_wall_torch(&name);
        let form = self.form(&name, hangs, wall_torch)?;
        let shown = self
            .shown_as
            .get(&*name)
            .and_then(|other| table.default_state_of(other));
        let lit = (matches!(form, Form::Candle(_)) && !wet)
            .then(|| table.with_property(state, "lit", "true"))
            .flatten();
        Some((form, shown.or(lit).unwrap_or(state)))
    }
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
            match held.and_then(|stack| rule.held(view, stack, false)) {
                Some((Form::Torch, _)) => *pose = PlayerArmPose::HoldsTorch,
                Some((Form::Lantern, _)) => *pose = PlayerArmPose::HoldsLantern,
                Some((Form::Candle(_), _)) => *pose = PlayerArmPose::HoldsCandle,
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
    quads: &mut Vec<CustomQuad>,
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
            .map(|stack| rule.held(view, stack.as_ref()?, info.is_in_water));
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
                Form::Candle(_) => arms[arm] * candle_in_arm(arm == 0),
                Form::Lantern => {
                    body * lantern_on_body(body.inverse() * arms[arm], arm == 0)
                        * Mat4::from_scale(Vec3::splat(rule.lantern_size))
                        * lantern_from_handle()
                }
            };
            // In a screen the mod's flame is a dot.
            if let Form::Candle(height) = form
                && !info.is_in_water
                && info.gui_pose.is_none()
            {
                let at = place.transform_point3(Vec3::Y * height);
                quads.push(flame(at, renderer.camera_orientation(), info.age_in_ticks));
            }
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

/// `CandleHolderRendererExtension.renderThirdPersonItem`: from an arm to the
/// middle of the holder's block.
fn candle_in_arm(right: bool) -> Mat4 {
    let display = DisplayTransform {
        rotation: Vec3::new(55.0, -180.0, 0.0),
        translation: Vec3::new(0.0, 2.0, 1.25) / 16.0,
        scale: Vec3::splat(0.375),
    };
    let display = if right { display } else { display.mirrored() };
    arm_to_item(right, false) * Mat4::from_scale(Vec3::splat(2.0)) * display.to_matrix()
}

/// `CandleHolderRendererExtension.renderFirstPersonItem`.
fn candle_before_eyes(swing: f32, right: bool, size: f32) -> Mat4 {
    let side = if right { 1.0 } else { -1.0 };
    first_person_item_matrix(swing, side)
        * Mat4::from_translation(Vec3::new(0.0, 0.3125, 0.0))
        * Mat4::from_scale(Vec3::new(-size, size, -size))
}

/// `CandleHolderRendererExtension.renderFlame`: the flame `at` a candle, which
/// faces who sees it and shrinks each second, as the particle does.
fn flame(at: Vec3, facing: Mat3, ticks: f32) -> CustomQuad {
    let part = (ticks / 20.0).rem_euclid(1.0);
    let half = (1.0 - part * part * 0.4) / 16.0;
    let corner = |x: f32, y: f32| CustomVertex {
        position: (at + facing * Vec3::new(x * half, y * half, 0.0)).to_array(),
        uv: [(1.0 + x) / 2.0, (1.0 - y) / 2.0],
        color: [255; 4],
        normal: [0; 4],
        light: LightLevels::FULL_BRIGHT.lane(),
    };
    CustomQuad {
        texture: CustomTexture::Flame,
        render: CustomRender::CutoutNoCull,
        corners: [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ],
    }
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

/// What the candles in the player's hands go by.
#[derive(Clone, Copy)]
pub struct Moment {
    pub ticks: f32,
    pub wet: bool,
}

/// Puts what the player holds so in first person among its `maps`, the main
/// hand's stack first.
pub fn in_first_person(
    renderer: &mut Renderer,
    view: BlockRenderView<'_>,
    maps: &mut HandMaps,
    stacks: [Option<&ItemStackData>; 2],
    shown: HandRenderSelection,
    (swing, main_right): ([f32; 2], bool),
    moment: Moment,
) {
    let Some(rule) = RULE.as_ref() else { return };
    for hand in 0..2 {
        let held = stacks[hand]
            .filter(|_| [shown.main, shown.off][hand])
            .and_then(|stack| rule.held(view, stack, moment.wet));
        let Some((form, state)) = held else { continue };
        let Some(block) = renderer.block_model(view, state) else {
            continue;
        };
        let right = main_right == (hand == 0);
        let place = match form {
            Form::Torch => torch_before_eyes(swing[hand], right),
            Form::Candle(height) => {
                let place = candle_before_eyes(swing[hand], right, rule.candle_size);
                if !moment.wet {
                    let side = if right { 0.03 } else { -0.03 };
                    let at = place.transform_point3(Vec3::new(side, height, -0.04));
                    maps.quads.push(flame(at, Mat3::IDENTITY, moment.ticks));
                }
                place
            }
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
        let holder = |name| match rule.form(name, false, false) {
            Some(Form::Candle(flame)) => Some(flame),
            _ => None,
        };
        assert_eq!(holder("supplementaries:candle_holder"), Some(0.1875));
        assert_eq!(holder("suppsquared:gold_candle_holder_red"), Some(0.375));
        assert_eq!(holder("supplementaries:candle_holders"), None);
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
