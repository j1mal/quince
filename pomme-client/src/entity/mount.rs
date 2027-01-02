//! Mounts the local player steers: `LivingEntity.travelRidden` of horses,
//! camels, pigs and striders, which a server leaves to the rider's client.

use glam::{DVec3, dvec3};
use pomme_registry::builtin::{EntityKind, ItemKind};

use super::components::LookDirection;
use super::dimensions::{EntityDimensions, attachment_point};
use super::flying_mount::{Flown, Flying};
use super::{EquipmentSlot, LivingEntity, is_equine, living_entity_dimensions};
use crate::attribute::AttributeKind;
use crate::mob_effect::{ActiveMobEffects, LEVITATION};
use crate::physics::aabb::Aabb;
use crate::physics::block_shape::CollisionContext;
use crate::physics::collision::{CollisionWorld, no_collision, resolve_collision};
use crate::physics::movement::{
    Bouncer, DEG_TO_RAD, GROUND_ACCEL_FACTOR, block_bounce, check_supporting_block, collided_axes,
    contains_any_liquid, entity_block_speed_factor, is_climbable_state, movement_delta, mth_cos,
    mth_sin, on_pos_of, restitute_after_collisions, step_speed, water_falling_adjusted_y,
};
use crate::physics::{fluids, sticky};
use crate::position::BlockPos;
use crate::world::block::{BlockTags, FluidKind};

const GRAVITY: f64 = 0.08;
/// `LiquidBlock.STABLE_SHAPE`'s height.
const STABLE_LAVA: f64 = 0.5;

/// What a mount keeps between ticks for the rider that steers it.
#[derive(Clone, Debug, Default)]
pub struct MountSim {
    /// Its effects, which a server tells only its riders.
    pub effects: ActiveMobEffects,
    /// `AbstractHorse.playerJumpPendingScale`.
    jump: f32,
    /// `AbstractHorse.allowStandSliding`.
    may_slide: bool,
    /// `ItemBasedSteering`: the ticks a boost has run, and will.
    boost: Option<i32>,
    boost_total: i32,
    /// The size of a mod's mount, and the height of its steps if not a block.
    size: Option<EntityDimensions>,
    step: Option<f32>,
    support: Option<BlockPos>,
    on_ground_no_blocks: bool,
    horizontal_collision: bool,
    /// `Entity.stuckSpeedMultiplier`: what the next move is multiplied by.
    held_back: Option<DVec3>,
}

impl MountSim {
    /// `ItemBasedSteering.onSynced`.
    pub(super) fn boost(&mut self, ticks: i32) {
        self.boost_total = ticks;
        self.boost = (ticks > 0).then_some(0);
    }

    /// `tickBoost`.
    fn tick_boost(&mut self) {
        self.boost = self
            .boost
            .filter(|&ticks| ticks <= self.boost_total)
            .map(|ticks| ticks + 1);
    }

    /// `boostFactor`.
    fn boost_factor(&self) -> f32 {
        self.boost.map_or(1.0, |ticks| {
            let turn = ticks as f32 / self.boost_total.max(1) as f32;
            1.0 + 1.15 * mth_sin(turn * std::f32::consts::PI)
        })
    }
}

/// The rider's look and `xxa` and `zza`, as its last tick left them.
#[derive(Clone, Copy)]
pub struct Rider {
    pub look: LookDirection,
    pub strafe: f32,
    pub forward: f32,
    pub sprinting: bool,
}

/// Mobs that players steer while riding them.
// TODO: the nautilus and the happy ghast.
pub fn is_mount(kind: EntityKind) -> bool {
    is_horse(kind) || matches!(kind, EntityKind::Pig | EntityKind::Strider)
}

/// `AbstractHorse`s but llamas, which nobody steers.
fn is_horse(kind: EntityKind) -> bool {
    is_equine(&kind) || kind == EntityKind::Camel
}

fn is_saddled(mount: &LivingEntity) -> bool {
    mount
        .equipment(EquipmentSlot::Saddle)
        .is_some_and(|stack| stack.is_present())
}

/// `getControllingPassenger` with a player holding `held` as the first
/// passenger.
pub fn is_steered(mount: &LivingEntity, held: [Option<ItemKind>; 2]) -> bool {
    let holds = |item| held.contains(&Some(item));
    let by = match mount.entity_type {
        EntityKind::Pig => holds(ItemKind::CarrotOnAStick),
        EntityKind::Strider => holds(ItemKind::WarpedFungusOnAStick),
        kind => is_horse(kind),
    };
    by && is_saddled(mount) && mount.health > 0.0
}

