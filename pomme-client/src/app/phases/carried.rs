//! Drawing the blocks players carry in their arms.

use glam::DVec3;
use pomme_item::ItemStackData;

use super::in_game::GameState;
use crate::entity::lerp_angle;
use crate::renderer::Renderer;
use crate::renderer::chunk::block_lighter::{WorldLight, light_coords};
use crate::renderer::entity_model::PlayerArms;
use crate::renderer::pipelines::entity_renderer::NO_OVERLAY;
use crate::renderer::pipelines::held_item::{HandRenderSelection, UseAnim};
use crate::renderer::pipelines::item_entity::ItemRenderInfo;
use crate::world::block::item_model::DisplayContext;

type Hands = (
    [Option<ItemStackData>; 2],
    HandRenderSelection,
    [Option<UseAnim>; 2],
);

/// What first person shows: a carried block in place of both hands. A
/// carried creature only hides them.
// TODO: draw the creature.
pub fn in_hands(
    game: &GameState,
    items: [Option<ItemStackData>; 2],
    shown: HandRenderSelection,
    anims: [Option<UseAnim>; 2],
) -> Hands {
    let Some(carried) = game.carried.get(game.player.entity_id) else {
        return (items, shown, anims);
    };
    let place = UseAnim::Carry(carried.first_person());
    match &carried.item {
        Some(item) => (
            [Some(item.clone()), None],
            HandRenderSelection::MAIN_ONLY,
            [Some(place), None],
        ),
        None => ([None, None], HandRenderSelection::NONE, [None, None]),
    }
}

/// `arms`, reaching forward when `entity` carries something.
pub fn arms(game: &GameState, entity: i32, mut arms: PlayerArms) -> PlayerArms {
    if let Some(carried) = game.carried.get(entity) {
        arms.carrying = Some(if carried.item.is_some() { 1.0 } else { 1.3 });
    }
    arms
}

/// The blocks players hold in front of them in third person; `own` says
/// whether the local player is drawn.
pub fn renders(
    game: &GameState,
    world_light: &WorldLight,
    renderer: &mut Renderer,
    own: bool,
    partial_tick: f32,
) -> Vec<ItemRenderInfo> {
    let anchor = renderer.camera_anchor();
    let mut infos = Vec::new();
    for (id, carried) in game.carried.iter() {
        let Some(item) = &carried.item else { continue };
        let (from, to, yaw, sneaking) = if id == game.player.entity_id {
            let player = &game.player;
            if !own {
                continue;
            }
            let yaw = (player.prev_body_y_rot, player.body_y_rot);
            (player.prev_position, player.position, yaw, player.crouching)
        } else {
            let Some(other) = game.entity_store.living.get(&id) else {
                continue;
            };
            if other.is_invisible {
                continue;
            }
            let yaw = (other.prev_body_y_rot_deg, other.body_y_rot_deg);
            (other.prev_position, other.position, yaw, other.is_crouching)
        };
        let feet = from.lerp(to, f64::from(partial_tick));
        let Some((item_name, tints, _)) = renderer.item_context_draw(item, DisplayContext::None)
        else {
            continue;
        };
        let chest = (*feet + DVec3::Y).floor().as_ivec3();
        infos.push(ItemRenderInfo {
            item_name,
            outline_color: None,
            tints,
            model_matrix: carried.third_person(
                *feet - anchor,
                lerp_angle(yaw.0, yaw.1, partial_tick),
                sneaking,
            ),
            light: light_coords(world_light, chest.to_array()),
            overlay: NO_OVERLAY,
        });
    }
    infos
}
