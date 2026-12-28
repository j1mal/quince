//! What hangs in the item frames a mod makes blocks of, and the items mods
//! show on their blocks. The block itself is its model.

use glam::{DVec3, Mat4, Vec3};

use super::non_living::framed_item;
use crate::app::phases::in_game::GameState;
use crate::renderer::Renderer;
use crate::renderer::chunk::block_lighter::{self, LightLevels, WorldLight};
use crate::renderer::pipelines::custom_geometry::CustomQuad;
use crate::renderer::pipelines::entity_renderer::NO_OVERLAY;
use crate::renderer::pipelines::item_entity::ItemRenderInfo;
use crate::world::block::item_model::DisplayContext;
use crate::world::block::model::Direction;
use crate::world::framed_items::hung;
use crate::world::shown_items::{Around, Shown};

/// As far as block entities are drawn here at all.
const VIEW_DISTANCE: f64 = 256.0;
/// `BlockEntityRenderer.getViewDistance`.
const ITEM_DISTANCE: f64 = super::mod_blocks::VIEW_DISTANCE;

pub fn renders(
    game: &GameState,
    world_light: &WorldLight,
    renderer: &mut Renderer,
    quads: &mut Vec<CustomQuad>,
    eye: DVec3,
    anchor: DVec3,
    partial_tick: f32,
) -> Vec<ItemRenderInfo> {
    let mut items = Vec::new();
    for (pos, be) in game.chunk_store.block_entities.near(eye, VIEW_DISTANCE) {
        // Most have neither: only now is it worth asking for more.
        let away = pos.center().distance_squared(eye);
        let shown = if away < ITEM_DISTANCE * ITEM_DISTANCE {
            be.shown.as_slice()
        } else {
            &[]
        };
        let framed = be.framed.as_ref();
        let framed = framed.filter(|_| away < VIEW_DISTANCE * VIEW_DISTANCE);
        if shown.is_empty() && framed.is_none() {
            continue;
        }
        let state = game.chunk_store.get_block_state(pos.x, pos.y, pos.z);
        let block = game.block_registry.block_state_data(state);
        let around = Around {
            properties: block.properties(),
            nbt: &be.nbt,
            time: game.sky_state.game_time as i64,
            partial_tick,
            pos: *pos,
            tags: game.recipe_book.item_tags(),
            solid: false,
        };
        for shown in shown.iter().filter(|it| it.is_on(around.properties)) {
            let corner = Mat4::from_translation((pos.corner() - anchor).as_vec3());
            let up = i32::from(shown.light_above());
            let light = block_lighter::light_coords(world_light, [pos.x, pos.y + up, pos.z]);
            push_item(&mut items, renderer, shown, &around, corner, light);
        }
        let (Some(framed), Some(frame)) = (framed, hung(block)) else {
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

/// `ItemRenderer.renderStatic` with the display of a frame, for each copy.
fn push_item(
    items: &mut Vec<ItemRenderInfo>,
    renderer: &mut Renderer,
    shown: &Shown,
    around: &Around,
    corner: Mat4,
    light: LightLevels,
) {
    let drawn = renderer.item_context_draw(&shown.stack, DisplayContext::Fixed);
    let Some((model, tints, fixed)) = drawn else {
        return;
    };
    let mesh = renderer.item_mesh_info(&model);
    let solid = mesh.is_some_and(|mesh| mesh.is_block_model);
    let poses = shown.poses(&Around { solid, ..*around });
    items.extend(poses.into_iter().map(|pose| ItemRenderInfo {
        item_name: model.clone(),
        outline_color: None,
        tints: tints.clone(),
        model_matrix: corner * pose * fixed,
        light,
        overlay: NO_OVERLAY,
    }));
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