/// `PlayerRideableJumping.canJump`.
pub fn can_jump(mount: &LivingEntity) -> bool {
    let kind = mount.entity_type;
    let ready = kind != EntityKind::Camel || !mount.camel.refuses_to_move();
    is_horse(kind) && is_saddled(mount) && ready
}

/// `AbstractHorse` and `Camel.onPlayerJump`, `charge` out of 100.
pub fn on_player_jump(mount: &mut LivingEntity, charge: i32) {
    let resting = mount.camel.jump_cooldown(0.0) > 0.0 || !mount.on_ground;
    if !can_jump(mount) || mount.entity_type == EntityKind::Camel && resting {
        return;
    }
    let sim = &mut mount.mount;
    sim.may_slide |= charge >= 0;
    sim.jump = if charge >= 90 {
        1.0
    } else {
        0.4 + 0.4 * charge.max(0) as f32 / 90.0
    };
}

/// Where the rider at `index` of `riders` sits, turned with the mount.
pub fn seat(mount: &LivingEntity, index: usize, riders: usize, animal: bool) -> DVec3 {
    let yaw = mount.look_dir.y_rot_deg();
    let kind = mount.entity_type;
    if kind == EntityKind::Camel {
        return attachment_point(mount.camel_seat(index, riders, animal), yaw);
    }
    let seat = EntityDimensions::passenger_attachment(kind, mount.type_size().height, index, yaw);
    let moved = match kind {
        // Rearing up.
        kind if is_equine(&kind) => {
            let up = mount.prev_stand_anim;
            [0.0, 0.15 * up, -0.7 * up]
        }
        EntityKind::Strider => {
            let stride = mount.walk_anim_speed.min(0.25);
            [0.0, 0.24 * mth_cos(mount.walk_anim_pos * 1.5) * stride, 0.0]
        }
        _ => [0.0; 3],
    };
    seat + attachment_point(moved, yaw)
}

fn bounds(mount: &LivingEntity) -> Aabb {
    let size = mount.mount.size;
    size.unwrap_or_else(|| living_entity_dimensions(mount))
        .make_bounding_box(*mount.position)
}

/// An attribute, or what `kind` has of it until a server says otherwise.
fn attribute(mount: &LivingEntity, attribute: AttributeKind) -> f64 {
    mount
        .attributes
        .value(attribute)
        .unwrap_or(match (attribute, mount.entity_type) {
            (AttributeKind::Gravity, _) => GRAVITY,
            (AttributeKind::JumpStrength, EntityKind::Camel) => 0.42,
            (AttributeKind::JumpStrength, EntityKind::Donkey | EntityKind::Mule) => 0.5,
            (AttributeKind::JumpStrength, _) => 0.7,
            (AttributeKind::MovementSpeed, EntityKind::Pig) => 0.25,
            (AttributeKind::MovementSpeed, EntityKind::Camel) => 0.09,
            (AttributeKind::MovementSpeed, EntityKind::Strider) => 0.175,
            (AttributeKind::MovementSpeed, EntityKind::Donkey | EntityKind::Mule) => 0.175,
            (AttributeKind::MovementSpeed, EntityKind::SkeletonHorse) => 0.2,
            (AttributeKind::MovementSpeed, EntityKind::ZombieHorse) => 0.2,
            (AttributeKind::MovementSpeed, _) => 0.225,
            _ => 0.0,
        })
}

/// `getRiddenSpeed`.
fn ridden_speed(mount: &LivingEntity, rider: &Rider) -> f32 {
    let speed = attribute(mount, AttributeKind::MovementSpeed);
    let boost = f64::from(mount.mount.boost_factor());
    match mount.entity_type {
        EntityKind::Pig => (speed * 0.225 * boost) as f32,
        EntityKind::Strider => {
            let share = if mount.is_suffocating { 0.35_f32 } else { 0.55 };
            (speed * f64::from(share) * boost) as f32
        }
        EntityKind::Camel if rider.sprinting && mount.camel.jump_cooldown(0.0) <= 0.0 => {
            speed as f32 + 0.1
        }
        _ => speed as f32,
    }
}

