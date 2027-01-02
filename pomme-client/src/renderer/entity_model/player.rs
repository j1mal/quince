//! The player's third-person pose (vanilla `HumanoidModel.setupAnim` with the
//! arm poses `AvatarRenderer.getArmPose` picks): held items, using them and
//! the attack swing.
// TODO: the `SPEAR` pose and the `STAB` swing.

// Vanilla's radian literals are kept verbatim, not swapped for `consts`.
#![allow(clippy::approx_constant)]

use std::f32::consts::PI;

use pomme_item::ItemStackData;
use pomme_item::components::ItemUseAnimation;
use pomme_registry::builtin::ItemKind;

use super::animation_utils::{animate_crossbow_charge, animate_crossbow_hold, bob_arms};
use super::limb_poses::{Body, Doing};
use super::piglin::{Parts, humanoid_attack};
use super::{BakedEntityModel, HumanoidArmPose, ModelPose, PartAnim};
use crate::entity::swimming::SwimPose;
use crate::physics::movement::mth_cos;

/// Vanilla `HumanoidModel.ArmPose`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayerArmPose {
    #[default]
    Empty,
    Item,
    Block,
    BowAndArrow,
    ThrowTrident,
    CrossbowCharge,
    CrossbowHold,
    Spyglass,
    TootHorn,
    Brush,
    /// Amendments' own, for what it draws as a block.
    HoldsTorch,
    HoldsLantern,
    HoldsCandle,
}

impl PlayerArmPose {
    /// `AvatarRenderer.getArmPose` for a hand holding `stack`, `using` it, in
    /// an arm that is `swinging`.
    pub fn for_hand(stack: Option<&ItemStackData>, using: bool, swinging: bool) -> Self {
        let Some(stack) = stack else {
            return Self::Empty;
        };
        if using {
            if let Some(held) = pomme_item::modded::held_use(stack.kind) {
                return Self::for_use(held.animation);
            }
            match stack.kind {
                ItemKind::Bow => return Self::BowAndArrow,
                ItemKind::Trident => return Self::ThrowTrident,
                ItemKind::Crossbow => return Self::CrossbowCharge,
                ItemKind::Spyglass => return Self::Spyglass,
                ItemKind::GoatHorn => return Self::TootHorn,
                ItemKind::Brush => return Self::Brush,
                _ if stack
                    .component::<pomme_item::components::BlocksAttacks>()
                    .is_some() =>
                {
                    return Self::Block;
                }
                _ => {}
            }
        } else if !swinging && crate::player::interaction::is_charged_crossbow(stack) {
            return Self::CrossbowHold;
        }
        Self::Item
    }

    /// 1.20.1's `getArmPose`, which goes by the item's `UseAnim`.
    fn for_use(animation: ItemUseAnimation) -> Self {
        match animation {
            ItemUseAnimation::Block => Self::Block,
            ItemUseAnimation::Bow => Self::BowAndArrow,
            ItemUseAnimation::Trident => Self::ThrowTrident,
            ItemUseAnimation::Crossbow => Self::CrossbowCharge,
            ItemUseAnimation::Spyglass => Self::Spyglass,
            ItemUseAnimation::TootHorn => Self::TootHorn,
            ItemUseAnimation::Brush => Self::Brush,
            _ => Self::Item,
        }
    }

    fn is_two_handed(self) -> bool {
        matches!(
            self,
            Self::BowAndArrow | Self::CrossbowCharge | Self::CrossbowHold
        )
    }
}

/// How many ticks eating or drinking `stack` takes, if that is what using it
/// is.
fn ticks_to_eat(stack: &ItemStackData) -> Option<f32> {
    let (animation, ticks) = match pomme_item::modded::held_use(stack.kind) {
        Some(held) => (held.animation, held.ticks as f32),
        None => {
            let food = stack.component::<pomme_item::components::Consumable>()?;
            (food.animation, (food.consume_seconds * 20.0).trunc())
        }
    };
    matches!(animation, ItemUseAnimation::Eat | ItemUseAnimation::Drink).then_some(ticks)
}

