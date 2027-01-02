//! Immersive Lanterns: a lantern in one of Curios' slots hangs at a player's
//! hip and lights its way, and so does one in the local player's hotbar.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::Instant;

use glam::{DVec3, EulerRot, Mat4, Quat, Vec2, Vec3};
use pomme_block::BlockState;
use uuid::Uuid;

use super::in_game::GameState;
use crate::pack_features::in_pack;
use crate::player::inventory::item_resource_name;
use crate::renderer::Renderer;
use crate::renderer::pipelines::entity_renderer::{
    ArmorRenderInfo, EntityRenderInfo, NO_OVERLAY, PackShadow,
};
use crate::renderer::pipelines::item_entity::ItemRenderInfo;
use crate::world::block::BlockStateTable;
use crate::world::block::render_assets::BlockRenderView;

/// How far the hip is from the middle of the player, and the lantern's weight
/// from where it hangs, in blocks.
const HIP: f64 = 0.25;
const CHAIN: f64 = 0.32;
const GRAVITY: f64 = 9.81;
const MOST_ACCELERATION: f64 = 30.0;
const MOST_ANGLE: f64 = std::f64::consts::FRAC_PI_3;
const MOST_SPEED: f64 = 14.0;
/// Of the hip's speed, in seconds.
const SMOOTHING: f64 = 0.07;
const STEP: f64 = 1.0 / 240.0;
/// From the bottom of a lantern's block to the top of it, where it hangs.
const TOP: f32 = 0.6875;

/// The lantern that `entity` carries, whether it shows or not.
// TODO: the mod's settings ("Hotbar Lanterns" is on by default).
pub(super) fn carried(game: &GameState, entity: i32) -> Option<BlockState> {
    find(game, entity, None)
}

/// The one that shows at `entity`'s hip: not the one in the local player's
/// hand, which is its hotbar's slot `held`.
pub(super) fn shown(game: &GameState, entity: i32, held: u8) -> Option<BlockState> {
    find(game, entity, Some(held))
}

fn find(game: &GameState, entity: i32, held: Option<u8>) -> Option<BlockState> {
    if !in_pack("immersivelanterns") {
        return None;
    }
    let table = game.block_registry.block_state_table();
    let worn = game
        .curios
        .worn(entity)
        .find_map(|name| lantern(table, name));
    worn.or_else(|| {
        let hotbar =
            (entity == game.player.entity_id).then(|| game.player.inventory.hotbar_slots());
        hotbar?
            .iter()
            .enumerate()
            .filter(|&(slot, _)| held.map(usize::from) != Some(slot))
            .filter_map(|(_, stack)| stack.as_present())
            .find_map(|stack| lantern(table, &item_resource_name(stack.kind)))
    })
}

/// The block `name` if it is a `LanternBlock`, as far as its looks tell.
fn lantern(table: BlockStateTable, name: &str) -> Option<BlockState> {
    let (_, path) = name.split_once(':').unwrap_or(("minecraft", name));
    let state = path
        .contains("lantern")
        .then(|| table.default_state_of(name))??;
    let properties = table.block_state_data(state).properties();
    ["hanging", "waterlogged"]
        .iter()
        .all(|key| properties.get(key).is_some())
        .then_some(state)
}

/// How one lantern hangs (`LanternData`): its angles and their speeds, to the
/// side (X) and to the front (Y).
struct Swing {
    at: Instant,
    hip: DVec3,
    yaw: f64,
    velocity: DVec3,
    angles: glam::DVec2,
    speeds: glam::DVec2,
    crouched: bool,
}

/// The lanterns drawn lately, those of a screen's figure on their own.
#[derive(Default)]
pub struct Swings(HashMap<(Uuid, bool), Swing>);

impl Swings {
    /// `LanternPhysics.update`: the angles of the one on `info`.
    fn update(&mut self, info: &EntityRenderInfo, player: Uuid, now: Instant) -> Vec2 {
        let yaw = f64::from(info.body_y_rot_deg).to_radians();
        let right = DVec3::new(-yaw.cos(), 0.0, -yaw.sin());
        let hip = *info.position + right * HIP;
        let swing = self
            .0
            .entry((player, info.gui_pose.is_some()))
            .or_insert_with(|| Swing {
                at: now,
                hip,
                yaw,
                velocity: DVec3::ZERO,
                angles: glam::DVec2::ZERO,
                speeds: glam::DVec2::ZERO,
                crouched: info.is_crouching,
            });
        let seconds = now.saturating_duration_since(swing.at).as_secs_f64();
        if seconds >= 0.001 {
            swing.at = now;
            swing.advance(hip, yaw, info.is_crouching, seconds);
        }
        swing.angles.as_vec2()
    }