/// `getRiddenInput`: strafing and forward.
fn ridden_input(mount: &LivingEntity, rider: &Rider) -> [f32; 2] {
    let kind = mount.entity_type;
    if !is_horse(kind) {
        return [0.0, 1.0];
    }
    if kind == EntityKind::Camel && mount.camel.refuses_to_move() {
        return [0.0; 2];
    }
    let sim = &mount.mount;
    if mount.on_ground && sim.jump == 0.0 && mount.is_standing && !sim.may_slide {
        return [0.0; 2];
    }
    let forward = if rider.forward <= 0.0 {
        rider.forward * 0.25
    } else {
        rider.forward
    };
    [rider.strafe * 0.5, forward]
}

/// One tick of the mount the local player steers, before its own.
/// `colliders` are the boxes of the entities it bumps into.
pub fn tick_steered(
    mount: &mut LivingEntity,
    rider: Rider,
    colliders: &[Aabb],
    world: CollisionWorld<'_>,
    tags: &BlockTags,
) {
    start_tick(mount);

    let in_lava = feel_fluids(mount, world, tags);
    let input = ridden_input(mount, &rider);
    let refuses = mount.entity_type == EntityKind::Camel && mount.camel.refuses_to_move();
    if !refuses {
        turn(mount, rider.look);
    }
    if is_horse(mount.entity_type) {
        if mount.on_ground {
            let charge = std::mem::take(&mut mount.mount.jump);
            if charge > 0.0 {
                jump(mount, charge, input[1] > 0.0, world, tags);
            }
        }
        if refuses && rider.forward > 0.0 {
            mount.camel.stand_up();
        }
    } else {
        mount.mount.tick_boost();
    }

    if refuses && mount.on_ground {
        mount.velocity.x = 0.0;
        mount.velocity.z = 0.0;
    }
    let speed = ridden_speed(mount, &rider);
    let mut boxes = colliders.to_vec();
    if mount.entity_type == EntityKind::Strider {
        boxes.extend(lava_surfaces(mount, world));
    }
    let world = world.with_extra_boxes(&boxes);
    travel(mount, input, [speed, speed * 0.1], in_lava, world, tags);
    if mount.entity_type == EntityKind::Strider {
        float_strider(mount, world, tags);
    }
    if !mount.is_standing {
        mount.mount.may_slide = false;
    }
}

/// What `LivingEntity.aiStep` leaves of a steered mob's speed: 1.20.1 slows
/// every mob on the client, 26.3 only those it doesn't move itself. That
/// 1.21.5 changed it, with its rework of who moves an entity, is a guess.
fn client_drag(protocol: i32) -> f64 {
    if protocol < 770 { 0.98 } else { 1.0 }
}

/// What the fluids it is in do to it; whether one is lava.
fn feel_fluids(mount: &mut LivingEntity, world: CollisionWorld<'_>, tags: &BlockTags) -> bool {
    let (chunks, table) = (world.chunks, world.block_state_table);
    let water = crate::player::water_contact(chunks, table, tags, &bounds(mount));
    mount.velocity += water.current_impulse(mount.velocity, false);
    mount.is_in_water = water.height > 0.0;
    let in_lava = crate::player::lava_height(chunks, table, tags, &bounds(mount)) > 0.0;
    mount.velocity *= client_drag(crate::version::session_protocol());
    for speed in mount.velocity.as_mut() {
        if speed.abs() < 0.003 {
            *speed = 0.0;
        }
    }
    in_lava
}

/// How a mod's mount moves this tick.
pub(super) struct Ride {
    pub size: EntityDimensions,
    pub input: [f32; 2],
    /// Its speed on the ground and in the air.
    pub speed: f32,
    pub air: f32,
    /// The speed upwards of a jump it begins.
    pub jump: Option<f64>,
}

/// [`tick_steered`] for a mod's mount, `mount` being its stand-in.
pub(super) fn tick_modded(
    mount: &mut LivingEntity,
    look: LookDirection,
    ride: Ride,
    colliders: &[Aabb],
    world: CollisionWorld<'_>,
    tags: &BlockTags,
) {
    mount.mount.size = Some(ride.size);
    start_tick(mount);
    let in_lava = feel_fluids(mount, world, tags);
    turn(mount, look);
    if let Some(strength) = ride.jump {
        let boost = f64::from(mount.mount.effects.jump_boost_power());
        mount.velocity.y = strength * f64::from(jump_factor(mount, world, tags)) + boost;
    }
    let world = world.with_extra_boxes(colliders);
    let speeds = [ride.speed, ride.air];
    travel(mount, ride.input, speeds, in_lava, world, tags);
}

