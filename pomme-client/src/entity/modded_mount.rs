//! Mobs of mods that players steer: the Aether's moas and winged animals.
//! `mounts` in `modded/compat/<mod>.json` gives their numbers
//! (docs/modded/entities.md); `entity/mount.rs` moves them as it does a horse.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use pomme_registry::builtin::EntityKind;
use serde::Deserialize;

use super::LivingEntity;
use super::components::LookDirection;
use super::dimensions::EntityDimensions;
use super::mount::{MountSim, Ride, Rider, tick_modded};
use super::non_living::NonLivingEntity;
use crate::attribute::AttributeKind;
use crate::physics::aabb::Aabb;
use crate::physics::collision::CollisionWorld;
use crate::world::block::BlockTags;

/// Where the translation puts [`State::pack`]. No entity's own data gets
/// there.
pub const STATE_INDEX: u8 = 0xFC;
/// `Player.getMyRidingOffset` of 1.20.1 and the player's `VEHICLE` attachment
/// since, which together lift a rider's old seat to a new one.
const OLD_SEAT: f32 = 0.6 - 0.35;

/// One type's numbers. Its data is numbered as with no other mod there.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    /// The data entry saying it is saddled.
    saddle: u8,
    /// The one saying it sits, and so stays.
    sitting: Option<u8>,
    /// `getPassengersRidingOffset`, unless it is vanilla's.
    seat: Option<f32>,
    /// What its speed attribute is multiplied by, unless its breed says.
    #[serde(default)]
    speed: f64,
    breeds: Option<Breeds>,
    /// The share of its speed it has in the air (`getFlyingSpeed`).
    air: f32,
    jump: f64,
    ground_jump: Option<f64>,
    flaps: Option<Flaps>,
    /// The fastest it falls unless its rider sneaks.
    fall: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Breeds {
    data: u8,
    speeds: BTreeMap<String, f64>,
    other: f64,
    gathering: Option<Gathering>,
}

/// A breed that flies faster the longer it flies straight (Lost Aether
/// Content's `LCMoa`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gathering {
    breed: String,
    /// The part of its speed it has to gather.
    speed: f32,
}

/// Jumps in the air.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Flaps {
    /// The data entry of how many are left, all of them on the ground.
    left: u8,
    /// The ticks from one to the next.
    every: u32,
}

/// The messages a mod's client sends while steering.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tells {
    channel: String,
    /// Says the jump key went down or up, as a field of the player's.
    jumping: Field,
    /// Asks for the ridden mount's step height.
    step_height: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Field {
    message: u8,
    name: String,
}

/// A mod message: its channel and body.
pub type Message = (String, Vec<u8>);

impl Tells {
    pub fn jumping(&self, player: i32, jumping: bool) -> Message {
        /// Nitrogen's `INBTSynchable.Type.BOOLEAN`.
        const BOOLEAN: i32 = 3;
        let mut body = vec![self.jumping.message];
        body.extend_from_slice(&player.to_be_bytes());
        pomme_protocol::wire::write_utf(&mut body, &self.jumping.name);
        body.extend_from_slice(&BOOLEAN.to_be_bytes());
        body.extend_from_slice(&[1, u8::from(jumping)]);
        (self.channel.clone(), body)
    }

    pub fn step_height(&self, mount: i32) -> Message {
        let mut body = vec![self.step_height];
        body.extend_from_slice(&mount.to_be_bytes());
        (self.channel.clone(), body)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    tells: Option<Tells>,
    animals: HashMap<String, Spec>,
}

static SECTIONS: LazyLock<Vec<Section>> =
    LazyLock::new(|| crate::ui::pack_tooltips::sections("mounts").collect());

pub fn of_type(name: &str) -> Option<&'static Spec> {
    SECTIONS.iter().find_map(|s| s.animals.get(name))
}

/// What the mod of `name` hears of its rider.
pub fn tells(name: &str) -> Option<&'static Tells> {
    let own = SECTIONS.iter().find(|s| s.animals.contains_key(name))?;
    own.tells.as_ref()
}

/// What a mount's synced data says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    saddled: bool,
    sitting: bool,
    left: u8,
    /// Its breed's place among [`Breeds::speeds`], from 1.
    breed: u8,
}