/// What a player's hands do.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerArms {
    /// The main hand's then the offhand's.
    pub poses: [PlayerArmPose; 2],
    pub left_handed: bool,
    pub ticks_using_item: f32,
    /// How far both reach forward around something carried, in radians.
    pub carrying: Option<f32>,
    /// A mod's animation, in place of all the rest.
    pub action: Option<crate::entity::player_action::Playing>,
    /// The hand that feeds the player, 0 for the main one.
    pub eating: Option<usize>,
    /// What moves its limbs in a pack with such a mod.
    pub doing: Option<Doing>,
    /// Which way a ladder turns its body, in degrees.
    pub faces: Option<f32>,
}

impl PlayerArms {
    /// `AvatarRenderer.extractRenderState`, given the hands' stacks, main hand
    /// first, and which of them is in use for how long.
    pub fn new(
        hands: [Option<&ItemStackData>; 2],
        using: Option<(usize, f32)>,
        swinging: bool,
        left_handed: bool,
    ) -> Self {
        let mut poses = [0, 1].map(|hand| {
            let used = using.is_some_and(|(used, _)| used == hand);
            PlayerArmPose::for_hand(hands[hand], used, swinging)
        });
        if poses[0].is_two_handed() {
            poses[1] = PlayerArmPose::for_hand(hands[1], false, true);
        }
        Self {
            poses,
            left_handed,
            ticks_using_item: using.map_or(0.0, |(_, ticks)| ticks),
            carrying: None,
            action: None,
            // A second bite right after the first reaches others as one long
            // use, of which only the first shows.
            eating: using
                .filter(|&(hand, ticks)| {
                    hands[hand]
                        .and_then(ticks_to_eat)
                        .is_some_and(|all| ticks < all)
                })
                .map(|(hand, _)| hand),
            doing: None,
            faces: None,
        }
    }

    fn pose(&self, right_arm: bool) -> PlayerArmPose {
        self.poses[usize::from(right_arm == self.left_handed)]
    }
}

pub struct PlayerState {
    pub head_x_rot_deg: f32,
    pub local_head_y_rot_deg: f32,
    pub walk_pos: f32,
    /// Divided by `HumanoidRenderState.speedValue`.
    pub walk_speed: f32,
    pub age_in_ticks: f32,
    /// 0 while no swing runs.
    pub swing: f32,
    pub is_baby: bool,
    pub is_crouching: bool,
    pub is_passenger: bool,
    pub swimming: Option<SwimPose>,
    pub arms: PlayerArms,
}

