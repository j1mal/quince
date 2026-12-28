//! Where a player's arms and legs are while it eats, holds a map or climbs, as
//! Not Enough Animations has them in place of the game's own pose.

// The mod's radian literals, as it has them.
#![allow(clippy::approx_constant)]

use glam::{Vec2, Vec3};

use super::PlayerArmPose;
use crate::physics::movement::{mth_cos, mth_sin};

/// `Config.holdUpCameraOffset`.
const HELD_UP_TURN: f32 = 0.1;
/// `Config.ladderAnimationArmSpeed`, `ladderAnimationAmplifier` and
/// `ladderAnimationArmHeight`.
const CLIMB_SPEED: f32 = 2.0;
const CLIMB_REACH: f32 = 0.35;
const CLIMB_HEIGHT: f32 = 1.7;

/// What a player does that the game's own pose doesn't show. Pairs are by arm,
/// the right one first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Doing {
    pub maps: [bool; 2],
    /// A torch, a compass and the like.
    pub held_up: [bool; 2],
    /// Which arm feeds it, and `getTicksUsingItem`.
    pub eating: Option<(bool, f32)>,
    pub climbing: Option<Climbing>,
    /// In bed, or dead: `Kept`.
    pub kept: Option<Kept>,
    /// How far the hands are from where they swap what they hold.
    pub swapping: Option<f32>,
    /// On an elytra: `FallFlyingPose::speed_value`.
    pub gliding: Option<f32>,
    /// A cat or wolf, with which arm, and how far that is stroking it.
    pub petting: Option<(bool, f32)>,
    pub riding: Option<Riding>,
    /// How far fire shakes it.
    pub burning: Option<f32>,
    /// How far each arm shivers in powder snow, from 0 to 1.
    pub freezing: Option<[f32; 2]>,
    /// The turns of the arms, then of the legs, that show in place of all
    /// these: on their way there.
    pub shown: Option<[Vec3; 4]>,
}

/// What leaves nothing for a limb to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    Asleep,
    Dead,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Riding {
    /// At the oars of a boat: `Boat.getRowingTime`, the right one first.
    Rows([f32; 2]),
    /// Holding the reins of a horse, at its `WalkAnimationState.position`.
    Reins(f32),
    /// Behind who does.
    Sits,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Climbing {
    /// The height of its feet.
    pub y: f32,
    /// Sneaking without moving, which leaves this arm free.
    pub free_arm: Option<bool>,
}

/// What a limb's place depends on besides.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    /// `ModelPart.xRot` and `yRot`.
    pub head: Vec2,
    pub arm_poses: [PlayerArmPose; 2],
    /// The arm of the attack swing that is under way.
    pub swinging: Option<bool>,
    /// `limbSwing`.
    pub walk_pos: f32,
}