/// [`tick_modded`] for one that may be flying, `flown` being where to.
pub(super) fn tick_flier(
    mount: &mut LivingEntity,
    flown: &Flown,
    ride: Ride,
    now: &Flying,
    colliders: &[Aabb],
    world: CollisionWorld<'_>,
    tags: &BlockTags,
) {
    mount.mount.size = Some(ride.size);
    mount.mount.step = Some(flown.step);
    start_tick(mount);
    let in_lava = feel_fluids(mount, world, tags);
    mount.look_dir = flown.look;
    if let Some(strength) = ride.jump {
        // It lifts off with a mob's own jump, made so many times stronger.
        let boost = f64::from(mount.mount.effects.jump_boost_power()) / 0.42;
        mount.velocity.y = strength * (f64::from(jump_factor(mount, world, tags)) + boost);
    }
    let world = world.with_extra_boxes(colliders);
    let Some(push) = flown.push else {
        let speeds = [ride.speed, ride.air];
        travel(mount, ride.input, speeds, in_lava, world, tags);
        return;
    };
    mount.velocity += push;
    move_mount(mount, world, tags);
    now.hover(&mut mount.velocity);
}

/// `Entity.baseTick`'s old pose; this client's own moves end the server's.
fn start_tick(mount: &mut LivingEntity) {
    mount.prev_position = mount.position;
    mount.prev_look_dir = mount.look_dir;
    mount.prev_head_y_rot_deg = mount.head_y_rot_deg;
    mount.prev_body_y_rot_deg = mount.body_y_rot_deg;
    mount.prev_velocity = mount.velocity;
    mount.interp_steps = 0;
    mount.interp_head_y_rot_steps = 0;
}

/// Turns it to its rider's look, body and head as one.
fn turn(mount: &mut LivingEntity, look: LookDirection) {
    let yaw = look.y_rot_deg();
    mount.look_dir = LookDirection::new(yaw, look.x_rot_deg() * 0.5);
    mount.body_y_rot_deg = yaw;
    mount.head_y_rot_deg = yaw;
}

/// `Entity.getBlockJumpFactor`.
fn jump_factor(mount: &LivingEntity, world: CollisionWorld<'_>, tags: &BlockTags) -> f32 {
    let position = *mount.position;
    let here = world.block_data(BlockPos::containing(position));
    match here.movement_jump_factor() {
        1.0 => {
            let below = on_pos_of(position, mount.mount.support, world, tags, 0.500_001);
            world.block_data(below).movement_jump_factor()
        }
        factor => factor,
    }
}

/// `executeRidersJump`.
fn jump(
    mount: &mut LivingEntity,
    charge: f32,
    forward: bool,
    world: CollisionWorld<'_>,
    tags: &BlockTags,
) {
    let position = *mount.position;
    let factor = jump_factor(mount, world, tags);
    let strength = attribute(mount, AttributeKind::JumpStrength) * f64::from(factor);
    let boost = f64::from(mount.mount.effects.jump_boost_power());
    let yaw = mount.look_dir.y_rot_deg() * DEG_TO_RAD;
    let ahead = dvec3(f64::from(-mth_sin(yaw)), 0.0, f64::from(mth_cos(yaw)));
    if mount.entity_type == EntityKind::Camel {
        let speed = attribute(mount, AttributeKind::MovementSpeed);
        let slowed = entity_block_speed_factor(position, mount.mount.support, world, tags);
        let dash = f64::from(22.2222 * charge) * speed * f64::from(slowed);
        mount.velocity +=
            ahead * dash + DVec3::Y * (f64::from(1.4285 * charge) * (strength + boost));
        mount.camel.dash();
        return;
    }
    mount.velocity.y = strength * f64::from(charge) + boost;
    if forward {
        mount.velocity += ahead * f64::from(0.4 * charge);
    }
}

