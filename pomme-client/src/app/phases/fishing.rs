//! `FishingHookRenderer`: the bobber, and the line to its owner's rod.

use glam::{DVec3, Vec3};
use pomme_item::ItemStackData;
use pomme_item::components::EquipmentSlot;
use pomme_registry::builtin::{EntityKind, ItemKind};

use super::in_game::GameState;
use super::leash::View;
use crate::entity::leash::x_rot;
use crate::entity::light::entity_light;
use crate::entity::non_living::NonLivingEntity;
use crate::entity::{LivingEntity, lerp_angle};
use crate::player::interaction::InteractionHand;
use crate::renderer::Renderer;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::entity_model::pack_normal;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};
use crate::util::y_rot;
use crate::world::block::item_model::HandUse;

/// The line's pieces.
const STEPS: u8 = 16;
/// `Camera.getNearPlane`'s distance.
const NEAR: f64 = 0.05;
/// `FishingHook.shouldRenderAtSqrDistance`.
const FAR: f64 = 64.0;

/// What the line reads off the camera.
pub struct Lens {
    /// The camera's right, up and back.
    right: DVec3,
    up: DVec3,
    forward: DVec3,
    /// The field of view that is set, in degrees, and the window's shape.
    fov: f64,
    aspect: f64,
    /// Half the line's width in blocks, a block ahead.
    half_width: f64,
}

impl Lens {
    pub fn new(renderer: &Renderer, fov: f32, partial: f32) -> Self {
        let axes = renderer.camera_orientation().as_dmat3();
        let (width, height) = (renderer.screen_width(), renderer.screen_height());
        let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
        // `WindowRenderState.appropriateLineWidth`, in pixels.
        let line = (width / 1920.0 * 2.5).max(2.5);
        let seen = (f64::from(renderer.view_height(partial)) / 2.0).tan();
        Self {
            right: axes.x_axis,
            up: axes.y_axis,
            forward: -axes.z_axis,
            fov: f64::from(fov),
            aspect: width / height,
            half_width: line * seen / height,
        }
    }

    /// The rod's tip before the eyes (`getPlayerHandPos` in first person).
    fn tip(&self, side: f64, swing: f64) -> DVec3 {
        self.hand((side * 0.525, -0.1), swing, (0.5, -0.7))
    }

    /// A hand `right` and `up` on the near plane, a swing turning it round and
    /// up by `turns`.
    pub(super) fn hand(
        &self,
        (right, up): (f64, f64),
        swing: f64,
        (around, over): (f64, f64),
    ) -> DVec3 {
        let high = (self.fov.to_radians() / 2.0).tan() * NEAR;
        let wide = high * self.aspect;
        let on_plane = self.forward * NEAR + self.up * (high * up) + self.right * (wide * right);
        x_rot(
            y_rot(on_plane * (960.0 / self.fov), swing * around),
            (swing * over) as f32,
        )
    }
}

/// `getPlayerHandPos` from behind or of another player: beside and ahead of
/// the body, from the eyes.
fn hand(body_y_rot_deg: f32, crouching: bool, side: f64) -> DVec3 {
    let (sin, cos) = f64::from(body_y_rot_deg.to_radians()).sin_cos();
    let side = side * 0.35;
    let crouch = if crouching { -0.1875 } else { 0.0 };
    DVec3::new(
        -cos * side - sin * 0.8,
        crouch - 0.45,
        -sin * side + cos * 0.8,
    )
}

fn is_rod(stack: Option<&ItemStackData>) -> bool {
    stack.is_some_and(|stack| stack.kind == ItemKind::FishingRod)
}

fn stack(entity: &LivingEntity, slot: EquipmentSlot) -> Option<&ItemStackData> {
    entity.equipment(slot)?.as_present()
}

