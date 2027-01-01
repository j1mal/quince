//! The client half of `Frog`: which of its animations play, since when.

const POSE_LONG_JUMPING: u32 = 6;
const POSE_CROAKING: u32 = 8;
const POSE_USING_TONGUE: u32 = 9;

/// Start ticks are the frog's `tickCount` when each `AnimationState` started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrogSim {
    pub jump_start: Option<u32>,
    pub croak_start: Option<u32>,
    pub tongue_start: Option<u32>,
    pub swim_idle_start: Option<u32>,
}

impl FrogSim {
    /// `onSyncedDataUpdated(DATA_POSE)`.
    pub fn set_pose(&mut self, pose: u32, tick_count: u32) {
        let clock = |of: u32| (pose == of).then_some(tick_count);
        self.jump_start = clock(POSE_LONG_JUMPING);
        self.croak_start = clock(POSE_CROAKING);
        self.tongue_start = clock(POSE_USING_TONGUE);
    }

    /// `tick`: floating still in the water.
    pub fn tick(&mut self, in_water: bool, walk_speed: f32, tick_count: u32) {
        // `WalkAnimationState.isMoving`.
        let floats = in_water && walk_speed <= 1.0e-5;
        self.swim_idle_start = floats.then(|| self.swim_idle_start.unwrap_or(tick_count));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pose_plays_its_own_animation_and_ends_the_others() {
        let mut frog = FrogSim::default();
        frog.set_pose(POSE_CROAKING, 5);
        assert_eq!(frog.croak_start, Some(5));
        frog.set_pose(POSE_USING_TONGUE, 9);
        assert_eq!((frog.croak_start, frog.tongue_start), (None, Some(9)));
        frog.set_pose(0, 12);
        assert_eq!(frog, FrogSim::default());
    }

    #[test]
    fn it_floats_only_while_still_in_water() {
        let mut frog = FrogSim::default();
        frog.tick(true, 0.0, 3);
        frog.tick(true, 0.0, 4);
        assert_eq!(frog.swim_idle_start, Some(3));
        frog.tick(true, 0.5, 5);
        assert_eq!(frog.swim_idle_start, None);
    }
}
