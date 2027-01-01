//! A mod's mount that flies where its rider points: Dragon Mounts' dragon.
//! `flight` under `mounts` in `modded/compat/<mod>.json` gives its numbers
//! (docs/modded/entities.md).

use glam::{DVec3, dvec3};
use serde::Deserialize;

use super::components::LookDirection;
use super::modded_mount::Keys;
use super::mount::Rider;
use crate::physics::aabb::Aabb;
use crate::physics::block_shape::CollisionContext;
use crate::physics::collision::{CollisionWorld, no_collision};
use crate::physics::movement::{DEG_TO_RAD, mth_cos, mth_sin};

/// How it grows, and what its mod's client does while it is ridden.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flight {
    /// Its speed in the air until the server tells of another, which it does
    /// only once something has asked for the attribute.
    pub(super) speed: f64,
    /// The data entry of its age in ticks, below zero while it grows.
    age: u8,
    /// How long it grows.
    growth: i32,
    /// The share of its full size it hatches with.
    hatched: f32,
    /// How far above its back, and how far before its middle, a rider sits
    /// (`getPassengersRidingOffset`, `positionRider`).
    above: f32,
    ahead: f32,
    /// How many degrees it turns to its rider's way each tick, and the share
    /// of their pitch it takes.
    turn: f32,
    pitch: f32,
    /// The height of a step it takes when it is grown.
    step: f32,
    /// How close to the ground, by its size, it lands.
    clearance: f32,
    /// How much further back and up the camera is from behind.
    pub camera_back: f32,
    pub camera_up: f32,
    /// What the rider reads about the keys a while after mounting: the jump
    /// and the descend key.
    pub hint: String,
}

/// What it keeps between ticks.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Flying {
    /// `isFlying` and `isNearGround`.
    flying: bool,
    near_ground: bool,
    age: u32,
    /// How long it has beaten its wings as fast as a hovering one does, and
    /// how much of that in the last tick.
    beaten: f32,
    beat: f32,
}

/// Its look and its push this tick.
pub(super) struct Flown {
    pub look: LookDirection,
    /// The speed it gains if it flies; else `forward` is its input on the
    /// ground.
    pub push: Option<DVec3>,
    pub forward: f32,
    pub lifts_off: bool,
    pub step: f32,
}

impl Flight {
    pub(super) fn age_entry(&self) -> u8 {
        self.age
    }

    /// How much of its growth is ahead of it, in 255ths, rounded up so that
    /// only a grown one has none.
    pub(super) fn young(&self, age: i32) -> u8 {
        let left = f64::from(age).min(0.0) / -f64::from(self.growth.max(1));
        (left * 255.0).ceil().clamp(0.0, 255.0) as u8
    }

    /// `getScale`.
    pub(super) fn scale(&self, young: u8) -> f32 {
        self.hatched + (1.0 - self.hatched) * grown(young)
    }

    /// Where its rider sits, from its feet, `tall` being its height.
    pub(super) fn seat(&self, young: u8, tall: f32, y_rot: f32) -> DVec3 {
        let yaw = y_rot * DEG_TO_RAD;
        let ahead = self.ahead * self.scale(young);
        dvec3(
            f64::from(-mth_sin(yaw) * ahead),
            f64::from(tall + self.above),
            f64::from(mth_cos(yaw) * ahead),
        )
    }

    /// `getRiddenInput` and `tickRidden`. `look` is its own.
    pub(super) fn steer(
        &self,
        now: Flying,
        young: u8,
        look: LookDirection,
        rider: &Rider,
        keys: Keys,
        speed: f32,
    ) -> Flown {
        let forward = (rider.forward.abs() + rider.strafe.abs()).min(1.0);
        let mut heading = rider.look.y_rot_deg();
        if forward > 0.0 {
            heading += rider.forward.atan2(rider.strafe).to_degrees() - 90.0;
        }
        let y_rot = look.y_rot_deg();
        let turn = super::wrap_degrees(heading - y_rot).clamp(-self.turn, self.turn);
        let look = LookDirection::new(y_rot + turn, rider.look.x_rot_deg() * self.pitch);
        let push = now.flying.then(|| {
            let up = match keys {
                Keys { jump: true, .. } => 1.0,
                Keys { descend: true, .. } => -1.0,
                _ => 0.0,
            };
            push(forward, up, speed, look.y_rot_deg())
        });
        Flown {
            look,
            push,
            forward: forward * speed,
            lifts_off: !now.flying && can_fly(young) && keys.jump,
            step: (self.step * grown(young)).max(1.0),
        }
    }
}

/// `getAgeProgress`.
fn grown(young: u8) -> f32 {
    1.0 - f32::from(young) / 255.0
}

/// A hatchling can't.
fn can_fly(young: u8) -> bool {
    grown(young) >= 0.5
}

/// `moveRelative` of an input that `getRiddenInput` has already given its
/// speed once.
fn push(forward: f32, up: f32, speed: f32, y_rot: f32) -> DVec3 {
    let input = dvec3(0.0, f64::from(up), f64::from(forward)) * f64::from(speed);
    if input.length_squared() < 1.0e-7 {
        return DVec3::ZERO;
    }
    let push = input.clamp_length_max(1.0) * f64::from(speed);
    let yaw = y_rot * DEG_TO_RAD;
    let (sin, cos) = (f64::from(mth_sin(yaw)), f64::from(mth_cos(yaw)));
    dvec3(-push.z * sin, push.y, push.z * cos)
}

