//! The block a player's head is in, over the whole view
//! (`ScreenEffectRenderer`'s `renderTex`).

use glam::{DVec3, Mat3, Vec3};

use crate::physics::block_shape::is_collision_shape_full_block;
use crate::position::BlockPos;
use crate::renderer::chunk::atlas::AtlasRegion;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};
use crate::world::block::BlockStateData;

/// Just past the near plane.
const DISTANCE: f32 = 0.12;
/// Half the picture's height that a view 70 degrees high, the hand's, shows of
/// one as far away as it is high.
const SHOWN: f32 = 0.350_103_8;
/// A tenth of full brightness.
const SHADE: u8 = 26;

/// `isViewBlocking`, by the blocks that leave it to their shape and the ones
/// that don't.
fn hides_view(data: &BlockStateData) -> bool {
    match data.id() {
        "mud" | "soul_sand" | "ice" | "frosted_ice" | "slime_block" => true,
        _ => data.light_props().can_occlude && is_collision_shape_full_block(data),
    }
}

/// The block over the view of someone `width` wide with their eyes at `eye`
/// (`getViewBlockingState`): the first at the corners around the eyes.
pub(super) fn block_over_view<'a>(
    eye: DVec3,
    width: f64,
    block_at: impl Fn(BlockPos) -> &'a BlockStateData,
) -> Option<BlockPos> {
    let side = |bit: usize| if bit == 0 { -0.5 } else { 0.5 };
    (0..8)
        .map(|corner| {
            let off = DVec3::new(
                side(corner & 1) * width * 0.8,
                side(corner >> 1 & 1) * 0.1,
                side(corner >> 2 & 1) * width * 0.8,
            );
            BlockPos::containing(eye + off)
        })
        .find(|&pos| hides_view(block_at(pos)))
}

/// `sprite` right before a camera at `camera`, turned `orientation` and with a
/// view `fov` radians high.
pub(super) fn quad(sprite: AtlasRegion, camera: Vec3, orientation: Mat3, fov: f32) -> CustomQuad {
    let half = DISTANCE * (fov / 2.0).tan() / SHOWN;
    // From the lower left; the picture is mirrored.
    let corners = [
        ([-half, -half], [sprite.u_max, sprite.v_max]),
        ([half, -half], [sprite.u_min, sprite.v_max]),
        ([half, half], [sprite.u_min, sprite.v_min]),
        ([-half, half], [sprite.u_max, sprite.v_min]),
    ];
    CustomQuad {
        texture: CustomTexture::BlockAtlas,
        render: CustomRender::CutoutNoCull,
        corners: corners.map(|([x, y], uv)| CustomVertex {
            position: (camera + orientation * Vec3::new(x, y, -DISTANCE)).into(),
            uv,
            color: [SHADE, SHADE, SHADE, 255],
            normal: [0, 127, 0, 127],
            light: LightLevels::FULL_BRIGHT.lane(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::BlockStateTable;

    #[test]
    fn only_a_solid_block_at_the_eyes_covers_the_view() {
        let table = BlockStateTable::native();
        let over = |name: &str, eye: DVec3| {
            block_over_view(eye, 0.6, |pos| {
                let name = if pos.x == 0 { name } else { "air" };
                table.block_state_data(table.first_state_of(name).unwrap())
            })
        };
        let inside = DVec3::new(0.5, 0.5, 0.5);
        assert!(over("stone", inside).is_some());
        assert!(over("soul_sand", inside).is_some());
        assert!(over("glass", inside).is_none());
        assert!(over("oak_leaves", inside).is_none());
        assert!(over("oak_fence", inside).is_none());
        // As close as someone comes who stands at a wall.
        assert!(over("stone", DVec3::new(1.3, 0.5, 0.5)).is_none());
    }
}