    /// Forgets the lanterns that weren't drawn for a while.
    fn forget(&mut self, now: Instant) {
        self.0
            .retain(|_, swing| now.saturating_duration_since(swing.at).as_secs() < 10);
    }
}

impl Swing {
    fn advance(&mut self, hip: DVec3, yaw: f64, crouches: bool, seconds: f64) {
        let moved = hip - std::mem::replace(&mut self.hip, hip);
        let turned = yaw - std::mem::replace(&mut self.yaw, yaw);
        let crouched = std::mem::replace(&mut self.crouched, crouches);
        // Not seen for a moment, or teleported.
        if seconds > 0.25 || moved.length_squared() > 16.0 {
            self.velocity = DVec3::ZERO;
            return;
        }
        // It hangs on as the player turns.
        let turned = (turned + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
            - std::f64::consts::PI;
        if turned.abs() < 1.0 {
            let (sin, cos) = turned.sin_cos();
            let turn =
                |v: glam::DVec2| glam::DVec2::new(v.x * cos - v.y * sin, v.y * cos + v.x * sin);
            self.angles = turn(self.angles);
            self.speeds = turn(self.speeds);
        }
        let before = self.velocity;
        self.velocity += (moved / seconds - before) * (1.0 - (-seconds / SMOOTHING).exp());
        let pull = ((self.velocity - before) / seconds).clamp_length_max(MOST_ACCELERATION) / CHAIN;
        let front = pull.dot(DVec3::new(-yaw.sin(), 0.0, yaw.cos()));
        let side = pull.dot(DVec3::new(-yaw.cos(), 0.0, -yaw.sin()));
        let weight = (GRAVITY / CHAIN + pull.y).max(0.15 / CHAIN);
        let bounce = pull.y * 0.12;
        if crouches && !crouched {
            self.speeds += glam::DVec2::new(1.4, 2.4);
        }
        let push = glam::DVec2::new(side + bounce * 0.6, front + bounce);
        let steps = (seconds / STEP).ceil().max(1.0);
        let step = seconds / steps;
        for _ in 0..steps as u32 {
            let drag = 0.9 + 0.35 * self.speeds.length();
            let angles = self.angles;
            let change = |angle: f64, push: f64, speed: f64| {
                push * angle.cos() - weight * angle.sin() - drag * speed
            };
            self.speeds += step
                * glam::DVec2::new(
                    change(angles.x, push.x, self.speeds.x),
                    change(angles.y, push.y, self.speeds.y),
                );
            self.angles += self.speeds * step;
            for (angle, speed) in [
                (&mut self.angles.x, &mut self.speeds.x),
                (&mut self.angles.y, &mut self.speeds.y),
            ] {
                if angle.abs() > MOST_ANGLE {
                    *angle = MOST_ANGLE.copysign(*angle);
                    *speed *= -0.25;
                }
            }
        }
        let most = glam::DVec2::splat(MOST_SPEED);
        self.speeds = self.speeds.clamp(-most, most);
    }
}

/// Draws the lanterns at the hips of `entities`.
pub fn draw(
    swings: &mut Swings,
    renderer: &mut Renderer,
    view: BlockRenderView<'_>,
    items: &mut Vec<ItemRenderInfo>,
    anchor: DVec3,
    entities: &[EntityRenderInfo],
) {
    let now = Instant::now();
    swings.forget(now);
    for info in entities {
        let (Some(state), Some(player)) = (info.belt_lantern, info.player_uuid) else {
            continue;
        };
        // The camera's own player is only there for its shadow, and a
        // spectator has no layers.
        if matches!(
            info.pack_shadow,
            PackShadow::FirstPersonPlayer | PackShadow::Spectator
        ) {
            continue;
        }
        let Some([_, body, _, _, leg, _]) = renderer.limb_frames(info, anchor) else {
            continue;
        };
        let Some(block) = renderer.block_model(view, state) else {
            continue;
        };
        let angles = swings.update(info, player, now);
        let root = renderer.body_frame(info, anchor).inverse();
        let lean = |part: Mat4| Quat::from_mat4(&(root * part)).to_euler(EulerRot::ZYX).2;
        let place = at_hip(wears_armor(info), angles, lean(body), lean(leg));
        items.push(ItemRenderInfo {
            item_name: block.mesh,
            outline_color: info.outline_color,
            tints: block.tints,
            model_matrix: body * place,
            light: info.light,
            overlay: NO_OVERLAY,
        });
    }
}

/// `HipTransform.wearsArmor`: whether it has to hang further out.
fn wears_armor(info: &EntityRenderInfo) -> bool {
    let [_, chest, legs, _] = &info.armor;
    let elytra = |worn: &ArmorRenderInfo| worn.asset_id.ends_with("elytra");
    legs.is_some() || chest.as_ref().is_some_and(|worn| !elytra(worn))
}

/// `HipTransform.apply`: from the body, in blocks with Y down, to the middle
/// of the lantern's block. The body and the right leg lean by so much.
// TODO: the mod's settings for the left hip and the back.
fn at_hip(armor: bool, angles: Vec2, body_lean: f32, leg_lean: f32) -> Mat4 {
    let out = if armor { 0.05 } else { -0.1 };
    // Of the body's box: 0 in its middle, 1 and -1 at its sides.
    let side = Vec3::new(2.0 + out, -1.25, -1.0 + out);
    let corner = Vec3::new(-4.0, 0.0, -2.0);
    let size = Vec3::new(8.0, 12.0, 4.0);
    let to_front = angles.y + (leg_lean / 3.0).min(0.0) - 0.1 - body_lean;
    Mat4::from_translation((corner + size * (Vec3::ONE - side) / 2.0) / 16.0)
        * Mat4::from_scale(Vec3::splat(0.5))
        * Mat4::from_rotation_x(PI)
        * Mat4::from_translation(Vec3::new(0.5, TOP, 0.5))
        * Mat4::from_euler(EulerRot::ZYX, angles.x, 0.0, to_front)
        * Mat4::from_translation(Vec3::new(0.0, 0.5 - TOP, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn still() -> Swing {
        Swing {
            at: Instant::now(),
            hip: DVec3::ZERO,
            yaw: 0.0,
            velocity: DVec3::ZERO,
            angles: glam::DVec2::ZERO,
            speeds: glam::DVec2::ZERO,
            crouched: false,
        }
    }

    #[test]
    fn it_lags_behind_who_sets_off_and_comes_to_rest() {
        let mut swing = still();
        for _ in 0..10 {
            let hip = swing.hip + DVec3::Z * 0.07;
            swing.advance(hip, 0.0, false, 1.0 / 60.0);
        }
        // To the front is up for the angle: the weight is behind.
        assert!(swing.angles.y > 0.1, "{}", swing.angles);
        assert!(swing.angles.x.abs() < 1e-6);
        for _ in 0..1200 {
            swing.advance(swing.hip, 0.0, false, 1.0 / 60.0);
        }
        assert!(swing.angles.length() < 0.01, "{}", swing.angles);
    }

    #[test]
    fn nothing_throws_it_over_the_hip() {
        let mut swing = still();
        for i in 0..200 {
            let hip = DVec3::new(f64::from(i % 2) * 3.0, f64::from(i % 3), 0.0);
            swing.advance(hip, f64::from(i), i % 2 == 0, 1.0 / 30.0);
            assert!(swing.angles.abs().max_element() <= MOST_ANGLE);
        }
    }

    #[test]
    fn it_hangs_at_the_right_hip() {
        let middle = at_hip(false, Vec2::ZERO, 0.0, 0.0).transform_point3(Vec3::ZERO);
        // The model's right is -X, its front -Z, and Y goes down.
        assert!(middle.x < -0.2 && middle.x > -0.35, "{middle}");
        assert!(middle.y > 0.55 && middle.y < 0.8, "{middle}");
        assert!(middle.z.abs() < 0.2, "{middle}");
    }

    #[test]
    fn only_lanterns_that_hang_count() {
        let table = BlockStateTable::native();
        let light = |name| {
            let state = lantern(table, name)?;
            Some(table.block_state_data(state).light_props().emission)
        };
        assert_eq!(light("lantern"), Some(15));
        assert_eq!(light("soul_lantern"), Some(10));
        for other in ["sea_lantern", "jack_o_lantern", "torch"] {
            assert_eq!(light(other), None, "{other}");
        }
    }
}
