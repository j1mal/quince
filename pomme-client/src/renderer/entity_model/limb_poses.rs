//! Where a player's arms and legs are while it eats, holds a map or climbs, as
//! Not Enough Animations has them in place of the game's own pose.

// The mod's radian literals, as it has them.
#![allow(clippy::approx_constant)]

use glam::{Vec2, Vec3};

use super::PlayerArmPose;
use crate::physics::movement::mth_cos;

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
}

impl Doing {
    /// The turn of an arm, if it isn't as the game has it. What comes first
    /// wins: `BasicAnimation.getPriority`.
    pub fn arm(&self, right: bool, body: &Body) -> Option<Vec3> {
        let side = if right { 1.0 } else { -1.0 };
        let mirrored = |x, y, z| Some(Vec3::new(x, y * side, z * side));
        if reserved(body.arm_poses, right) {
            return None;
        }
        // From looking down to looking up.
        let pitch = body.head.x.to_degrees();
        let up = |down: f32, up: f32| down + (up - down) * (90.0 - pitch) / 180.0;
        if let Some((_, ticks)) = self.eating.filter(|&(arm, _)| arm == right) {
            let chewing = (mth_cos((ticks - 1.0) / 4.0 * 3.1415927) * 0.2).abs();
            return mirrored(-up(1.0, 2.0) + chewing, -0.3, 0.3);
        }
        if let Some(climbing) = self.climbing.filter(|to| to.free_arm != Some(right)) {
            return mirrored(-CLIMB_HEIGHT - climbing.step(right), -0.2, 0.3);
        }
        if self.maps == [true; 2] {
            return mirrored(-up(0.7, 0.9), up(-0.3, -0.2), 0.3);
        }
        if self.maps[usize::from(!right)] {
            return mirrored(-up(0.5, 1.5), 0.0, 0.3);
        }
        if self.held_up[usize::from(!right)] && body.swinging != Some(right) {
            return mirrored(
                (-1.5707964 + body.head.x).clamp(-2.5, 0.0),
                (HELD_UP_TURN + body.head.y * side).clamp(-0.2, 0.2),
                0.1,
            );
        }
        None
    }

    /// The turn of a leg, if it isn't as the game has it.
    pub fn leg(&self, right: bool) -> Option<Vec3> {
        let side = if right { 1.0 } else { -1.0 };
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
        assert_ne!(doing.leg(true).unwrap().x, doing.leg(false).unwrap().x);
        let hanging = climbing(Some(true)).arm(true, &body()).unwrap();
        assert_eq!(hanging.z, 0.1, "the torch is held up");
    }
}