impl Doing {
    /// The turn of an arm, if it isn't as the game has it. What comes first
    /// wins: `BasicAnimation.getPriority`.
    pub fn arm(&self, right: bool, body: &Body) -> Option<Vec3> {
        let side = if right { 1.0 } else { -1.0 };
        let mirrored = |x, y, z| Some(Vec3::new(x, y * side, z * side));
        match self.kept {
            Some(Kept::Asleep) => return Some(Vec3::ZERO),
            Some(Kept::Dead) => return None,
            None => {}
        }
        if let Some(way) = self.swapping {
            return mirrored(-0.5, 0.2, way);
        }
        if reserved(body.arm_poses, right) {
            return None;
        }
        if let Some(speed) = self.gliding {
            return Some(glide(body.walk_pos, right, 0.5, speed));
        }
        // From looking down to looking up.
        let pitch = body.head.x.to_degrees();
        let up = |down: f32, up: f32| down + (up - down) * (90.0 - pitch) / 180.0;
        if let Some((_, ticks)) = self.eating.filter(|&(arm, _)| arm == right) {
            let chewing = (mth_cos((ticks - 1.0) / 4.0 * 3.1415927) * 0.2).abs();
            return mirrored(-up(1.0, 2.0) + chewing, -0.3, 0.3);
        }
        if let Some((_, stroke)) = self.petting.filter(|&(arm, _)| arm == right) {
            return mirrored(-up(1.0, 2.0), -0.6, 0.3 + stroke);
        }
        let swings = body.swinging == Some(right);
        match self.riding {
            Some(Riding::Rows(rowed)) if !swings => {
                let pull = mth_sin(rowed[usize::from(!right)]) * 0.3;
                return mirrored(-1.1 - pull, 0.2, 0.3);
            }
            Some(Riding::Reins(gait)) if !swings => {
                return mirrored(-1.1 + mth_cos(gait * 0.3) * 0.1, -0.2, 0.3);
            }
            Some(_) => return None,
            None => {}
        }
        if let Some(climbing) = self.climbing.filter(|to| to.free_arm != Some(right)) {
            return mirrored(-CLIMB_HEIGHT - climbing.step(right), -0.2, 0.3);
        }
        if let Some(shake) = self.burning {
            return mirrored(-2.6 + shake * side, -0.2, -0.3).filter(|_| !swings);
        }
        if let Some(shivers) = self.freezing {
            let shiver = shivers[usize::from(!right)] / 10.0;
            let (x, z) = if right { (-0.5, -1.0) } else { (-0.6, -1.3) };
            return mirrored(x, 0.2, z + shiver).filter(|_| !swings);
        }
        if self.maps == [true; 2] {
            return mirrored(-up(0.7, 0.9), up(-0.3, -0.2), 0.3);
        }
        if self.maps[usize::from(!right)] {
            return mirrored(-up(0.5, 1.5), 0.0, 0.3);
        }
        if self.held_up[usize::from(!right)] && !swings {
            return mirrored(
                (-1.5707964 + body.head.x).clamp(-2.5, 0.0),
                (HELD_UP_TURN + body.head.y * side).clamp(-0.2, 0.2),
                0.1,
            );
        }
        None
    }

    /// The turn of a leg, if it isn't as the game has it.
    pub fn leg(&self, right: bool, body: &Body) -> Option<Vec3> {
        let side = if right { 1.0 } else { -1.0 };
        if self.kept.is_some() {
            return None;
        }
        if let Some(speed) = self.gliding {
            let mut turn = glide(body.walk_pos, !right, 0.7, speed);
            turn.z = -turn.z;
            return Some(turn);
        }
        let climbing = self.climbing?;
        Some(Vec3::new(
            -1.0 - climbing.step(right),
            -0.2 * side,
            0.3 * side,
        ))
    }
}

impl Climbing {
    /// How far a limb is from the middle of its reach.
    fn step(self, right: bool) -> f32 {
        let step = -mth_cos(self.y * CLIMB_SPEED) * CLIMB_REACH;
        if right { step } else { -step }
    }
}

/// `ElytraAnimation.apply`: a limb trailing behind, swung by `reach`.
fn glide(walk_pos: f32, right: bool, reach: f32, speed: f32) -> Vec3 {
    let phase = if right { 3.1415927 } else { 0.0 };
    let out = (0.1507964 / speed).clamp(0.1, 0.25);
    Vec3::new(
        mth_cos(walk_pos * 0.6662 + phase) * reach / speed,
        0.0,
        if right { out } else { -out },
    )
}

