//! The blocks of the pack's mods that are drawn each frame, not meshed.

use std::cell::Cell;

use glam::DVec3;
use pomme_registry::builtin::BlockEntityKind;

use super::in_game::GameState;
use super::{mod_blocks, tool_grid};
use crate::app::input::InputState;
use crate::position::BlockPos;
use crate::renderer::Renderer;
use crate::renderer::chunk::block_lighter::{self, WorldLight};
use crate::renderer::chunk::mesh_source::MeshSource;
use crate::renderer::pipelines::custom_geometry::CustomQuad;

pub(super) struct Frame<'a> {
    pub game: &'a GameState,
    pub renderer: &'a Renderer,
    pub input: &'a InputState,
    pub light: &'a WorldLight<'a>,
    pub anchor: DVec3,
    pub partial_tick: f32,
    /// The time in the real world.
    pub millis: i64,
    /// How many caught mobs of mods this frame has drawn.
    pub caught: &'a Cell<usize>,
    /// The block looked at has an outline.
    pub outlined: bool,
    /// Whether the camera sees a block entity; `None` when it is farther than
    /// that or not in a compiled section.
    pub shown: &'a dyn Fn(&BlockPos, f64) -> Option<bool>,
}

pub(super) fn push(quads: &mut Vec<CustomQuad>, frame: &Frame) {
    let &Frame {
        game,
        renderer,
        input,
        light,
        anchor,
        partial_tick,
        millis,
        caught,
        outlined,
        shown,
    } = frame;
    let eye = renderer.camera_render_position();
    let bells = game
        .chunk_store
        .block_entities
        .near(eye, crate::world::bell::VIEW_DISTANCE);
    for (pos, be) in bells.filter(|(_, be)| be.kind == BlockEntityKind::Bell) {
        if shown(pos, crate::world::bell::VIEW_DISTANCE) == Some(true) {
            mod_blocks::push_bell(
                quads,
                renderer.uv_map(),
                crate::world::bell::faces(be.ring, game.sky_state.game_time as i64, partial_tick),
                (pos.corner() - anchor).as_vec3(),
                block_lighter::light_coords(light, [pos.x, pos.y, pos.z]),
            );
        }
    }
    let block_at = |pos: BlockPos| {
        let state = game.chunk_store.get_block_state(pos.x, pos.y, pos.z);
        game.block_registry.block_state_data(state)
    };
    for (pos, be) in game.chunk_store.block_entities.near(eye, 256.0) {
        if let Some(piece) = crate::world::paintings::piece(block_at(*pos), &be.nbt)
            && let Some(size) = renderer.painting_size(&piece.picture)
            && shown(pos, 256.0) == Some(true)
        {
            for (at, piece) in crate::world::paintings::hung(piece, *pos, size, block_at) {
                mod_blocks::push_painting(
                    quads,
                    &piece,
                    size,
                    (at.corner() - anchor).as_vec3(),
                    block_lighter::light_coords(light, [at.x, at.y, at.z]),
                );
            }
        }
        if shown(pos, mod_blocks::VIEW_DISTANCE) == Some(true) {
            mod_blocks::push_stone(
                quads,
                block_at(*pos),
                (pos.corner() - anchor).as_vec3(),
                game.sky_state.game_time as i64,
            );
        }
        mod_blocks::push_figures(
            quads,
            (block_at(*pos), *pos, be),
            &mod_blocks::Surroundings {
                globe: game.globe.as_ref(),
                tags: game.recipe_book.item_tags(),
                time: game.sky_state.game_time as i64,
                partial_tick,
                clock: crate::world::clocks::Time::of(
                    &game.dimension,
                    game.sky_state.world_day_time as i64,
                    (game.sky_state.game_time as i64, partial_tick),
                ),
                millis,
                caught,
                has_texture: &|texture| renderer.has_custom_texture(texture),
            },
            (pos.corner() - anchor).as_vec3(),
            |at| block_lighter::light_coords(light, at),
            |far| shown(pos, far) == Some(true),
        );
        let block = block_at(*pos).id();
        let now = (game.sky_state.game_time as i64, partial_tick);
        let ticks = now.0.saturating_sub(*be.since.get_or_init(|| now.0));
        let far = match crate::world::hourglasses::is_hourglass(block) {
            true => crate::world::hourglasses::VIEW_DISTANCE,
            false => crate::world::jars::VIEW_DISTANCE,
        };
        if shown(pos, far) == Some(true) {
            mod_blocks::push_fillings(
                quads,
                renderer.uv_map(),
                (block_at(*pos), &be.nbt, ticks as f32 + partial_tick),
                ((pos.corner() - anchor).as_vec3(), (eye - anchor).as_vec3()),
                block_lighter::light_coords(light, [pos.x, pos.y, pos.z]),
            );
        }
        if let Some(bubble) = crate::world::bubbles::bubble(block, *pos, now, ticks)
            && shown(pos, crate::world::bubbles::VIEW_DISTANCE) == Some(true)
        {
            mod_blocks::push_bubble(
                quads,
                renderer.uv_map(),
                &bubble,
                ((pos.corner() - anchor).as_vec3(), (eye - anchor).as_vec3()),
                block_lighter::light_coords(light, [pos.x, pos.y, pos.z]),
            );
        }
        if crate::world::block::tag_models::is_drawn(block) && shown(pos, 256.0) == Some(true) {
            crate::world::block::tag_models::push(
                quads,
                renderer.render_assets(),
                renderer.uv_map(),
                (block, &be.nbt),
                (pos.corner() - anchor).as_vec3(),
                block_lighter::light_coords(light, [pos.x, pos.y, pos.z]),
            );
        }
        if crate::world::kinetics::is_machine(block)
            && shown(pos, crate::world::kinetics::VIEW_DISTANCE) == Some(true)
        {
            crate::world::kinetics::push(
                quads,
                renderer.render_assets(),
                renderer.uv_map(),
                (block_at(*pos), *pos, &be.nbt),
                (
                    now.0 as f64 + f64::from(partial_tick),
                    ticks as f32 + partial_tick,
                ),
                (
                    glam::Mat4::from_translation((pos.corner() - anchor).as_vec3()),
                    block_lighter::light_coords(light, [pos.x, pos.y, pos.z]),
                ),
            );
        }
        if let Some(surface) = crate::world::cauldrons::surface(block_at(*pos), &be.nbt)
            && shown(pos, mod_blocks::VIEW_DISTANCE) == Some(true)
        {
            mod_blocks::push_surface(
                quads,
                renderer.uv_map(),
                &surface,
                (pos.corner() - anchor).as_vec3(),
                block_lighter::light_coords(light, [pos.x, pos.y, pos.z]),
            );
        }
    }
    crate::world::contraptions::push(
        quads,
        &game.contraptions,
        &game.non_living_store,
        (game.block_registry.render_view(), renderer.uv_map()),
        (eye, anchor),
        |pos| game.chunk_store.get_block_state(pos.x, pos.y, pos.z),
        |pos| game.chunk_store.block_entities.get(&pos),
        |at| block_lighter::light_coords(light, at),
        (game.sky_state.game_time as i64, partial_tick),
    );
    mod_blocks::push_waystones(
        quads,
        game.waystones.places(game.dimension.as_str()),
        |(x, y, z)| block_at(BlockPos::new(x, y, z)),
        eye,
        anchor,
    );
    if outlined {
        let view = tool_grid::View::new(renderer, partial_tick, anchor, eye);
        tool_grid::draw(quads, game, input, &view, millis);
    }
}