/// `selected` is the local player's hotbar slot.
pub(super) fn hands(game: &GameState, player: i32, selected: u8) -> [Option<&ItemStackData>; 2] {
    if player == game.player.entity_id {
        let inventory = &game.player.inventory;
        let main = inventory.hotbar_slots().get(usize::from(selected));
        return [
            main.and_then(|stack| stack.as_present()),
            inventory.offhand().as_present(),
        ];
    }
    let Some(entity) = game.entity_store.living.get(&player) else {
        return [None, None];
    };
    [EquipmentSlot::Mainhand, EquipmentSlot::Offhand].map(|slot| stack(entity, slot))
}

/// `FishingRodCast`: which hand's rod, the main one 0, has its line out.
pub fn cast_hand(game: &GameState, player: i32, selected: u8) -> Option<usize> {
    let mut bobbers = game.non_living_store.bobbers();
    if !bobbers.any(|(_, owner)| owner == player) {
        return None;
    }
    hands(game, player, selected).into_iter().position(is_rod)
}

/// The same as an arm, the right one 0, of another player.
pub fn cast_arm(game: &GameState, player: &LivingEntity, id: i32) -> Option<usize> {
    if player.entity_type != EntityKind::Player {
        return None;
    }
    let hand = cast_hand(game, id, 0)?;
    Some(hand ^ usize::from(player.left_handed))
}

/// [`cast_hand`] of the local player, as an arm.
pub fn own_cast_arm(game: &GameState, selected: u8, main_hand_right: bool) -> Option<usize> {
    let hand = cast_hand(game, game.player.entity_id, selected)?;
    Some(hand ^ usize::from(!main_hand_right))
}

/// What the local player does with the stack in each hand.
pub fn hand_uses(game: &GameState, selected: u8) -> [HandUse; 2] {
    let cast = cast_hand(game, game.player.entity_id, selected);
    let hands = [InteractionHand::MainHand, InteractionHand::OffHand];
    let uses = hands.map(|hand| game.interaction.item_use(hand));
    [0, 1].map(|hand| HandUse {
        using: uses[hand],
        cast: cast == Some(hand),
    })
}

/// How far through a swing the hand is thrown forward.
pub(super) fn swing(anim: f32) -> f64 {
    f64::from(anim.max(0.0).sqrt() * std::f32::consts::PI).sin()
}

/// Where the line of `owner`'s rod starts, if the client has them.
fn line_start(view: &View, lens: &Lens, owner: i32, selected: u8) -> Option<DVec3> {
    let game = view.game;
    let partial = view.partial;
    // `getHoldingArm`.
    let in_main_hand = is_rod(hands(game, owner, selected)[0]);
    let side = |main_right: bool| {
        if main_right == in_main_hand {
            1.0
        } else {
            -1.0
        }
    };
    if owner == game.player.entity_id {
        let player = &game.player;
        let position = *player
            .prev_position
            .lerp(player.position, f64::from(partial));
        let eye = position + DVec3::new(0.0, f64::from(player.target_eye_height()), 0.0);
        let side = side(view.main_hand_right);
        if view.first_person {
            let anim = [InteractionHand::MainHand, InteractionHand::OffHand]
                .map(|hand| game.interaction.swing_progress(hand, partial));
            return Some(eye + lens.tip(side, swing(anim[0].max(anim[1]))));
        }
        let body = lerp_angle(player.prev_body_y_rot, player.body_y_rot, partial);
        return Some(eye + hand(body, player.crouching, side));
    }
    let player = game.entity_store.living.get(&owner)?;
    let body = lerp_angle(player.prev_body_y_rot_deg, player.body_y_rot_deg, partial);
    let eye = *player.eye_position(partial);
    Some(eye + hand(body, player.is_crouching, side(!player.left_handed)))
}