impl Flying {
    pub(super) fn is_flying(&self) -> bool {
        self.flying
    }

    /// How far into its recorded flight it is, if it flies.
    pub(super) fn beating(&self, partial: f32) -> Option<f32> {
        let beaten = self.beaten - self.beat * (1.0 - partial);
        self.flying.then_some(beaten)
    }

    /// `DragonAnimator.tick`: the wings beat half as fast at speed. `moved`
    /// is how far it went sideways in this tick.
    pub(super) fn beat(&mut self, moved: f32) {
        self.beat = 1.0 - (moved * moved / 0.05).clamp(0.0, 1.0) * 0.5;
        // No recording is longer, nor does it repeat unevenly after so long.
        self.beaten = (self.beaten + self.beat) % 1.0e5;
    }

    /// The rest of `travel` in the air: it hovers, and slows.
    pub(super) fn hover(&self, velocity: &mut DVec3) {
        if velocity.length_squared() < f64::from(0.1_f32) {
            velocity.y += f64::from(self.age as f32 / 4.0).sin() * 0.03;
        }
        *velocity *= f64::from(0.9_f32);
    }

    /// The rest of its `tick`, once it has moved: whether it flies now.
    pub(super) fn after(
        &mut self,
        flight: &Flight,
        young: u8,
        feet: DVec3,
        [on_ground, in_water]: [bool; 2],
        world: CollisionWorld<'_>,
    ) {
        self.age = self.age.wrapping_add(1);
        let down = f64::from(flight.clearance * flight.scale(young));
        let column = Aabb::new(feet - dvec3(0.0, down, 0.0), feet);
        let clear = || no_collision(world, &column, &CollisionContext::position(feet.y));
        self.near_ground = on_ground || !clear();
        self.flying = if self.flying {
            !on_ground
        } else {
            can_fly(young) && !in_water && !self.near_ground
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::modded_mount::of_file;

    fn flight() -> &'static Flight {
        let spec = of_file("dragonmounts", "dragonmounts:dragon");
        spec.flight.as_ref().unwrap()
    }

    fn rider(yaw: f32, forward: f32, strafe: f32) -> Rider {
        Rider {
            look: LookDirection::new(yaw, 20.0),
            strafe,
            forward,
            sprinting: false,
        }
    }

    const IDLE: Keys = Keys {
        jump: false,
        sneak: false,
        descend: false,
    };
    const ALOFT: Flying = Flying {
        flying: true,
        near_ground: false,
        age: 0,
        beaten: 0.0,
        beat: 0.0,
    };

    #[test]
    fn it_grows_from_a_third_of_its_size() {
        let flight = flight();
        assert_eq!(flight.young(0), 0);
        assert_eq!(flight.young(6000), 0);
        assert_eq!(flight.young(-1), 1);
        assert_eq!(flight.young(-72000), 255);
        assert_eq!(flight.young(i32::MIN), 255);
        assert_eq!(flight.scale(0), 1.0);
        assert!((flight.scale(255) - 0.33).abs() < 1.0e-6);
        assert!(can_fly(flight.young(-30000)) && !can_fly(flight.young(-40000)));
    }

    #[test]
    fn it_turns_slowly_to_where_its_rider_goes() {
        let south = LookDirection::new(0.0, 0.0);
        let steer = |rider| flight().steer(ALOFT, 0, south, &rider, IDLE, 0.32);
        assert_eq!(steer(rider(2.0, 0.98, 0.0)).look.y_rot_deg(), 2.0);
        assert_eq!(steer(rider(90.0, 0.98, 0.0)).look.y_rot_deg(), 4.0);
        // Left.
        assert_eq!(steer(rider(0.0, 0.0, 0.98)).look.y_rot_deg(), -4.0);
        assert!((steer(rider(0.0, 0.0, 0.0)).look.x_rot_deg() - 13.6).abs() < 1.0e-4);
    }

    #[test]
    fn it_climbs_and_sinks_by_key_only_in_the_air() {
        let south = LookDirection::new(0.0, 0.0);
        let steer = |now, young, jump, descend| {
            let keys = Keys {
                jump,
                descend,
                ..IDLE
            };
            flight().steer(now, young, south, &rider(0.0, 0.0, 0.0), keys, 0.32)
        };
        let squared = f64::from(0.32_f32).powi(2);
        let up = steer(ALOFT, 0, true, true);
        assert!((up.push.unwrap().y - squared).abs() < 1.0e-9 && !up.lifts_off);
        let down = steer(ALOFT, 0, false, true);
        assert!((down.push.unwrap().y + squared).abs() < 1.0e-9);
        let ground = steer(Flying::default(), 0, true, false);
        assert!(ground.push.is_none() && ground.lifts_off);
        assert!(!steer(Flying::default(), 200, true, false).lifts_off);
    }

    #[test]
    fn its_wings_beat_slower_at_speed() {
        let mut flying = ALOFT;
        flying.beat(0.0);
        assert_eq!(flying.beating(1.0), Some(1.0));
        flying.beat(0.8);
        assert_eq!(
            (flying.beating(0.0), flying.beating(1.0)),
            (Some(1.0), Some(1.5))
        );
        assert_eq!(Flying::default().beating(1.0), None);
    }

    #[test]
    fn a_rider_sits_ahead_of_its_middle() {
        let seat = flight().seat(0, 2.75, 90.0);
        assert!((seat - dvec3(-1.0, 2.575, 0.0)).length() < 1.0e-3, "{seat}");
    }
}