/// Whether the game's own pose keeps an arm: what is aimed or blocked with
/// goes before all here.
fn reserved(poses: [PlayerArmPose; 2], right: bool) -> bool {
    use PlayerArmPose::*;
    let two_handed = |pose| matches!(pose, CrossbowCharge | BowAndArrow | CrossbowHold);
    let own = matches!(poses[usize::from(!right)], Block | Spyglass | ThrowTrident);
    own || poses.into_iter().any(two_handed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body() -> Body {
        Body {
            head: Vec2::ZERO,
            arm_poses: [PlayerArmPose::Item; 2],
            swinging: None,
            walk_pos: 0.0,
        }
    }

    #[test]
    fn a_map_in_both_hands_moves_both_arms_and_an_aimed_bow_neither() {
        let doing = Doing {
            maps: [true; 2],
            ..Default::default()
        };
        let [right, left] = [true, false].map(|right| doing.arm(right, &body()).unwrap());
        assert_eq!((right.x, right.y), (left.x, -left.y));
        assert!((right.x + 0.8).abs() < 1e-5);
        let aiming = Body {
            arm_poses: [PlayerArmPose::BowAndArrow, PlayerArmPose::Empty],
            ..body()
        };
        assert!([true, false].map(|right| doing.arm(right, &aiming)) == [None; 2]);
    }

    #[test]
    fn a_torch_is_lowered_for_a_swing_and_follows_the_head() {
        let doing = Doing {
            held_up: [true, false],
            ..Default::default()
        };
        assert_eq!(doing.arm(false, &body()), None);
        assert!(doing.arm(true, &body()).unwrap().x < -1.5);
        let swinging = Body {
            swinging: Some(true),
            ..body()
        };
        assert_eq!(doing.arm(true, &swinging), None);
        let looking_down = Body {
            head: Vec2::new(1.0, 0.0),
            ..body()
        };
        assert!(doing.arm(true, &looking_down).unwrap().x > -0.6);
    }

    #[test]
    fn who_climbs_moves_its_limbs_in_turn_and_may_hang_by_one_arm() {
        let climbing = |free_arm| Doing {
            climbing: Some(Climbing { y: 0.0, free_arm }),
            held_up: [true, false],
            ..Default::default()
        };
        let doing = climbing(None);
        assert_ne!(
            doing.arm(true, &body()).unwrap().x,
            doing.arm(false, &body()).unwrap().x
        );
        let legs = [true, false].map(|right| doing.leg(right, &body()).unwrap().x);
        assert_ne!(legs[0], legs[1]);
        let hanging = climbing(Some(true)).arm(true, &body()).unwrap();
        assert_eq!(hanging.z, 0.1, "the torch is held up");
    }

    #[test]
    fn what_comes_first_has_the_arm() {
        let all = Doing {
            held_up: [true; 2],
            burning: Some(0.1),
            riding: Some(Riding::Rows([1.0, 0.0])),
            petting: Some((true, 0.0)),
            ..Default::default()
        };
        let turn = |doing: &Doing, right| doing.arm(right, &body()).unwrap();
        assert_eq!(turn(&all, true).y, -0.6, "pets with the main arm");
        assert_eq!(turn(&all, false).x, -1.1, "and has an oar in the other");
        let swapping = Doing {
            swapping: Some(-0.5),
            ..all
        };
        assert_eq!(turn(&swapping, true), Vec3::new(-0.5, 0.2, -0.5));
        assert_eq!(turn(&swapping, false), Vec3::new(-0.5, -0.2, 0.5));
        let behind = Doing {
            petting: None,
            riding: Some(Riding::Sits),
            ..all
        };
        assert_eq!(behind.arm(true, &body()), None);
        let dead = Doing {
            kept: Some(Kept::Dead),
            ..swapping
        };
        assert_eq!(dead.arm(true, &body()), None);
    }

    #[test]
    fn a_gliders_limbs_trail_outward() {
        let doing = Doing {
            gliding: Some(1.0),
            ..Default::default()
        };
        let arms = [true, false].map(|right| doing.arm(right, &body()).unwrap());
        let legs = [true, false].map(|right| doing.leg(right, &body()).unwrap());
        assert!(arms[0].z > 0.0 && arms[1].z < 0.0);
        assert!(legs[0].z > 0.0 && legs[1].z < 0.0);
        assert!(legs[0].x > 0.0 && arms[0].x < 0.0);
    }
}