/// `LivingEntity.travel`.
fn travel(
    mount: &mut LivingEntity,
    [strafe, forward]: [f32; 2],
    [speed, air_speed]: [f32; 2],
    in_lava: bool,
    world: CollisionWorld<'_>,
    tags: &BlockTags,
) {
    let yaw = mount.look_dir.y_rot_deg() * DEG_TO_RAD;
    let push = |mount: &mut LivingEntity, speed| {
        let (x, z) = movement_delta(forward, strafe, speed, mth_sin(yaw), mth_cos(yaw));
        mount.velocity += dvec3(x, 0.0, z);
    };
    let mut gravity = attribute(mount, AttributeKind::Gravity);
    let falling = mount.velocity.y <= 0.0;
    if falling && mount.mount.effects.has("slow_falling") {
        gravity = gravity.min(0.01);
    }
    let old_y = mount.position.y;
    let walks_on_lava = mount.entity_type == EntityKind::Strider;
    if mount.is_in_water {
        let drag = if mount.entity_type == EntityKind::SkeletonHorse {
            0.96_f32
        } else {
            0.8
        };
        push(mount, 0.02);
        move_mount(mount, world, tags);
        climb(mount, world, tags);
        let drag = f64::from(drag);
        mount.velocity *= dvec3(drag, f64::from(0.8_f32), drag);
        mount.velocity.y = water_falling_adjusted_y(mount.velocity.y, gravity, falling, false);
        jump_out_of_fluid(mount, old_y, world);
    } else if in_lava && !walks_on_lava {
        push(mount, 0.02);
        move_mount(mount, world, tags);
        mount.velocity *= 0.5;
        mount.velocity.y -= gravity / 4.0;
        jump_out_of_fluid(mount, old_y, world);
    } else {
        let below = on_pos_of(*mount.position, mount.mount.support, world, tags, 0.500_001);
        let friction = world.block_data(below).movement_friction();
        let (drag, speed) = if mount.on_ground {
            let cubed = friction * friction * friction;
            (friction * 0.91, speed * (GROUND_ACCEL_FACTOR / cubed))
        } else {
            (0.91, air_speed)
        };
        push(mount, speed);
        if on_climbable(mount, world, tags) {
            let v = &mut mount.velocity;
            let most = f64::from(0.15_f32);
            *v = dvec3(
                v.x.clamp(-most, most),
                v.y.max(-most),
                v.z.clamp(-most, most),
            );
        }
        move_mount(mount, world, tags);
        climb(mount, world, tags);
        if let Some(amplifier) = mount.mount.effects.amplifier(LEVITATION) {
            let rise = 0.05 * (f64::from(amplifier) + 1.0);
            mount.velocity.y += (rise - mount.velocity.y) * 0.2;
        } else {
            mount.velocity.y -= gravity;
        }
        mount.velocity.y *= f64::from(0.98_f32);
        mount.velocity.x *= f64::from(drag);
        mount.velocity.z *= f64::from(drag);
    }
}

fn on_climbable(mount: &LivingEntity, world: CollisionWorld<'_>, tags: &BlockTags) -> bool {
    let here = BlockPos::containing(*mount.position);
    is_climbable_state(world.block_data(here), tags)
}

fn climb(mount: &mut LivingEntity, world: CollisionWorld<'_>, tags: &BlockTags) {
    if mount.mount.horizontal_collision && on_climbable(mount, world, tags) {
        mount.velocity.y = 0.2;
    }
}

/// `LivingEntity.jumpOutOfFluid`.
fn jump_out_of_fluid(mount: &mut LivingEntity, old_y: f64, world: CollisionWorld<'_>) {
    if !mount.mount.horizontal_collision {
        return;
    }
    let rise = mount.velocity.y + f64::from(0.6_f32) - mount.position.y + old_y;
    let probe = bounds(mount).offset(dvec3(mount.velocity.x, rise, mount.velocity.z));
    let ctx = CollisionContext::position(mount.position.y);
    if no_collision(world, &probe, &ctx) && !contains_any_liquid(world, &probe) {
        mount.velocity.y = f64::from(0.3_f32);
    }
}