/// Poses the player's body, or armour on it.
pub fn compute_player_anim(model: &BakedEntityModel, s: &PlayerState) -> PartAnim {
    let mut m = ModelPose::new(model);
    let Some(p) = Parts::find(model) else {
        return m.emit(model);
    };
    let head = s.head_x_rot_deg.to_radians();
    m.rot[p.head].x = s.swimming.map_or(head, |swim| swim.head_x_rot(head));
    m.rot[p.head].y = s.local_head_y_rot_deg.to_radians();
    let (pos, speed) = (s.walk_pos * 0.6662, s.walk_speed);
    m.rot[p.right_arm].x = mth_cos(pos + PI) * speed;
    m.rot[p.left_arm].x = mth_cos(pos) * speed;
    m.rot[p.right_leg].x = mth_cos(pos) * 1.4 * speed;
    m.rot[p.left_leg].x = mth_cos(pos + PI) * 1.4 * speed;
    if s.is_passenger {
        for (arm, leg, side) in [
            (p.right_arm, p.right_leg, 1.0),
            (p.left_arm, p.left_leg, -1.0),
        ] {
            m.rot[arm].x += -0.62831855;
            m.rot[leg] = glam::Vec3::new(-1.4137167, 0.31415927 * side, 0.07853982 * side);
        }
    }
    let main_right = !s.arms.left_handed;
    // The arm posed last wins where a pose moves both.
    let first_right = if s.arms.pose(!main_right).is_two_handed() {
        main_right
    } else {
        !main_right
    };
    for right in [first_right, !first_right] {
        pose_arm(&mut m, &p, s, right);
    }
    humanoid_attack(&mut m, &p, s.swing, main_right, s.is_baby);
    if s.is_crouching {
        m.rot[p.body].x = 0.5;
        for arm in [p.right_arm, p.left_arm] {
            m.rot[arm].x += 0.4;
            m.pos[arm].y += 3.2;
        }
        for leg in [p.right_leg, p.left_leg] {
            m.pos[leg].z += 4.0;
        }
        m.pos[p.head].y += 4.2;
        m.pos[p.body].y += 3.2;
    }
    let steady = [true, false].map(|right| s.arms.pose(right) == PlayerArmPose::Spyglass);
    let held = [p.right_arm, p.left_arm].map(|arm| m.rot[arm]);
    bob_arms(&mut m, p.arms(), s.age_in_ticks);
    for (i, arm) in [p.right_arm, p.left_arm].into_iter().enumerate() {
        if steady[i] {
            m.rot[arm] = held[i];
        }
    }
    if let Some(swim) = s.swimming {
        for (right, arm, leg) in [
            (true, p.right_arm, p.right_leg),
            (false, p.left_arm, p.left_leg),
        ] {
            if s.arms.ticks_using_item <= 0.0 {
                let swings = s.swing > 0.0 && right == main_right;
                m.rot[arm] = swim.arm(m.rot[arm], right, s.walk_pos, swings);
            }
            m.rot[leg].x = swim.leg(m.rot[leg].x, right, s.walk_pos);
        }
    }
    move_limbs(&mut m, &p, s);
    if let Some(reach) = s.arms.carrying {
        let reach = reach + if s.is_crouching { 0.2 } else { 0.0 };
        m.rot[p.right_arm] = glam::Vec3::new(-reach, 0.0, -0.05);
        m.rot[p.left_arm] = glam::Vec3::new(-reach, 0.0, 0.05);
    }
    play_action(model, &mut m, &p, s);
    m.emit(model)
}

/// Turns the limbs that what the player does moves.
fn move_limbs(m: &mut ModelPose, p: &Parts, s: &PlayerState) {
    let Some(mut doing) = s.arms.doing else {
        return;
    };
    let main_right = !s.arms.left_handed;
    doing.eating = s
        .arms
        .eating
        .map(|hand| ((hand == 0) == main_right, s.arms.ticks_using_item));
    let body = Body {
        head: m.rot[p.head].truncate(),
        arm_poses: [true, false].map(|right| s.arms.pose(right)),
        swinging: (s.swing > 0.0).then_some(main_right),
        walk_pos: s.walk_pos,
    };
    if doing.kept.is_none()
        && let Some(shake) = doing.burning
    {
        m.rot[p.head].y += shake;
    }
    // Its `SwimAnimation` comes first and leaves all to the game, its
    // `CrawlingAnimation` late.
    let (swims, crawls) = match s.swimming.filter(|swim| swim.visually_swimming) {
        Some(swim) if swim.in_water => (true, None),
        lies => (false, lies),
    };
    for (right, arm, leg) in [
        (true, p.right_arm, p.right_leg),
        (false, p.left_arm, p.left_leg),
    ] {
        if swims {
            break;
        }
        if let Some(swim) = crawls {
            m.rot[leg] = swim.crawling_leg(m.rot[leg], right, s.walk_pos);
            doing.maps = [false; 2];
            doing.held_up = [false; 2];
        }
        if let Some(turn) = doing.arm(right, &body) {
            m.rot[arm] = turn;
        }
        if let Some(turn) = doing.leg(right, &body) {
            m.rot[leg] = turn;
        }
    }
    if let Some(shown) = doing.shown {
        let limbs = [p.right_arm, p.left_arm, p.right_leg, p.left_leg];
        for (limb, turn) in limbs.into_iter().zip(shown) {
            m.rot[limb] = turn;
        }
    }
}

