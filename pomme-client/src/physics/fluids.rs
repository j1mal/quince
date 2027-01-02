//! Fluids and blocks that carry the player along or slow the fall: lava,
//! bubble columns and the side of a honey block.

use glam::{DVec3, dvec3};

use super::aabb::Aabb;
use super::collision::CollisionWorld;
use super::movement::water_falling_adjusted_y;
use crate::player::LocalPlayer;
use crate::position::BlockPos;
use crate::world::block::FluidKind;

/// `LivingEntity.getFluidJumpThreshold` of something as tall as a player:
/// fluid up to here is waded in, and jumped out of.
pub(super) const JUMP_THRESHOLD: f64 = 0.4;
/// The first protocol (1.21.2) whose blocks act on the player at the end of
/// the tick. Before it they did so in the middle of the move, ahead of the
/// drag.
const ACTS_AFTER_TRAVEL: i32 = 768;
/// Where honey starts to hold a falling player, and how fast they then slide.
const HONEY_FALL: f64 = -0.08;
const HONEY_FAST_FALL: f64 = -0.13;
const HONEY_SLIDE: f64 = -0.05;
/// The blocks a player's box is looked through for, which a server's size
/// attribute could otherwise make endless.
const MOST_BLOCKS: i32 = 64;

/// Whether holding jump swims up through lava, as opposed to jumping off the
/// ground through a shallow puddle of it.
pub(super) fn rises_in_lava(player: &LocalPlayer) -> bool {
    player.in_lava() && (!player.on_ground || player.lava_height > JUMP_THRESHOLD)
}

/// `LivingEntity.travelInLava` after its move: the drag, which wading leaves
/// the height out of, and a quarter of gravity.
pub(super) fn lava_drag(
    velocity: DVec3,
    height: f64,
    gravity: f64,
    is_falling: bool,
    sprinting: bool,
) -> DVec3 {
    let mut after = if height <= JUMP_THRESHOLD {
        let y = velocity.y * f64::from(0.8_f32);
        dvec3(
            velocity.x * 0.5,
            water_falling_adjusted_y(y, gravity, is_falling, sprinting),
            velocity.z * 0.5,
        )
    } else {
        velocity * 0.5
    };
    after.y -= gravity / 4.0;
    after
}

/// Lets the blocks the player is in act on them. `after_travel` is the end of
/// the tick, otherwise it is the middle of the move.
pub(super) fn act(player: &mut LocalPlayer, world: CollisionWorld<'_>, after_travel: bool) {
    let columns = after_travel == (crate::version::session_protocol() >= ACTS_AFTER_TRAVEL);
    let body = player.bounding_box();
    let falling = !after_travel && !player.on_ground;
    let (velocity, caught) = carried(
        world,
        &body,
        *player.velocity,
        columns && !player.flying,
        falling,
    );
    *player.velocity = velocity;
    if caught {
        player.fall_distance = 0.0;
    }
}

/// The `velocity` the blocks leave a mount with this `body`, in the middle of
/// its move as in 1.20.1.
pub(crate) fn carry(
    world: CollisionWorld<'_>,
    body: &Aabb,
    velocity: DVec3,
    on_ground: bool,
) -> DVec3 {
    carried(world, body, velocity, true, !on_ground).0
}

/// What the blocks in `body` make of its `velocity`, and whether they break its
/// fall.
fn carried(
    world: CollisionWorld<'_>,
    body: &Aabb,
    mut velocity: DVec3,
    columns: bool,
    honey: bool,
) -> (DVec3, bool) {
    let mut caught = false;
    let inside = body.deflate(1.0e-7);
    let (from, to) = (
        BlockPos::containing(inside.min),
        BlockPos::containing(inside.max),
    );
    for x in from.x..=to.x.min(from.x + MOST_BLOCKS) {
        for y in from.y..=to.y.min(from.y + MOST_BLOCKS) {
            for z in from.z..=to.z.min(from.z + MOST_BLOCKS) {
                let pos = BlockPos::new(x, y, z);
                let block = world.block_data(pos);
                match block.id() {
                    "bubble_column" if columns => {
                        let down = block.properties().get("drag") == Some("true");
                        let above = world.block_data(BlockPos::new(x, y + 1, z));
                        let surface =
                            above.fluid().kind == FluidKind::Empty && !above.has_collision();
                        velocity.y = column_speed(velocity.y, down, surface);
                        // `handleOnAboveBubbleColumn` leaves the fall alone.
                        caught |= !surface;
                    }
                    "honey_block" if honey && slides(body, velocity.y, pos) => {
                        velocity = slide(velocity);
                        caught = true;
                    }
                    _ => {}
                }
            }
        }
    }
    (velocity, caught)
}