/// `Entity.move`.
fn move_mount(mount: &mut LivingEntity, world: CollisionWorld<'_>, tags: &BlockTags) {
    let mut delta = mount.velocity;
    if let Some(held) = mount.mount.held_back.take() {
        delta *= held;
        mount.velocity = DVec3::ZERO;
    }
    let ctx = CollisionContext::position(mount.position.y);
    // `maxUpStep`: at least a block with a rider.
    let step = match mount.entity_type {
        EntityKind::Camel => 1.5,
        _ => f64::from(mount.mount.step.unwrap_or(1.0)),
    };
    let hull = bounds(mount);
    let (movement, _) = resolve_collision(world, hull, delta.into(), step, mount.on_ground, &ctx);
    *mount.position += movement;
    let collided = collided_axes(delta, movement);
    let below = collided[1] && delta.y < 0.0;
    mount.on_ground = below;
    let hull = bounds(mount);
    let position = *mount.position;
    let sim = &mut mount.mount;
    sim.horizontal_collision = collided[0] || collided[2];
    check_supporting_block(
        &mut sim.support,
        &mut sim.on_ground_no_blocks,
        world,
        position,
        &hull,
        below,
        movement,
        &ctx,
    );
    let support = sim.support;
    if collided.contains(&true) {
        let on = on_pos_of(position, support, world, tags, 0.2);
        let landing = below.then(|| block_bounce(world.block_data(on), tags).map(f64::from));
        let bouncer = Bouncer {
            bounciness: 0.0,
            gravity: GRAVITY,
            air_drag: f64::from(0.98_f32),
            suppressing: false,
        };
        mount.velocity =
            restitute_after_collisions(mount.velocity, collided, movement, landing, bouncer);
    }
    let mut slowed = f64::from(entity_block_speed_factor(position, support, world, tags));
    if below {
        let on = on_pos_of(position, support, world, tags, 0.2);
        slowed *= step_speed(world.block_data(on).id(), mount.velocity.y, false);
    }
    mount.mount.held_back = sticky::speed(world, &hull, position);
    mount.velocity = fluids::carry(world, &hull, mount.velocity, below);
    mount.velocity.x *= slowed;
    mount.velocity.z *= slowed;
}

fn is_lava(world: CollisionWorld<'_>, pos: BlockPos) -> bool {
    world.block_data(pos).fluid().kind == FluidKind::Lava
}

/// The still lava a strider stands on (`LiquidBlock.getCollisionShape`).
fn lava_surfaces(strider: &LivingEntity, world: CollisionWorld<'_>) -> Vec<Aabb> {
    // No further than a strider gets in a tick, whatever speed a server says.
    let reach = strider
        .velocity
        .clamp(DVec3::splat(-4.0), DVec3::splat(4.0));
    let hull = bounds(strider);
    let feet = hull.min.y;
    let area = hull.expand(reach).inflate(DVec3::ONE);
    let (min, max) = (area.min.floor().as_ivec3(), area.max.floor().as_ivec3());
    let mut boxes = Vec::new();
    for x in min.x..=max.x {
        for y in min.y..=max.y {
            for z in min.z..=max.z {
                let fluid = world.block_data(BlockPos::new(x, y, z)).fluid();
                let still = fluid.kind == FluidKind::Lava && fluid.amount == 8 && !fluid.falling;
                let above = feet > f64::from(y) + STABLE_LAVA - f64::from(1.0e-5_f32);
                if still && above && !is_lava(world, BlockPos::new(x, y + 1, z)) {
                    let at = dvec3(f64::from(x), f64::from(y), f64::from(z));
                    boxes.push(Aabb::new(at, at + dvec3(1.0, STABLE_LAVA, 1.0)));
                }
            }
        }
    }
    boxes
}