/// Puts each part where a mod's animation has it.
fn play_action(model: &BakedEntityModel, m: &mut ModelPose, p: &Parts, s: &PlayerState) {
    let lift = |right| match s.arms.pose(right) {
        PlayerArmPose::Item => 0.31415927,
        PlayerArmPose::Block => 0.9424779,
        _ => 0.0,
    };
    let body = crate::entity::player_action::Body {
        head_x_rot: s.head_x_rot_deg.to_radians(),
        local_head_y_rot: s.local_head_y_rot_deg.to_radians(),
        walk_pos: s.walk_pos,
        walk_speed: s.walk_speed,
        age_in_ticks: s.age_in_ticks,
        is_crouching: s.is_crouching,
        is_passenger: s.is_passenger,
        left_handed: s.arms.left_handed,
        lift: [lift(true), lift(false)],
    };
    let Some(limbs) = s.arms.action.and_then(|action| action.limbs(&body)) else {
        return;
    };
    let parts = [
        p.head,
        p.body,
        p.right_arm,
        p.left_arm,
        p.right_leg,
        p.left_leg,
    ];
    for (part, limb) in parts.into_iter().zip(limbs) {
        let placed = limb * glam::Mat4::from_translation(model.parts[part].offset);
        let (scale, turn, pos) = placed.to_scale_rotation_translation();
        let (z, y, x) = turn.to_euler(glam::EulerRot::ZYX);
        (m.pos[part], m.scale[part]) = (pos, scale);
        m.rot[part] = glam::Vec3::new(x, y, z);
    }
}

/// An arm raised to `x` with the head, down to `lowest`.
fn follow_head(x: f32, lowest: f32) -> f32 {
    x.clamp(-2.4, lowest)
}

