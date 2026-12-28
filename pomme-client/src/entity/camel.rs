//! The client half of `Camel`: sitting, standing up and dashing.

use super::MetaValue;

/// `Camel.DASH_COOLDOWN_TICKS`.
const DASH_COOLDOWN: i32 = 55;
/// `Camel.SITTING_HEIGHT_DIFFERENCE`.
pub const SITTING_HEIGHT_DIFFERENCE: f32 = 1.43;
const SITTING_DOWN_TICKS: i64 = 40;
const STANDING_UP_TICKS: i64 = 52;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CamelSim {
    /// `LAST_POSE_CHANGE_TICK`: the game time it last sat down, negated, or
    /// stood up.
    last_pose_change: i64,
    /// `getPoseTime` at the last tick.
    pose_time: i64,
    dashing: bool,
    dash_cooldown: i32,
    idle_timeout: i32,
    ticked: bool,
    pub sit_start: Option<i64>,
    pub sit_pose_start: Option<i64>,
    pub sit_up_start: Option<i64>,
    pub idle_start: Option<i64>,
    pub dash_start: Option<i64>,
}

fn run_when(clock: &mut Option<i64>, on: bool, tick: i64) {
    *clock = on.then(|| clock.unwrap_or(tick));
}

impl CamelSim {
    /// `defineSynchedData`, in the native numbering.
    pub(super) fn apply_data(&mut self, index: u8, value: MetaValue) {
        match (index, value) {
            (19, MetaValue::Bool(on)) => {
                self.dashing = on;
                // `onSyncedDataUpdated`, which a new camel's data skips.
                if self.ticked && self.dash_cooldown == 0 {
                    self.dash_cooldown = DASH_COOLDOWN;
                }
            }
            (20, MetaValue::Long(tick)) => self.last_pose_change = tick,
            _ => {}
        }
    }

    /// `isCamelSitting`.
    pub fn is_sitting(&self) -> bool {
        self.last_pose_change < 0
    }

    /// `isInPoseTransition`.
    fn is_changing_pose(&self) -> bool {
        self.pose_time
            < if self.is_sitting() {
                SITTING_DOWN_TICKS
            } else {
                STANDING_UP_TICKS
            }
    }

    /// `standUp`, by its rider's client.
    pub(super) fn stand_up(&mut self) {
        if self.is_sitting() && !self.is_changing_pose() {
            self.last_pose_change = self
                .last_pose_change
                .saturating_abs()
                .saturating_add(self.pose_time);
            self.pose_time = 0;
        }
    }

    /// `executeRidersJump`.
    pub(super) fn dash(&mut self) {
        self.dash_cooldown = DASH_COOLDOWN;
        self.dashing = true;
    }

    /// `refuseToMove`.
    pub fn refuses_to_move(&self) -> bool {
        self.is_sitting() || self.is_changing_pose()
    }

    /// Whether `updateWalkAnimation` stops its legs.
    pub fn legs_rest(&self) -> bool {
        self.is_sitting() || self.dash_start.is_some()
    }

    /// `getJumpCooldown` for a frame `partial` ticks on.
    pub fn jump_cooldown(&self, partial: f32) -> f32 {
        (self.dash_cooldown as f32 - partial).max(0.0)
    }

    /// The camel's part of `tick`, `landed` being on the ground, in a liquid
    /// or in a vehicle. The clocks start at `tick`.
    pub(super) fn tick(&mut self, tick: i64, game_time: i64, landed: bool) {
        self.ticked = true;
        self.pose_time = game_time.saturating_sub(self.last_pose_change.saturating_abs());
        if self.dashing && self.dash_cooldown < 50 && landed {
            self.dashing = false;
        }
        self.dash_cooldown = (self.dash_cooldown - 1).max(0);
        // `setupAnimationStates`.
        if self.idle_timeout <= 0 {
            self.idle_timeout = fastrand::i32(80..120);
            self.idle_start = Some(tick);
        } else {
            self.idle_timeout -= 1;
        }
        let sitting = self.is_sitting();
        let looks_sitting = (self.pose_time < 0) != sitting;
        let going_down = sitting && (0..SITTING_DOWN_TICKS).contains(&self.pose_time);
        let getting_up = self.is_changing_pose() && self.pose_time >= 0;
        run_when(&mut self.sit_start, looks_sitting && going_down, tick);
        run_when(&mut self.sit_pose_start, looks_sitting && !going_down, tick);
        run_when(&mut self.sit_up_start, !looks_sitting && getting_up, tick);
        run_when(&mut self.dash_start, !looks_sitting && self.dashing, tick);
    }

