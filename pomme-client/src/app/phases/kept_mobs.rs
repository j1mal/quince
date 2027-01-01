//! The mobs that mods keep in blocks: cages, jars and the like.

use glam::{DVec3, Mat4};
use pomme_registry::builtin::EntityKind;
use simdnbt::owned::NbtCompound;
use uuid::Uuid;

use super::in_game::{GameState, entity_extras, held_items, main_hand_kind};
use crate::entity::components::{LookDirection, Position};
use crate::entity::{LivingEntity, is_living_mob};
use crate::renderer::chunk::block_lighter::{self, LightLevels, WorldLight};
use crate::renderer::pipelines::entity_renderer::{EntityRenderInfo, WHITE_TINT};

/// The mobs in jars and cages.
pub(super) fn caught_renders(
    game: &GameState,
    world_light: &WorldLight,
    partial_tick: f32,
    eye: DVec3,
) -> Vec<EntityRenderInfo> {
    use crate::world::jars;
    game.chunk_store
        .block_entities
        .near(eye, jars::VIEW_DISTANCE)
        .filter_map(|(&pos, be)| {
            let caught = be.caught.as_ref()?;
            // A mod's mob is drawn with the block's other pieces.
            let jars::Mob::Vanilla(kind) = caught.mob else {
                return None;
            };
            if kind == EntityKind::Player
                || !is_living_mob(&kind)
                || pos.center().distance_squared(eye) >= jars::VIEW_DISTANCE.powi(2)
            {
                return None;
            }
            let state = game.chunk_store.get_block_state(pos.x, pos.y, pos.z);
            let block = game.block_registry.block_state_data(state);
            if !jars::holds_mobs(block.id()) {
                return None;
            }
            let entity = caught.entity(|| kept_mob(kind, &caught.data, &game.registries));
            let y_rot = crate::world::shown_items::y_rot(block.properties().get("facing"));
            let pose = Mat4::from_scale(glam::Vec3::splat(caught.scale));
            let light = block_lighter::light_coords(world_light, [pos.x, pos.y, pos.z]);
            let place = (pos.corner() + caught.at, y_rot, pose);
            Some(kept_mob_render(game, entity, place, light, partial_tick))
        })
        .take(jars::MOST_MOBS)
        .collect()
}

/// The mob a block keeps, from its saved `data`.
pub(super) fn kept_mob(
    kind: EntityKind,
    data: &NbtCompound,
    registries: &crate::net::registry_holder::RegistryHolder,
) -> LivingEntity {
    let mut entity = LivingEntity::new(
        kind,
        Position::new(0.0, 0.0, 0.0),
        LookDirection::new(0.0, 0.0),
        Uuid::nil(),
    );
    entity.apply_spawn_data(data, registries);
    entity
}

/// `entity` drawn in a block, standing still at a place, turned and posed.
pub(super) fn kept_mob_render(
    game: &GameState,
    entity: &LivingEntity,
    (position, y_rot, pose): (DVec3, f32, Mat4),
    light: LightLevels,
    partial_tick: f32,
) -> EntityRenderInfo {
    let extras = entity_extras(
        0,
        entity,
        partial_tick,
        game.sky_state.game_time as i64,
        game.recipe_book.item_tags(),
    );
    EntityRenderInfo {
        position: position.into(),
        entity_kind: entity.entity_type,
        is_baby: entity.is_baby,
        armor: entity.armor.clone(),
        main_hand: main_hand_kind(entity),
        held_items: held_items(entity),
        body_y_rot_deg: y_rot,
        body_transform: Some(pose * extras.body_transform.unwrap_or(Mat4::IDENTITY)),
        variant_index: extras.variant_index,
        overlay_tints: extras.overlay_tints,
        overlay_variants: extras.overlay_variants,
        base_tint: extras.base_tint.unwrap_or(WHITE_TINT),
        light,
        ..Default::default()
    }
}