/// `poseRightArm` and `poseLeftArm`.
fn pose_arm(m: &mut ModelPose, p: &Parts, s: &PlayerState, right: bool) {
    let arm = p.arm(right);
    let head = m.rot[p.head];
    let side = if right { 1.0 } else { -1.0 };
    let shared = |m: &mut ModelPose, pose: HumanoidArmPose| {
        m.rot[arm] = pose.pose(m.rot[arm], right, head.truncate());
    };
    match s.arms.pose(right) {
        PlayerArmPose::Empty => m.rot[arm].y = 0.0,
        PlayerArmPose::Item => shared(m, HumanoidArmPose::Item),
        PlayerArmPose::Block => shared(m, HumanoidArmPose::Block),
        PlayerArmPose::BowAndArrow => {
            let other = p.arm(!right);
            m.rot[arm].y = -0.1 * side + head.y;
            m.rot[other].y = 0.5 * side + head.y;
            m.rot[arm].x = -1.5707964 + head.x;
            m.rot[other].x = -1.5707964 + head.x;
        }
        PlayerArmPose::ThrowTrident => {
            m.rot[arm].x = m.rot[arm].x * 0.5 - PI;
            m.rot[arm].y = 0.0;
        }
        PlayerArmPose::CrossbowCharge => {
            animate_crossbow_charge(m, p.arms(), s.arms.ticks_using_item, right);
        }
        PlayerArmPose::HoldsTorch => m.rot[arm].x = follow_head(head.x - 1.4, -0.2),
        PlayerArmPose::HoldsLantern => m.rot[arm].x = follow_head(head.x - 1.2, -0.5),
        PlayerArmPose::HoldsCandle => m.rot[arm].x = -40.0_f32.to_radians(),
        PlayerArmPose::CrossbowHold => animate_crossbow_hold(m, p.arms(), p.head, right),
        PlayerArmPose::Spyglass => {
            let crouch = if s.is_crouching { 0.2617994 } else { 0.0 };
            m.rot[arm].x = (head.x - 1.9198622 - crouch).clamp(-2.4, 3.3);
            m.rot[arm].y = head.y - 0.2617994 * side;
        }
        PlayerArmPose::TootHorn => {
            m.rot[arm].x = head.x.clamp(-1.2, 1.2) - 1.4835298;
            m.rot[arm].y = head.y - 0.5235988 * side;
        }
        PlayerArmPose::Brush => {
            m.rot[arm].x = m.rot[arm].x * 0.5 - 0.62831855;
            m.rot[arm].y = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::entity_model::{HumanoidArmorSlot, bake_humanoid_armor_model};

    fn state(arms: PlayerArms) -> PlayerState {
        PlayerState {
            head_x_rot_deg: 0.0,
            local_head_y_rot_deg: 0.0,
            walk_pos: 0.0,
            walk_speed: 0.0,
            age_in_ticks: 0.0,
            swing: 0.0,
            is_baby: false,
            is_crouching: false,
            is_passenger: false,
            swimming: None,
            arms,
        }
    }

    /// `[right, left]` arm x rotations.
    fn arms(s: &PlayerState) -> [f32; 2] {
        let model = bake_humanoid_armor_model(HumanoidArmorSlot::Chest);
        let anim = compute_player_anim(&model, s);
        ["right_arm", "left_arm"].map(|name| anim.rotation_of(&model, name).x)
    }

    #[test]
    fn a_held_item_raises_the_arm_holding_it() {
        let sword = ItemStackData::new(ItemKind::DiamondSword, 1);
        let holding = |left_handed| PlayerArms::new([Some(&sword), None], None, false, left_handed);
        assert_eq!(arms(&state(holding(false))), [-0.31415927, 0.0]);
        assert_eq!(arms(&state(holding(true))), [0.0, -0.31415927]);
    }

    #[test]
    fn eating_ends_with_the_first_bite() {
        let apple = ItemStackData::new(ItemKind::Apple, 1);
        let eating =
            |ticks| PlayerArms::new([None, Some(&apple)], Some((1, ticks)), false, false).eating;
        assert_eq!(eating(31.0), Some(1));
        assert_eq!(eating(32.0), None);
        let bow = ItemStackData::new(ItemKind::Bow, 1);
        let drawn = PlayerArms::new([Some(&bow), None], Some((0, 5.0)), false, false);
        assert_eq!(drawn.eating, None);
    }

    #[test]
    fn a_drawn_bow_takes_both_arms_in_either_hand() {
        let bow = ItemStackData::new(ItemKind::Bow, 1);
        let apple = ItemStackData::new(ItemKind::Apple, 1);
        let main = PlayerArms::new([Some(&bow), Some(&apple)], Some((0, 5.0)), false, false);
        assert_eq!(
            main.poses,
            [PlayerArmPose::BowAndArrow, PlayerArmPose::Item]
        );
        assert_eq!(arms(&state(main)), [-1.5707964; 2]);
        let off = PlayerArms::new([Some(&apple), Some(&bow)], Some((1, 5.0)), false, false);
        assert_eq!(arms(&state(off)), [-1.5707964; 2]);
    }

    #[test]
    fn a_shield_blocks_only_while_used() {
        let shield = ItemStackData::new(ItemKind::Shield, 1);
        let pose = |using| PlayerArmPose::for_hand(Some(&shield), using, false);
        assert_eq!(pose(true), PlayerArmPose::Block);
        assert_eq!(pose(false), PlayerArmPose::Item);
        assert_eq!(
            PlayerArmPose::for_hand(None, true, false),
            PlayerArmPose::Empty
        );
    }
}
