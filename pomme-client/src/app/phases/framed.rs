//! What hangs in the item frames a mod makes blocks of. The frame itself is
//! the block's model.

use glam::{DVec3, Mat4, Vec3};

use super::non_living::framed_item;
use crate::app::phases::in_game::GameState;
use crate::renderer::Renderer;
use crate::renderer::chunk::block_lighter::{self, WorldLight};
use crate::renderer::pipelines::custom_geometry::CustomQuad;
use crate::renderer::pipelines::item_entity::ItemRenderInfo;
use crate::world::block::model::Direction;
use crate::world::framed_items::hung;

/// As far as block entities are drawn here at all.
const VIEW_DISTANCE: f64 = 256.0;

pub fn renders(
    game: &GameState,
    world_light: &WorldLight,
    renderer: &mut Renderer,
    quads: &mut Vec<CustomQuad>,
    eye: DVec3,
    anchor: DVec3,
) -> Vec<ItemRenderInfo> {
    let mut items = Vec::new();
    for (pos, be) in game.chunk_store.block_entities.near(eye, VIEW_DISTANCE) {
        let Some(framed) = &be.framed else {
            continue;
        };
        if pos.center().distance_squared(eye) >= VIEW_DISTANCE * VIEW_DISTANCE {
            continue;
        }
        let state = game.chunk_store.get_block_state(pos.x, pos.y, pos.z);
        let Some(frame) = hung(game.block_registry.block_state_data(state)) else {
            continue;
        };
        let light = block_lighter::light_coords(world_light, [pos.x, pos.y, pos.z]);
        let pose = pose((pos.corner() - anchor).as_vec3() + 0.5, frame.facing);
        let hung = (i32::from(framed.rotation), frame.glows, frame.invisible);
        let stack = &framed.stack;
        if !super::maps::framed(quads, renderer, &game.maps, stack, pose, hung, light) {
            items.extend(framed_item(renderer, stack, pose, hung, light, None));
        }
    }
    items
}

/// The frame's own space about the middle of its block, its wall to the south,
/// turned as `ItemFrame.setDirection` does.
fn pose(middle: Vec3, facing: Direction) -> Mat4 {
    let (pitch, yaw) = match facing {
        Direction::Up => (-90.0, 0.0),
        Direction::Down => (90.0, 0.0),
        side => (0.0, side.data_2d() as f32 * 90.0),
    };
    Mat4::from_translation(middle)
        * Mat4::from_rotation_x(f32::to_radians(pitch))
        * Mat4::from_rotation_y((180.0_f32 - yaw).to_radians())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_has_its_wall_behind_it() {
        for facing in [
            Direction::North,
            Direction::South,
            Direction::West,
            Direction::East,
            Direction::Up,
            Direction::Down,
        ] {
            let wall = pose(Vec3::ZERO, facing).transform_vector3(Vec3::Z);
            let away = Vec3::from_array(facing.offset().map(|step| step as f32));
            assert!((wall + away).length() < 1e-5, "{facing:?}: {wall}");
        }
    }
}
