//! `FishingHook.tick` as the client runs it: the bobber flies, hangs on what
//! it hit or bobs on the water; bites and catches are the server's.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use glam::DVec3;
use pomme_item::ItemStackData;

use super::{
    NonLivingEntity, TickWorld, block_hit, check_left_owner, move_self, nearest_entity_hit,
    update_in_water, update_rotation,
};
use crate::entity::components::Position;
use crate::position::BlockPos;
use crate::resources::ResourceId;
use crate::world::block::FluidKind;

const SIZE: f64 = 0.25;
const GRAVITY: f64 = 0.03;
const DRAG: f64 = 0.92;

/// `FishingHook.FishHookState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Flying,
    Hooked,
    Bobbing,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Bobber {
    state: State,
    /// The entity it is hooked in, by id.
    pub hooked: Option<i32>,
    biting: bool,
    /// 0 for the plain one, else one past its place in [`looks`].
    pub look: u8,
}

/// The mods' bobbers by the item held beside the rod as it is cast, in
/// `bobbers` of `modded/compat`.
static LOOKS: LazyLock<Vec<(String, ResourceId)>> = LazyLock::new(|| {
    crate::ui::pack_tooltips::sections::<BTreeMap<String, String>>("bobbers")
        .flatten()
        .filter_map(|(item, texture)| {
            let (namespace, path) = texture.split_once(':')?;
            Some((item, ResourceId::from_parts(namespace, path).ok()?))
        })
        .take(usize::from(u8::MAX))
        .collect()
});

/// The bobbers' textures, by [`Bobber::look`] less one.
pub fn looks() -> impl Iterator<Item = &'static ResourceId> {
    LOOKS.iter().map(|(_, texture)| texture)
}

/// The look a line cast beside `other` has.
pub fn look(other: Option<&ItemStackData>) -> u8 {
    let name = other.map(|stack| stack.kind.to_str());
    let place = name.and_then(|name| LOOKS.iter().position(|(item, _)| item == name));
    place.map_or(0, |place| place as u8 + 1)
}

impl NonLivingEntity {
    /// `DATA_HOOKED_ENTITY`: the id and one, or none for 0.
    pub(super) fn set_hooked(&mut self, value: i32) {
        self.bobber.hooked = (value > 0).then(|| value - 1);
    }

    /// `DATA_BITING`: a bite pulls it under.
    pub(super) fn set_biting(&mut self, biting: bool) {
        self.bobber.biting = biting;
        if biting {
            self.velocity.y = -0.4 * (0.6 + 0.4 * fastrand::f64());
        }
    }
}

/// Whether it stays: one without an owner goes.
pub(super) fn tick(e: &mut NonLivingEntity, id: i32, world: &TickWorld<'_>) -> bool {
    if e.owner.and_then(world.owner_of).is_none() {
        return false;
    }
    check_left_owner(e, id, world);
    update_in_water(e, world, true);
    let block = BlockPos::containing(*e.position);
    let water = water_height(world, block);
    match e.bobber.state {
        State::Flying => {
            if e.bobber.hooked.is_some() {
                e.velocity = DVec3::ZERO;
                e.bobber.state = State::Hooked;
                return true;
            }
            if water.is_some() {
                e.velocity *= DVec3::new(0.3, 0.2, 0.3);
                e.bobber.state = State::Bobbing;
                return true;
            }
            hit_block(e, id, world);
        }
        State::Hooked => {
            let Some(hooked) = e.bobber.hooked else {
                e.bobber.state = State::Flying;
                return true;
            };
            // One the client can't look up stays where the server has it.
            if let Some(target) = world.targets.iter().find(|target| target.id == hooked) {
                let height = target.aabb.max.y - target.aabb.min.y;
                let at = target.position + DVec3::new(0.0, height * 0.8, 0.0);
                e.position = Position::from(at);
                e.interpolation = None;
            }
            return true;
        }
        State::Bobbing => bob(e, block, water),
    }
    if water.is_none() {
        e.velocity.y -= GRAVITY;
    }
    let asked = e.velocity;
    move_self(e, world, SIZE);
    update_rotation(e);
    let hit_wall = e.velocity.x != asked.x || e.velocity.z != asked.z;
    if e.bobber.state == State::Flying && (e.on_ground || hit_wall) {
        e.velocity = DVec3::ZERO;
    }
    e.velocity *= DRAG;
    true
}

/// The spring that holds it to the surface.
fn bob(e: &mut NonLivingEntity, block: BlockPos, water: Option<f64>) {
    let mut depth = e.position.y + e.velocity.y - f64::from(block.y) - water.unwrap_or(0.0);
    if depth.abs() < 0.01 {
        depth += depth.signum() * 0.1;
    }
    e.velocity.x *= 0.9;
    e.velocity.y -= depth * fastrand::f64() * 0.2;
    e.velocity.z *= 0.9;
    if water.is_some() && e.bobber.biting {
        e.velocity.y -= 0.1 * fastrand::f64() * fastrand::f64();
    }
}

/// `checkCollision`: it slows to end at the block ahead; what an entity does
/// to it, the server says.
fn hit_block(e: &mut NonLivingEntity, id: i32, world: &TickWorld<'_>) {
    let Some(hit) = block_hit(e, world, e.velocity) else {
        return;
    };
    if nearest_entity_hit(e, id, world, *e.position, hit).is_none() {
        e.velocity = e.velocity.normalize_or_zero() * hit.distance(*e.position);
    }
}

/// `FluidState.getHeight` of the water in `block`.
fn water_height(world: &TickWorld<'_>, block: BlockPos) -> Option<f64> {
    let (x, y, z) = (block.x, block.y, block.z);
    let states = world.block_state_table;
    let fluid = states
        .block_state_data(world.chunks.get_block_state(x, y, z))
        .fluid();
    (fluid.kind == FluidKind::Water)
        .then(|| crate::player::water_height(world.chunks, states, x, y, z, fluid))
}