impl State {
    /// `data` gives an entry by its number with no other mod there.
    pub fn read<'a>(spec: &Spec, data: impl Fn(u8) -> Option<&'a [u8]>) -> Self {
        let flag = |index| data(index).is_some_and(|value| value == [1]);
        let left = spec.flaps.as_ref().and_then(|flaps| data(flaps.left));
        let breed = spec.breeds.as_ref().and_then(|breeds| {
            // A string of under 128 bytes: its length and itself.
            let name = data(breeds.data)?.get(1..)?;
            let place = breeds.speeds.keys().position(|b| b.as_bytes() == name)?;
            u8::try_from(place + 1).ok()
        });
        Self {
            saddled: flag(spec.saddle),
            sitting: spec.sitting.is_some_and(flag),
            // A varint of one byte.
            left: match left {
                Some(&[left]) if left < 0x80 => left,
                _ => 0,
            },
            breed: breed.unwrap_or(0),
        }
    }

    pub fn pack(self) -> i32 {
        let flags = u8::from(self.saddled) | u8::from(self.sitting) << 1;
        i32::from_le_bytes([flags, self.left, self.breed, 0])
    }

    fn unpack(packed: i32) -> Self {
        let [flags, left, breed, _] = packed.to_le_bytes();
        Self {
            saddled: flags & 1 != 0,
            sitting: flags & 2 != 0,
            left,
            breed,
        }
    }
}

/// A mob a player may steer, and what it keeps between ticks.
#[derive(Clone, Debug)]
pub struct ModdedMount {
    spec: &'static Spec,
    state: State,
    /// `getMaxJumps`, as far as the server has told, and those left.
    most: u8,
    left: u8,
    cooldown: u32,
    /// How much of [`Gathering::speed`] it has gathered.
    gathered: f32,
    /// `getPlayerJumped` and `isMountJumping`.
    jumped: bool,
    jumping: bool,
    /// The player steered it this tick, so nothing else moves it.
    steered: bool,
    /// What [`super::mount`] keeps of it.
    sim: MountSim,
}

impl ModdedMount {
    pub fn new(spec: &'static Spec) -> Self {
        Self {
            spec,
            state: State::default(),
            most: 0,
            left: 0,
            cooldown: 0,
            gathered: 0.0,
            jumped: false,
            jumping: false,
            steered: false,
            sim: MountSim::default(),
        }
    }

    /// Takes the entry at [`STATE_INDEX`].
    pub fn apply(&mut self, packed: i32, on_ground: bool) {
        self.state = State::unpack(packed);
        let left = self.state.left;
        self.most = if on_ground { left } else { self.most.max(left) };
    }

    pub fn is_saddled(&self) -> bool {
        self.state.saddled
    }

    /// Whether the player steered it since the last call.
    pub(super) fn take_steered(&mut self) -> bool {
        std::mem::take(&mut self.steered)
    }

    /// Its breed and the speed that has.
    fn breed(&self) -> Option<(&'static String, f64)> {
        let place = usize::from(self.state.breed).checked_sub(1)?;
        let speeds = &self.spec.breeds.as_ref()?.speeds;
        speeds.iter().nth(place).map(|(name, speed)| (name, *speed))
    }

    /// `getSteeringSpeed`.
    fn speed(&self, attribute: f64) -> f32 {
        let breeds = self.spec.breeds.as_ref();
        let other = breeds.map_or(self.spec.speed, |breeds| breeds.other);
        let share = self.breed().map_or(other, |(_, speed)| speed);
        (attribute * share) as f32
    }

    /// `getFlyingSpeed`.
    fn air_speed(&self, speed: f32) -> f32 {
        let missing = self
            .gathering()
            .map_or(0.0, |gathering| gathering.speed * (1.0 - self.gathered));
        (speed - missing) * self.spec.air
    }

