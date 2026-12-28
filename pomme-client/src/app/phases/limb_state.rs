//! What Not Enough Animations keeps of each player from tick to tick: where
//! its limbs were, so that they glide from pose to pose, and what it held.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use glam::Vec3;
use pomme_registry::builtin::ItemKind;
use uuid::Uuid;

/// `Config.animationSmoothingSpeed`: how much of the way is left after a tick.
const LEFT_AFTER_A_TICK: f32 = 0.2;
/// `ItemSwapAnimation`'s.
const SWAP_TICKS: u8 = 10;

type Turns = [Vec3; 4];
/// What the main hand and the other hold.
type Hands = [Option<ItemKind>; 2];

struct Kept {
    /// The last tick the player was drawn in.
    tick: u64,
    prev: Turns,
    turns: Turns,
    shown: Turns,
    hands: Hands,
    swap: u8,
}

/// The players drawn in this tick or the last.
#[derive(Default)]
pub struct LimbStates(HashMap<Uuid, Kept>);

impl LimbStates {
    /// Forgets who wasn't drawn: its limbs start where they are to be, as
    /// `PlayerTransformer.interpolate` has it after a missed tick.
    pub fn start_frame(&mut self, tick: u64) {
        self.0.retain(|_, kept| tick.abs_diff(kept.tick) <= 1);
    }

    /// `ItemSwapAnimation.isValid`: how far the hands are from the swap of
    /// what they hold, if that is going on.
    pub fn swap(
        &mut self,
        player: Uuid,
        tick: u64,
        hands: Hands,
        partial_tick: f32,
    ) -> Option<f32> {
        let kept = self.0.get_mut(&player)?;
        if kept.tick != tick {
            let [main, off] = hands;
            if main != off && kept.hands == [off, main] {
                kept.swap = SWAP_TICKS;
            }
            kept.hands = hands;
            kept.swap = kept.swap.saturating_sub(1);
        }
        let way = |ticks: u8| -f32::from(ticks) / f32::from(SWAP_TICKS);
        let (from, to) = (way(kept.swap + 1), way(kept.swap));
        (kept.swap > 0).then_some(from + (to - from) * partial_tick)
    }

    /// `PlayerTransformer.updateModel`: what shows of limbs that are to be at
    /// `target`. Once a frame for each player, after [`Self::swap`].
    pub fn smooth(
        &mut self,
        player: Uuid,
        tick: u64,
        hands: Hands,
        target: Turns,
        partial_tick: f32,
    ) -> Turns {
        let target = target.map(|turn| if turn.is_finite() { turn } else { Vec3::ZERO });
        let kept = self.0.entry(player).or_insert(Kept {
            tick,
            prev: target,
            turns: target,
            shown: target,
            hands,
            swap: 0,
        });
        if kept.tick != tick {
            kept.tick = tick;
            kept.prev = kept.shown;
            kept.turns = each(target, kept.shown, LEFT_AFTER_A_TICK);
        }
        kept.shown = each(kept.prev, kept.turns, partial_tick);
        kept.shown
    }
}

/// `AnimationUtil.lerpAngle`: `by` of the shorter way round.
fn turned(from: f32, to: f32, by: f32) -> f32 {
    let wrap = |turn: f32| {
        if (-PI..=PI).contains(&turn) {
            turn
        } else {
            (turn + PI).rem_euclid(TAU) - PI
        }
    };
    wrap(from + wrap(to - from) * by)
}

fn each(from: Turns, to: Turns, by: f32) -> Turns {
    std::array::from_fn(|limb| {
        let (from, to) = (from[limb], to[limb]);
        Vec3::new(
            turned(from.x, to.x, by),
            turned(from.y, to.y, by),
            turned(from.z, to.z, by),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALEX: Uuid = Uuid::from_u128(1);
    const NONE: Hands = [None; 2];

    #[test]
    fn limbs_glide_to_a_new_pose_and_start_in_one_after_a_gap() {
        let mut states = LimbStates::default();
        let at = |x| [Vec3::new(x, 0.0, 0.0); 4];
        assert_eq!(states.smooth(ALEX, 5, NONE, at(0.0), 0.5)[0].x, 0.0);
        assert_eq!(states.smooth(ALEX, 6, NONE, at(-1.0), 0.0)[0].x, 0.0);
        let halfway = states.smooth(ALEX, 6, NONE, at(-1.0), 0.5)[0].x;
        assert!((halfway + 0.4).abs() < 1e-5, "{halfway}");
        let end = states.smooth(ALEX, 6, NONE, at(-1.0), 1.0)[0].x;
        assert!((end + 0.8).abs() < 1e-5, "{end}");
        states.start_frame(9);
        assert_eq!(states.smooth(ALEX, 9, NONE, at(-1.0), 0.0)[0].x, -1.0);
        assert_eq!(states.smooth(ALEX, 9, NONE, at(f32::NAN), 0.0)[0].x, -1.0);
    }

    #[test]
    fn hands_come_together_when_they_swap_what_they_hold() {
        let mut states = LimbStates::default();
        let sword = Some(ItemKind::DiamondSword);
        let mut tick = |tick, hands| {
            let swap = states.swap(ALEX, tick, hands, 0.0);
            states.smooth(ALEX, tick, hands, [Vec3::ZERO; 4], 0.0);
            swap
        };
        assert_eq!(tick(1, [sword, None]), None);
        assert_eq!(tick(2, [sword, None]), None);
        assert_eq!(tick(3, [None, sword]), Some(-1.0));
        assert_eq!(tick(3, [None, sword]), Some(-1.0));
        assert_eq!(tick(4, [None, sword]), Some(-0.9));
        for past in 5..12 {
            assert!(tick(past, [None, sword]).is_some());
        }
        assert_eq!(tick(12, [None, sword]), None);
        assert_eq!(tick(13, [Some(ItemKind::Apple), sword]), None);
    }
}
