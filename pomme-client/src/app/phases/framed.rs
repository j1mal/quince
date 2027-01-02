//! What hangs in the item frames a mod makes blocks of, and the items mods
//! show on their blocks. The block itself is its model.

use glam::{DVec3, Mat4, Vec3};

use super::non_living::framed_item;
use crate::app::phases::in_game::GameState;
use crate::position::BlockPos;
use crate::renderer::Renderer;
use crate::renderer::chunk::block_lighter::{self, LightLevels, WorldLight};
use crate::renderer::pipelines::custom_geometry::CustomQuad;
use crate::renderer::pipelines::entity_renderer::NO_OVERLAY;
use crate::renderer::pipelines::item_entity::ItemRenderInfo;
use crate::renderer::pipelines::sign_text::{SignFace, SignRenderInfo, Writing};
use crate::world::block::model::Direction;
use crate::world::framed_items::hung;
use crate::world::notice_boards::{self, Pinned};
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
        if let Some(Pinned::Map { id, glows }) = be.pinned
            && away < notice_boards::VIEW_DISTANCE.powi(2)
            && let Some((front, light)) = board(game, world_light, *pos, glows)
        {
            let corner = Mat4::from_translation((pos.corner() - anchor).as_vec3());
            let pose = corner * notice_boards::map_pose(front);
            super::maps::picture(quads, renderer, &game.maps, id, pose, light, true);
        }
        let framed = be.framed.as_ref();
        let framed = framed.filter(|_| away < VIEW_DISTANCE * VIEW_DISTANCE);
        if shown.is_empty() && framed.is_none() {
            continue;
        }
        let state = game.chunk_store.get_block_state(pos.x, pos.y, pos.z);
        let block = game.block_registry.block_state_data(state);
        let time = game.sky_state.game_time as i64;
        let since = time.saturating_sub(*be.since.get_or_init(|| time));
        let around = Around {
            time,
            partial_tick,
            since: since as f32 + partial_tick,
            ..Around::new(be, block.properties(), *pos, game.recipe_book.item_tags())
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

/// The paper of the notice board at `pos` and its light.
fn board(
    game: &GameState,
    world_light: &WorldLight,
    pos: BlockPos,
    glows: bool,
) -> Option<(Mat4, LightLevels)> {
    let state = game.chunk_store.get_block_state(pos.x, pos.y, pos.z);
    let block = game.block_registry.block_state_data(state);
    let front = notice_boards::front(block)?;
    let from = notice_boards::lit_from(block, [pos.x, pos.y, pos.z]);
    let light = match glows {
        true => LightLevels::FULL_BRIGHT,
        false => block_lighter::light_coords(world_light, from),
    };
    Some((front, light))
}

/// The books' pages on notice boards.
pub fn pages(game: &GameState, world_light: &WorldLight, eye: DVec3) -> Vec<SignRenderInfo> {
    let far = notice_boards::TEXT_DISTANCE;
    let near = game.chunk_store.block_entities.near(eye, far);
    near.filter_map(|(&pos, be)| {
        let Some(Pinned::Page(text)) = &be.pinned else {
            return None;
        };
        let away = pos.center().distance_squared(eye);
        if away >= far * far {
            return None;
        }
        let (pose, light) = board(game, world_light, pos, text.has_glowing_text)?;
        let writing = Writing::Page {
            text: SignFace::new(text, away < 16.0 * 16.0),
            pose,
            size: [0.625, 0.75],
        };
        Some(SignRenderInfo {
            pos,
            light,
            writing,
        })
    })
    .take(notice_boards::MOST_PAGES)
    .collect()
}

/// `ItemRenderer.renderStatic` with the display its rule asks for, for each
/// copy.
fn push_item(
    items: &mut Vec<ItemRenderInfo>,
    renderer: &mut Renderer,
    shown: &Shown,
    around: &Around,
    corner: Mat4,
    light: LightLevels,
) {
    let drawn = renderer.item_context_draw(&shown.stack, shown.display());
    let Some((model, tints, displayed)) = drawn else {
        return;
    };
    let mesh = renderer.item_mesh_info(&model);
    let solid = mesh.is_some_and(|mesh| mesh.is_block_model);
    let poses = shown.poses(&Around {
        solid,
        displayed,
        bounds: mesh.map(|mesh| [mesh.bounds_min, mesh.bounds_max]),
        ..*around
    });
    items.extend(poses.into_iter().map(|pose| ItemRenderInfo {
        item_name: model.clone(),
        outline_color: None,
        tints: tints.clone(),
        model_matrix: corner * pose * displayed,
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