    /// `getBodyAnchorAnimationYOffset`: how high a rider sits, the one in
    /// `front` or not, above the feet of a camel `height` tall standing up.
    pub fn seat_height(&self, front: bool, partial: f32, height: f32, is_baby: bool) -> f32 {
        let (scale, above) = if is_baby {
            (0.6, 0.09375)
        } else {
            (1.0, 0.375)
        };
        let lowered = SITTING_HEIGHT_DIFFERENCE * scale;
        let left = 0.2 * scale;
        let sitting = self.is_sitting();
        let mut seat = height - above;
        if sitting {
            seat -= lowered;
        }
        if !self.is_changing_pose() {
            return if sitting { seat + left } else { seat };
        }
        let (ticks, first, share) = match (sitting, front) {
            (true, true) => (40.0, 28.0, 0.5),
            (true, false) => (40.0, 28.0, 0.1),
            (false, true) => (52.0, 24.0, 0.6),
            (false, false) => (52.0, 32.0, 0.35),
        };
        let time = (self.pose_time as f32 + partial).clamp(0.0, ticks);
        let turn = lowered - share * (lowered - left);
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let early = time < first;
        let done = if early {
            time / first
        } else {
            (time - first) / (ticks - first)
        };
        seat + match (sitting, early) {
            (true, true) => lerp(lowered, turn, done),
            (true, false) => lerp(turn, left, done),
            (false, true) => lerp(left - lowered, left - turn, done),
            (false, false) => lerp(left - turn, 0.0, done),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camel(last_pose_change: i64, game_time: i64) -> CamelSim {
        let mut camel = CamelSim::default();
        camel.apply_data(20, MetaValue::Long(last_pose_change));
        camel.tick(7, game_time, true);
        camel
    }

    #[test]
    fn it_sits_down_stays_and_gets_up() {
        let down = camel(-100, 110);
        assert_eq!((down.sit_start, down.sit_pose_start), (Some(7), None));
        let sat = camel(-100, 140);
        assert_eq!((sat.sit_start, sat.sit_pose_start), (None, Some(7)));
        let up = camel(100, 110);
        assert_eq!((up.sit_up_start, up.sit_pose_start), (Some(7), None));
        assert!(up.refuses_to_move() && !up.is_sitting());
        assert!(!camel(100, 152).refuses_to_move());
    }

    #[test]
    fn a_seat_goes_down_and_up_without_a_jump() {
        for front in [true, false] {
            let at = |change, time| camel(change, time).seat_height(front, 0.0, 2.375, false);
            assert!((at(-100, 100) - 2.0).abs() < 1.0e-4);
            assert!((at(-100, 140) - 0.77).abs() < 1.0e-4);
            assert!((at(100, 100) - 0.77).abs() < 1.0e-4);
            assert!((at(100, 152) - 2.0).abs() < 1.0e-4);
            for change in [-100, 100] {
                for time in 100..160 {
                    assert!((at(change, time) - at(change, time + 1)).abs() < 0.12);
                }
            }
        }
    }

    #[test]
    fn a_dash_lowers_the_head_until_it_may_dash_again() {
        let mut camel = camel(0, 1000);
        camel.apply_data(19, MetaValue::Bool(true));
        assert_eq!(camel.jump_cooldown(0.0), 55.0);
        camel.tick(8, 1001, true);
        assert!(camel.dash_start.is_some() && camel.legs_rest());
        for tick in 0..60 {
            camel.tick(9 + tick, 1002 + tick, true);
        }
        assert_eq!((camel.jump_cooldown(0.0), camel.dash_start), (0.0, None));
    }

    #[test]
    fn any_tick_from_a_server_is_fine() {
        for change in [i64::MIN, i64::MAX, -1, 0] {
            for time in [i64::MIN, 0, i64::MAX] {
                let camel = camel(change, time);
                assert!(camel.seat_height(true, 1.0, 2.375, false).is_finite());
            }
        }
    }
}