/// `Entity.onAboveBubbleColumn` (`surface`) and `onInsideBubbleColumn`.
fn column_speed(y: f64, down: bool, surface: bool) -> f64 {
    match (down, surface) {
        (true, true) => (y - 0.03).max(-0.9),
        (false, true) => (y + 0.1).min(1.8),
        (true, false) => (y - 0.03).max(-0.3),
        (false, false) => (y + 0.06).min(0.7),
    }
}

/// `HoneyBlock.isSlidingDown`, for someone off the ground: beside the block,
/// not on top of it, and falling.
fn slides(body: &Aabb, fall: f64, pos: BlockPos) -> bool {
    let middle = (body.min + body.max) * 0.5;
    let reach = 0.4375 + (body.max.x - body.min.x) * 0.5;
    let beside = |at: f64, block: i32| (f64::from(block) + 0.5 - at).abs() + 1.0e-7 > reach;
    body.min.y <= f64::from(pos.y) + 0.9375 - 1.0e-7
        && fall < HONEY_FALL
        && (beside(middle.x, pos.x) || beside(middle.z, pos.z))
}

/// `HoneyBlock.doSlideMovement`.
fn slide(velocity: DVec3) -> DVec3 {
    let scale = if velocity.y < HONEY_FAST_FALL {
        HONEY_SLIDE / velocity.y
    } else {
        1.0
    };
    dvec3(velocity.x * scale, HONEY_SLIDE, velocity.z * scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::BlockStateTable;
    use crate::world::chunk::ChunkStore;

    /// A block, its properties and its height.
    type Placed<'a> = (&'a str, &'a [(&'a str, &'a str)], i32);

    fn carried_in(blocks: &[Placed<'_>], feet: DVec3, y: f64) -> (DVec3, bool) {
        let table = BlockStateTable::native();
        let chunks = ChunkStore::with_origin_chunk();
        for &(block, properties, at) in blocks {
            chunks.set_block_state(8, at, 8, table.find_state(block, properties), table);
        }
        let body = Aabb::from_center(feet, 0.3, 0.9);
        let world = CollisionWorld::new(&chunks, table);
        carried(world, &body, dvec3(0.1, y, 0.0), true, true)
    }

    #[test]
    fn a_bubble_column_pulls_by_each_of_its_blocks() {
        let feet = dvec3(8.5, 65.0, 8.5);
        for (drag, each, above) in [("false", 0.06, 0.1), ("true", -0.03, -0.03)] {
            let drag = [("drag", drag)];
            let column = |at| ("bubble_column", &drag[..], at);
            // Water or more of the column above, then open air.
            let (deep, caught) = carried_in(&[column(65), column(66), column(67)], feet, 0.0);
            assert!((deep.y - 2.0 * each).abs() < 1.0e-9 && caught);
            let (top, caught) = carried_in(&[column(65)], feet, 0.0);
            assert!((top.y - above).abs() < 1.0e-9 && !caught);
        }
        assert_eq!(column_speed(0.69, false, false), 0.7);
        assert_eq!(column_speed(1.75, false, true), 1.8);
        assert_eq!(column_speed(-0.29, true, false), -0.3);
    }

    #[test]
    fn honey_holds_whoever_falls_along_its_side() {
        let honey = [("honey_block", &[][..], 65)];
        // Against its west side, which is a sixteenth in from the cell's.
        let beside = dvec3(7.76, 65.2, 8.5);
        assert_eq!(
            carried_in(&honey, beside, -0.5),
            (dvec3(0.1 * 0.1, -0.05, 0.0), true)
        );
        assert_eq!(carried_in(&honey, beside, -0.1).0, dvec3(0.1, -0.05, 0.0));
        assert!(!carried_in(&honey, beside, -0.05).1);
        // On top, in the middle, or out of reach.
        assert!(!carried_in(&honey, dvec3(8.5, 65.94, 8.5), -0.5).1);
        assert!(!carried_in(&honey, dvec3(8.5, 65.2, 8.5), -0.5).1);
        assert!(!carried_in(&honey, dvec3(7.6, 65.2, 8.5), -0.5).1);
    }

    #[test]
    fn lava_drags_more_when_deep() {
        let velocity = dvec3(0.2, -0.2, 0.2);
        let deep = lava_drag(velocity, 1.0, 0.08, true, false);
        assert!((deep - dvec3(0.1, -0.12, 0.1)).length() < 1.0e-9);
        let shallow = lava_drag(velocity, 0.4, 0.08, true, false);
        assert!((shallow - dvec3(0.1, -0.16 - 0.005 - 0.02, 0.1)).length() < 1.0e-7);
    }
}