/// `Strider.floatStrider`.
fn float_strider(strider: &mut LivingEntity, world: CollisionWorld<'_>, tags: &BlockTags) {
    let (chunks, table) = (world.chunks, world.block_state_table);
    if crate::player::lava_height(chunks, table, tags, &bounds(strider)) <= 0.0 {
        return;
    }
    let here = BlockPos::containing(*strider.position);
    let above = strider.position.y > f64::from(here.y) + STABLE_LAVA - f64::from(1.0e-5_f32);
    if above && !is_lava(world, BlockPos::new(here.x, here.y + 1, here.z)) {
        strider.on_ground = true;
    } else {
        strider.velocity = strider.velocity * 0.5 + dvec3(0.0, 0.05, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::MetaValue;
    use crate::entity::components::Position;
    use crate::mob_effect::{JUMP_BOOST, MobEffectInstance, info};
    use crate::world::block::BlockStateTable;
    use crate::world::chunk::ChunkStore;

    /// Stone up to y 60 from 0 to 16, with `blocks` on it.
    fn ground(blocks: &[([i32; 3], &str)]) -> (ChunkStore, BlockStateTable) {
        let table = BlockStateTable::native();
        let store = ChunkStore::with_origin_chunk();
        let set = |[x, y, z]: [i32; 3], block| {
            store.set_block_state(x, y, z, table.find_state(block, &[]), table);
        };
        for x in -8..24 {
            for z in -8..24 {
                set([x, 59, z], "stone");
            }
        }
        for &(at, block) in blocks {
            set(at, block);
        }
        (store, table)
    }

    fn mount_at(kind: EntityKind, y: f64) -> LivingEntity {
        LivingEntity::new(
            kind,
            Position::new(0.5, y, 0.5),
            LookDirection::new(0.0, 0.0),
            uuid::Uuid::from_u128(1),
        )
    }

    fn ride(
        mount: &mut LivingEntity,
        (store, table): &(ChunkStore, BlockStateTable),
        forward: f32,
        ticks: usize,
    ) {
        let rider = Rider {
            look: LookDirection::new(0.0, 0.0),
            strafe: 0.0,
            forward,
            sprinting: false,
        };
        for _ in 0..ticks {
            let world = CollisionWorld::new(store, *table);
            tick_steered(mount, rider, &[], world, &BlockTags::default());
        }
    }

    fn affected(kind: EntityKind, y: f64, effect_id: u32) -> LivingEntity {
        let mut mount = mount_at(kind, y);
        mount.mount.effects.update(MobEffectInstance {
            effect_id,
            amplifier: 1,
            duration: 600,
            ambient: false,
            show_icon: true,
        });
        mount
    }

    #[test]
    fn a_boosted_horse_jumps_faster_by_a_tenth_a_level() {
        let (store, table) = ground(&[]);
        let world = CollisionWorld::new(&store, table);
        let speed = |mut horse: LivingEntity| {
            jump(&mut horse, 1.0, false, world, &BlockTags::default());
            horse.velocity.y
        };
        let plain = speed(mount_at(EntityKind::Horse, 60.0));
        let boosted = speed(affected(EntityKind::Horse, 60.0, JUMP_BOOST));
        assert!((boosted - plain - 0.2).abs() < 1.0e-6, "{plain} {boosted}");
        let plain = speed(mount_at(EntityKind::Camel, 60.0));
        let boosted = speed(affected(EntityKind::Camel, 60.0, JUMP_BOOST));
        let more = boosted - plain;
        assert!((more - 0.2857).abs() < 1.0e-6, "{plain} {boosted}");
    }

    #[test]
    fn a_mounts_effects_hold_it_up() {
        let world = ground(&[]);
        let slow_falling = (0..).find(|&id| info(id).is_some_and(|i| i.name == "slow_falling"));
        let slow_falling = slow_falling.expect("vanilla has it");
        let after = |mut horse: LivingEntity| {
            ride(&mut horse, &world, 0.0, 20);
            horse.position.y
        };
        let plain = after(mount_at(EntityKind::Horse, 80.0));
        let slow = after(affected(EntityKind::Horse, 80.0, slow_falling));
        let lifted = after(affected(EntityKind::Horse, 80.0, LEVITATION));
        assert!(plain < 72.0, "{plain}");
        assert!((77.0..79.5).contains(&slow), "{slow}");
        assert!(lifted > 81.0, "{lifted}");
    }

    #[test]
    fn blocks_hold_a_horse_back_and_bounce_it() {
        let covered = |block| {
            let all = (-2..3).flat_map(|x| (-2..22).map(move |z| ([x, 60, z], block)));
            ground(&all.collect::<Vec<_>>())
        };
        let goes = |world: &_, y| {
            let mut horse = mount_at(EntityKind::Horse, y);
            ride(&mut horse, world, 1.0, 40);
            horse.position.z
        };
        let free = goes(&ground(&[]), 60.0);
        for (block, y, most) in [
            ("cobweb", 60.0, 0.3),
            ("sweet_berry_bush", 60.0, 0.9),
            ("slime_block", 61.0, 0.7),
        ] {
            let held = goes(&covered(block), y);
            assert!(
                0.5 < held && held < free * most,
                "{block}: {held} of {free}"
            );
        }

        let mut horse = mount_at(EntityKind::Horse, 64.0);
        let world = covered("slime_block");
        let heights: Vec<f64> = std::iter::repeat_with(|| {
            ride(&mut horse, &world, 0.0, 1);
            horse.position.y
        })
        .take(40)
        .collect();
        let landed = heights.iter().position(|&y| y < 61.2).expect("it falls");
        let again = heights[landed..].iter().copied().fold(0.0, f64::max);
        assert!((62.0..64.0).contains(&again), "{again}");
    }

    #[test]
    fn a_horse_goes_where_its_rider_wants() {
        let world = ground(&[]);
        let mut horse = mount_at(EntityKind::Horse, 60.0);
        ride(&mut horse, &world, 0.0, 5);
        assert!(horse.on_ground);
        assert_eq!(horse.position.z, 0.5);
        ride(&mut horse, &world, 0.98, 20);
        // 0.225 * 0.98 / (1 - 0.546) a tick at full speed.
        assert!(
            (8.0..10.5).contains(&horse.position.z),
            "{}",
            horse.position.z
        );
        assert_eq!(horse.position.y, 60.0);
        let there = horse.position.z;
        ride(&mut horse, &world, -0.98, 10);
        assert!(horse.position.z < there + 1.0);
    }

    #[test]
    fn a_horse_steps_up_one_block_but_not_two() {
        let wall = |height: i32| {
            let blocks: Vec<_> = (0..height)
                .flat_map(|y| (-4..5).flat_map(move |x| (4..20).map(move |z| [x, 60 + y, z])))
                .map(|at| (at, "stone"))
                .collect();
            let mut horse = mount_at(EntityKind::Horse, 60.0);
            ride(&mut horse, &ground(&blocks), 0.98, 20);
            horse
        };
        assert_eq!(wall(1).position.y, 61.0);
        let stopped = wall(2);
        assert_eq!(stopped.position.y, 60.0);
        assert!(stopped.position.z < 4.0);
    }

    #[test]
    fn a_charged_jump_goes_higher() {
        let top = |charge| {
            let world = ground(&[]);
            let mut horse = mount_at(EntityKind::Horse, 60.0);
            ride(&mut horse, &world, 0.0, 3);
            horse.mount.jump = charge;
            let mut top = 0.0_f64;
            for _ in 0..40 {
                ride(&mut horse, &world, 0.0, 1);
                top = top.max(horse.position.y - 60.0);
            }
            assert_eq!(horse.position.y, 60.0);
            top
        };
        assert!(top(0.4) > 0.4);
        assert!((2.5..4.0).contains(&top(1.0)), "{}", top(1.0));
    }

    /// The heights a 1.20.1 client was seen to reach: a horse, a moa and a
    /// phyg of the Aether, by the speed they jump with.
    #[test]
    fn an_old_client_slows_its_mount_twice() {
        for (speed, seen) in [(0.8, 3.633), (0.95, 4.857), (1.8, 13.945)] {
            let (mut up, mut top) = (speed, 0.0);
            while up > 0.0 {
                top += up;
                up = (up - GRAVITY) * 0.98 * client_drag(763);
            }
            assert!((top - seen).abs() < 0.002, "{top}");
        }
        assert_eq!(client_drag(777), 1.0);
    }

    #[test]
    fn a_pig_only_goes_ahead_and_faster_with_a_boost() {
        let ridden = |boosted: bool| {
            let mut pig = mount_at(EntityKind::Pig, 60.0);
            if boosted {
                pig.mount.boost(100);
            }
            ride(&mut pig, &ground(&[]), 0.0, 60);
            pig.position.z
        };
        assert!(ridden(false) > 3.0);
        assert!(ridden(true) > ridden(false) * 1.3);
    }

    #[test]
    fn a_strider_walks_on_lava_and_a_horse_does_not() {
        let blocks: Vec<_> = (-8..24)
            .flat_map(|x| (-8..24).map(move |z| ([x, 60, z], "lava")))
            .collect();
        let world = ground(&blocks);
        let mut strider = mount_at(EntityKind::Strider, 61.0);
        ride(&mut strider, &world, 0.0, 40);
        assert_eq!(strider.position.y, 60.5);
        assert!(strider.position.z > 3.0, "{}", strider.position.z);
        let mut horse = mount_at(EntityKind::Horse, 61.0);
        ride(&mut horse, &world, 0.98, 40);
        assert!(horse.position.y < 60.2);
    }

    #[test]
    fn a_sitting_camel_gets_up_before_it_walks_and_dashes_when_told() {
        let world = ground(&[]);
        let mut camel = mount_at(EntityKind::Camel, 60.0);
        camel.camel.apply_data(20, MetaValue::Long(-100));
        camel.camel.tick(1, 1000, true);
        ride(&mut camel, &world, 0.98, 5);
        assert_eq!(camel.position.z, 0.5);
        assert!(!camel.camel.is_sitting());
        camel.camel.tick(2, 1100, true);
        ride(&mut camel, &world, 0.98, 20);
        let walked = camel.position.z;
        assert!(walked > 2.0, "{walked}");
        camel.mount.jump = 1.0;
        ride(&mut camel, &world, 0.98, 10);
        assert!(camel.position.z > walked + 5.0);
        assert!(camel.camel.jump_cooldown(0.0) > 0.0);
    }
}
