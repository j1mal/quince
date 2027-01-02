//! Lying flat in the SWIMMING pose, in water or crawling:
//! `LivingEntity.updateSwimAmount` and what the player's model makes of it.

// Vanilla's radian literals are kept verbatim, not swapped for `consts`.
#![allow(clippy::approx_constant)]

use glam::{Mat4, Vec3};

use crate::physics::movement::mth_cos;

/// `LivingEntity.swimAmount`, now and a tick ago.
#[derive(Clone, Copy, Debug, Default)]
pub struct SwimAmount {
    now: f32,
    before: f32,
}

impl SwimAmount {
    pub fn tick(&mut self, visually_swimming: bool) {
        self.before = self.now;
        let step = if visually_swimming { 0.09 } else { -0.09 };
        self.now = (self.now + step).clamp(0.0, 1.0);
    }

    /// The body's pose, while it is not upright.
    pub fn pose(
        &self,
        partial_tick: f32,
        visually_swimming: bool,
        in_water: bool,
    ) -> Option<SwimPose> {
        let amount = self.before + (self.now - self.before) * partial_tick;
        (amount > 0.0).then_some(SwimPose {
            amount,
            visually_swimming,
            in_water,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwimPose {
    /// From 0, upright, to 1.
    pub amount: f32,
    pub visually_swimming: bool,
    /// In water the body follows the head up and down.
    pub in_water: bool,
}

impl SwimPose {
    /// `AvatarRenderer.setupRotations`.
    pub fn lean(self, head_x_rot_deg: f32) -> Mat4 {
        let flat = if self.in_water {
            -90.0 - head_x_rot_deg
        } else {
            -90.0
        };
        let turn = Mat4::from_rotation_x((flat * self.amount).to_radians());
        if self.visually_swimming {
            turn * Mat4::from_translation(Vec3::new(0.0, -1.0, 0.3))
        } else {
            turn
        }
    }

    /// `ModelPart.xRot` of a head that is at `x`.
    pub fn head_x_rot(self, x: f32) -> f32 {
        if self.visually_swimming {
            rot_lerp(self.amount, x, -0.7853982)
        } else {
            x
        }
    }

    /// An arm's turn, which is `turn` upright. `swings` is its own attack.
    pub fn arm(self, turn: Vec3, right: bool, walk_pos: f32, swings: bool) -> Vec3 {
        let amount = if swings { 0.0 } else { self.amount };
        let step = walk_pos % 26.0;
        // `quadraticArmUpdate`.
        let reach = |at: f32| -65.0 * at + at * at;
        let side = if right { -1.0 } else { 1.0 };
        let (x, z) = if step < 14.0 {
            (
                0.0,
                3.1415927 + side * 1.8707964 * reach(step) / reach(14.0),
            )
        } else if step < 22.0 {
            let way = (step - 14.0) / 8.0;
            let out = if right { 1.2707963 } else { 5.012389 };
            (1.5707964 * way, out - side * 1.8707964 * way)
        } else {
            (1.5707964 * (1.0 - (step - 22.0) / 4.0), 3.1415927)
        };
        let to = Vec3::new(x, 3.1415927, z);
        if right {
            turn + (to - turn) * amount
        } else {
            Vec3::from_array([0, 1, 2].map(|axis| rot_lerp(amount, turn[axis], to[axis])))
        }
    }

    /// A leg's `xRot`, which is `x` upright.
    pub fn leg(self, x: f32, right: bool, walk_pos: f32) -> f32 {
        let phase = if right { 0.0 } else { 3.1415927 };
        let kick = 0.3 * mth_cos(walk_pos * 0.33333334 + phase);
        x + (kick - x) * self.amount
    }

    /// Not Enough Animations' leg of who crawls, the same way.
    pub fn crawling_leg(self, turn: Vec3, right: bool, walk_pos: f32) -> Vec3 {
        let (phase, out) = if right {
            (0.0, 0.1507964)
        } else {
            (3.1415927, -0.1507964)
        };
        let push = 0.15 * mth_cos(walk_pos * 2.5 * 0.33333334 + phase);
        Vec3::new(turn.x + (push - turn.x) * self.amount, turn.y, out)
    }
}

/// `HumanoidModel.rotlerpRad`: the short way round.
fn rot_lerp(amount: f32, from: f32, to: f32) -> f32 {
    let mut way = (to - from) % 6.2831855;
    if way < -3.1415927 {
        way += 6.2831855;
    }
    if way >= 3.1415927 {
        way -= 6.2831855;
    }
    from + amount * way
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(amount: f32) -> SwimPose {
        SwimPose {
            amount,
            visually_swimming: true,
            in_water: false,
        }
    }

    #[test]
    fn it_lies_down_in_twelve_ticks_and_gets_up_again() {
        let mut swim = SwimAmount::default();
        assert_eq!(swim.pose(1.0, true, true), None);
        for _ in 0..12 {
            swim.tick(true);
        }
        assert_eq!(swim.pose(1.0, true, true).unwrap().amount, 1.0);
        swim.tick(false);
        assert!(swim.pose(0.5, false, true).unwrap().amount < 1.0);
        for _ in 0..12 {
            swim.tick(false);
        }
        assert_eq!(swim.pose(1.0, false, true), None);
    }

    #[test]
    fn a_crawler_lies_along_the_ground_with_its_head_ahead() {
        let lean = pose(1.0).lean(30.0);
        // The model stands on the origin: its head, then its feet.
        let head = lean.transform_point3(Vec3::new(0.0, 1.8, 0.0));
        let feet = lean.transform_point3(Vec3::ZERO);
        assert!((head.y - feet.y).abs() < 1.0e-5);
        assert!((feet.y - 0.3).abs() < 1.0e-5);
        assert!((head.z + 0.8).abs() < 1.0e-5 && (feet.z - 1.0).abs() < 1.0e-5);
    }

    #[test]
    fn the_arms_stroke_together_and_meet_over_the_head() {
        for step in [0.0, 13.9, 14.0, 21.9, 22.0, 25.9] {
            let right = pose(1.0).arm(Vec3::ZERO, true, step, false);
            let left = pose(1.0).arm(Vec3::ZERO, false, step, false);
            assert!(
                (mth_cos(right.z) - mth_cos(left.z)).abs() < 1.0e-3,
                "{step}"
            );
            assert!((right.x - left.x).abs() < 1.0e-5, "{step}");
        }
        let kept = Vec3::new(1.0, 0.2, 0.3);
        assert_eq!(pose(1.0).arm(kept, true, 5.0, true), kept);
    }
}
