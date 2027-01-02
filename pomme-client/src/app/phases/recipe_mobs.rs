//! Draws the mobs of the recipe window.

use glam::{Mat4, Vec3};

use super::in_game::GameState;
use super::kept_mobs::{kept_mob, kept_mob_render};
use crate::entity::{is_living_mob, living_entity_dimensions, recorded};
use crate::renderer::EntityPreview;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::pipelines::entity_renderer::EntityRenderInfo;
use crate::ui::recipe_viewer::Mob;

/// What to draw for `mobs` on a screen of that size in pixels, if it has any.
pub(super) fn preview(
    game: &GameState,
    mobs: &[Mob],
    (width, height, gs): (f32, f32, f32),
) -> Option<EntityPreview> {
    let first = mobs.first()?;
    let mut preview = EntityPreview {
        rect: [0.0, 0.0, width, height],
        lit_from_below: first.lit_from_below(),
        infos: Vec::new(),
        blocks: Vec::new(),
        quads: Vec::new(),
    };
    for mob in mobs {
        match mob.kind() {
            Some(kind) if is_living_mob(&kind) => {
                let mut entity = kept_mob(kind, &Default::default(), &game.registries);
                entity.x_body_rot = mob.body_tilt();
                entity.prev_x_body_rot = entity.x_body_rot;
                if let Some(profession) = mob.profession {
                    entity.villager_profession = profession;
                }
                let size = living_entity_dimensions(&entity);
                let stand = mob.stand((size.width, size.height), gs);
                let place = (Default::default(), 0.0, Mat4::IDENTITY);
                let info = kept_mob_render(game, &entity, place, LightLevels::FULL_BRIGHT, 0.0);
                preview.infos.push(EntityRenderInfo {
                    body_y_rot_deg: stand.body_y_rot,
                    head_y_rot_deg: stand.head_y_rot,
                    head_x_rot_deg: stand.head_x_rot,
                    gui_pose: Some(stand.pose),
                    skip_cull: true,
                    ..info
                });
            }
            _ => push_recorded(&mut preview, mob, gs),
        }
    }
    Some(preview)
}

/// A mod's: its recording has no head to turn on its own.
fn push_recorded(preview: &mut EntityPreview, mob: &Mob, gs: f32) {
    let Some(recording) = recorded::of_type(mob.id) else {
        return;
    };
    let stand = mob.stand(recording.size(0), gs);
    let first = preview.quads.len();
    for mut quad in recording.pose(0, 0.0, &Default::default(), 0.0, 0.0, None) {
        for (at, ..) in &mut quad.corners {
            *at = stand.pose.transform_point3(*at);
        }
        let quads = &mut preview.quads;
        super::non_living::push_recorded(quads, &quad, Vec3::ZERO, LightLevels::FULL_BRIGHT, false);
    }
    // The screen's space is mirrored, and the normals were taken in it.
    for quad in &mut preview.quads[first..] {
        for corner in &mut quad.corners {
            let [x, y, z, _] = &mut corner.normal;
            [x, y, z].into_iter().for_each(|side| *side = -*side);
        }
    }
}