    fn gathering(&self) -> Option<&'static Gathering> {
        let gathering = self.spec.breeds.as_ref()?.gathering.as_ref()?;
        (*self.breed()?.0 == gathering.breed).then_some(gathering)
    }

    /// `LCMoa.serverTick`, which despite its name is the client's: `turned`
    /// degrees and `walked` blocks since the last.
    fn gather(&mut self, rider: &Rider, turned: f32, walked: f32, on_ground: bool) {
        if self.gathering().is_none() {
            self.gathered = 0.0;
            return;
        }
        // `walkDist` grows by 0.6 a block.
        let stuck = on_ground && walked * 0.6 < 0.08;
        let ahead = rider.forward > 0.0;
        let turned = turned.abs().to_radians();
        let change = if turned == 0.0 && ahead && !stuck {
            let gain = if rider.strafe == 0.0 { 0.005 } else { 0.003 };
            if on_ground { gain * 0.2 } else { gain }
        } else if !ahead || stuck {
            -0.06
        } else if turned < 0.06 {
            -0.012
        } else {
            turned * -0.72
        };
        self.gathered = (self.gathered + change).clamp(0.0, 1.0);
    }

    fn can_jump(&self) -> bool {
        match self.spec.flaps {
            Some(_) => self.left > 0 && self.cooldown == 0,
            None => self.state.saddled,
        }
    }

    /// `MountableMob.tick` and `riderTick`: before the mount moves.
    fn before(&mut self, jump_key: bool, on_ground: bool) {
        if self.jumped && !self.jumping && self.can_jump() {
            // `onJump`.
            if let Some(flaps) = &self.spec.flaps {
                self.cooldown = flaps.every;
                if !on_ground {
                    self.left = self.left.saturating_sub(1);
                }
            }
            self.jumping = true;
            self.jumped = false;
        }
        if on_ground {
            self.jumped = false;
            self.jumping = false;
        }
        self.jumped |= jump_key && !self.jumping;
    }

    /// The speed upwards a jump begins with, if one does.
    fn jump(&self, on_ground: bool) -> Option<f64> {
        let spec = self.spec;
        let strength = match spec.ground_jump {
            Some(ground) if on_ground => ground,
            _ => spec.jump,
        };
        (self.jumped && !self.jumping && self.can_jump()).then_some(strength)
    }

    /// `Moa.tick`, after it moved.
    fn after(&mut self, on_ground: bool) {
        if self.spec.flaps.is_none() {
            return;
        }
        if on_ground {
            self.left = self.most;
        }
        if self.cooldown > 0 {
            self.cooldown -= 1;
            self.jumped = false;
        } else {
            self.jumping = false;
        }
    }
}

/// The health of a recorded mob and the most it can have.
pub fn health(entity: &NonLivingEntity) -> Option<(f32, f32)> {
    let health = entity.health?;
    let most = entity.attributes.value(AttributeKind::MaxHealth);
    Some((health, most.map_or(health, |most| most as f32)))
}

/// Where a rider sits on a recorded mob, above its feet.
pub fn seat(entity: &NonLivingEntity) -> f32 {
    let own = entity.mount.as_ref().and_then(|mount| mount.spec.seat);
    own.unwrap_or(entity.interaction_size.1 * 0.75) + OLD_SEAT
}

/// The rider's keys.
#[derive(Clone, Copy)]
pub struct Keys {
    pub jump: bool,
    pub sneak: bool,
}