/// Every bobber and its line.
pub fn push(quads: &mut Vec<CustomQuad>, view: &View, lens: &Lens, selected: u8) {
    for (bobber, owner) in view.game.non_living_store.bobbers() {
        if bobber.position.distance_squared(view.camera) >= FAR * FAR {
            continue;
        }
        let Some(start) = line_start(view, lens, owner, selected) else {
            continue;
        };
        let at = *bobber.lerped_position(view.partial);
        push_bobber(quads, view, lens, bobber, at);
        push_line(quads, view, lens, at + DVec3::new(0.0, 0.25, 0.0), start);
    }
}

fn push_bobber(
    quads: &mut Vec<CustomQuad>,
    view: &View,
    lens: &Lens,
    bobber: &NonLivingEntity,
    at: DVec3,
) {
    let eye = at + DVec3::new(0.0, 0.2125, 0.0);
    let kind = EntityKind::FishingBobber;
    let light = entity_light(view.world_light, kind, eye.into(), bobber.is_on_fire(), 0);
    let normal = pack_normal(lens.up.as_vec3());
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y): (f64, f64)| {
        let corner = at - view.anchor + (lens.right * x + lens.up * y) * 0.25;
        CustomVertex {
            position: corner.as_vec3().into(),
            uv: [(x as f32 + 1.0) / 2.0, (1.0 - y as f32) / 2.0],
            color: [255; 4],
            normal,
            light: light.lane(),
        }
    });
    quads.push(CustomQuad {
        texture: CustomTexture::Bobber(bobber.bobber.look),
        render: CustomRender::Cutout,
        corners,
    });
}

/// `stringVertex`: a black line of one width on the screen, sagging from
/// `start` to the bobber.
fn push_line(quads: &mut Vec<CustomQuad>, view: &View, lens: &Lens, bobber: DVec3, start: DVec3) {
    let across = start - bobber;
    let point = |step: u8| {
        let t = f64::from(step) / f64::from(STEPS);
        let along = DVec3::new(across.x * t, across.y * (t * t + t) * 0.5, across.z * t);
        // From the camera.
        bobber + along - view.camera
    };
    for step in 0..STEPS {
        let ends = [point(step), point(step + 1)];
        let depths = ends.map(|end| end.dot(lens.forward));
        let side = (ends[1] - ends[0]).cross(ends[0]).normalize_or_zero();
        if side == DVec3::ZERO || depths.iter().all(|depth| *depth <= NEAR) {
            continue;
        }
        let vertex = |end: usize, sign: f64| {
            let off = side * (sign * lens.half_width * depths[end].max(NEAR));
            CustomVertex {
                position: (ends[end] + off + view.camera - view.anchor)
                    .as_vec3()
                    .into(),
                uv: [0.0; 2],
                color: [0, 0, 0, 255],
                normal: pack_normal(Vec3::ZERO),
                light: LightLevels::FULL_BRIGHT.lane(),
            }
        };
        quads.push(CustomQuad {
            texture: CustomTexture::White,
            render: CustomRender::CutoutNoCull,
            corners: [
                vertex(0, -1.0),
                vertex(0, 1.0),
                vertex(1, 1.0),
                vertex(1, -1.0),
            ],
        });
    }
}

/// The look of a line `owner` has just cast.
pub fn look_of(game: &GameState, owner: i32, selected: u8) -> u8 {
    let [main, off] = hands(game, owner, selected);
    let other = if is_rod(main) { off } else { main };
    crate::entity::non_living::fishing::look(other)
}

/// `FishingHook.handleEntityEvent(31)`: whoever reels the local player in
/// pulls them.
pub fn pull(game: &mut GameState, id: i32, event: i8) {
    let own = Some(game.player.entity_id);
    let mut bobbers = game.non_living_store.bobbers();
    let line = bobbers.find(|(bobber, _)| event == 31 && bobber.id == id);
    let pull = line
        .filter(|(bobber, _)| bobber.bobber.hooked == own)
        .and_then(|(bobber, owner)| {
            let owner = game.entity_store.living.get(&owner)?;
            Some((*owner.position - *bobber.position) * 0.1)
        });
    drop(bobbers);
    *game.player.velocity += pull.unwrap_or_default();
}