/// One tick of the mod's mount the local player steers, before its own.
pub fn tick(
    entity: &mut NonLivingEntity,
    rider: Rider,
    keys: Keys,
    colliders: &[Aabb],
    world: CollisionWorld<'_>,
    tags: &BlockTags,
) {
    let Some(mut mount) = entity.mount.take() else {
        return;
    };
    let look = LookDirection::new(entity.y_rot, entity.x_rot);
    // Its stand-in: the kind lends it only a pig's gravity and drag.
    let mut body = LivingEntity::new(EntityKind::Pig, entity.position, look, entity.uuid);
    body.velocity = entity.velocity;
    body.on_ground = entity.on_ground();
    body.mount = std::mem::take(&mut mount.sim);

    let (width, height) = entity.interaction_size;
    let size = EntityDimensions::scalable(width, height);
    let moved = *entity.position - *entity.prev_position;
    let turned = super::wrap_degrees(entity.y_rot - entity.prev_y_rot);
    let walked = moved.x.hypot(moved.z) as f32;
    mount.gather(&rider, turned, walked, body.on_ground);
    mount.before(keys.jump, body.on_ground);
    let attribute = entity.attributes.value(AttributeKind::MovementSpeed);
    let speed = mount.speed(attribute.unwrap_or(1.0));
    let jump = mount.jump(body.on_ground);
    let input = if mount.state.sitting {
        [0.0; 2]
    } else {
        let back = if rider.forward <= 0.0 { 0.25 } else { 1.0 };
        [rider.strafe * 0.5, rider.forward * back]
    };
    let ride = Ride {
        size,
        input,
        speed,
        air: mount.air_speed(speed),
        jump,
    };
    tick_modded(&mut body, rider.look, ride, colliders, world, tags);
    if body.velocity.y < -mount.spec.fall && !keys.sneak {
        body.velocity.y = -mount.spec.fall;
    }
    mount.after(body.on_ground);

    entity.steer_to(&body);
    mount.steered = true;
    mount.sim = body.mount;
    entity.mount = Some(mount);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn animals() -> &'static HashMap<String, Spec> {
        static ANIMALS: LazyLock<HashMap<String, Spec>> = LazyLock::new(|| {
            let files = crate::compat::FILES;
            let (_, json) = files.iter().find(|(name, _)| *name == "aether").unwrap();
            let mut file: serde_json::Value = serde_json::from_str(json).unwrap();
            let section: Section = serde_json::from_value(file["mounts"].take()).unwrap();
            section.animals
        });
        &ANIMALS
    }

    fn moa(left: u8) -> ModdedMount {
        let mut moa = ModdedMount::new(&animals()["aether:moa"]);
        let state = State {
            saddled: true,
            left,
            ..State::default()
        };
        moa.apply(state.pack(), true);
        moa
    }

    #[test]
    fn a_mounts_data_says_its_breed_saddle_and_jumps() {
        let spec = &animals()["aether:moa"];
        let data: HashMap<u8, &[u8]> = HashMap::from([
            (17, &[1][..]),
            (23, b"\x0caether:black"),
            (26, &[8]),
            (30, &[0]),
        ]);
        let state = State::read(spec, |index| data.get(&index).copied());
        assert!(state.saddled && !state.sitting);
        assert_eq!(state.left, 8);
        assert_eq!(State::unpack(state.pack()), state);
        let mut moa = moa(3);
        moa.apply(state.pack(), true);
        assert_eq!(moa.speed(1.0), 0.155);
        assert_eq!(moa.most, 8);
    }

    #[test]
    fn odd_data_is_no_state() {
        let spec = &animals()["aether:moa"];
        let state = State::read(spec, |_| Some(&[0xFF, 0xFF, 0xFF][..]));
        assert_eq!(state, State::default());
        let empty = State::read(spec, |_| Some(&[][..]));
        assert_eq!(empty, State::default());
    }

    /// Holding the key, a moa flaps every ten ticks until it has none left.
    #[test]
    fn a_moa_jumps_as_often_as_its_breed_may() {
        let mut moa = moa(3);
        moa.after(true);
        let mut jumps = Vec::new();
        let mut on_ground = true;
        for tick in 0..100 {
            moa.before(true, on_ground);
            if let Some(strength) = moa.jump(on_ground) {
                jumps.push((tick, strength));
                on_ground = false;
            }
            moa.after(on_ground);
        }
        let strengths: Vec<f64> = jumps.iter().map(|jump| jump.1).collect();
        assert_eq!(strengths, [0.95, 0.9, 0.9]);
        assert!(jumps.windows(2).all(|two| two[1].0 - two[0].0 >= 10));
        moa.after(true);
        assert_eq!(moa.left, 3);
    }

    /// The orange moa is the one that gathers speed.
    #[test]
    fn an_orange_moa_flies_faster_the_longer_it_flies_straight() {
        let mut moa = moa(2);
        let rider = Rider {
            look: LookDirection::new(0.0, 0.0),
            strafe: 0.0,
            forward: 0.98,
            sprinting: false,
        };
        assert_eq!(moa.air_speed(0.155), 0.155 * 0.45);
        let breeds = moa.spec.breeds.as_ref().unwrap();
        let orange = breeds.speeds.keys().position(|b| b.ends_with(":orange"));
        moa.state.breed = orange.unwrap() as u8 + 1;
        assert!((moa.air_speed(0.3) - 0.19 * 0.45).abs() < 1.0e-6);
        for _ in 0..300 {
            moa.gather(&rider, 0.0, 1.0, false);
        }
        assert_eq!(moa.air_speed(0.3), 0.3 * 0.45);
        moa.gather(&rider, 90.0, 1.0, false);
        assert_eq!(moa.gathered, 0.0);
    }

    #[test]
    fn a_winged_pig_jumps_once_until_it_lands() {
        let mut pig = ModdedMount::new(&animals()["aether:phyg"]);
        pig.state.saddled = true;
        let mut jumps = 0;
        for tick in 0..50 {
            pig.before(true, tick == 0);
            jumps += i32::from(pig.jump(tick == 0).is_some());
            pig.after(false);
        }
        assert_eq!(jumps, 1);
    }
}
