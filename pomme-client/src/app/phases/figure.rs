//! The player as a modded inventory shows it: drawn as in third person, so
//! with its pose, what it holds and its modded gear.
// TODO: the fire on one that burns, and what Carry On's arms carry.

use std::f32::consts::PI;

use glam::{DVec3, Mat4, Quat, Vec2, Vec3};
use pomme_registry::builtin::EntityKind;

use super::limb_state::LimbStates;
use super::{belt_lantern, held_blocks, limb_poses, worn};
use crate::entity::components::Position;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::pipelines::entity_renderer::{EntityRenderInfo, PackShadow};
use crate::renderer::{EntityPreview, PlayerPreview, Renderer};
use crate::world::block::render_assets::BlockRenderView;
use crate::world::maps::Maps;

/// The local player's among `entities`, as it was before its arms were moved
/// for the world.
pub fn own(entities: &[EntityRenderInfo], uuid: uuid::Uuid) -> Option<EntityRenderInfo> {
    pomme_modpack::active()?;
    let is_own = |info: &&EntityRenderInfo| {
        let shadow = info.pack_shadow;
        info.entity_kind == EntityKind::Player
            && info.player_uuid == Some(uuid)
            && matches!(shadow, PackShadow::Player | PackShadow::FirstPersonPlayer)
    };
    entities.iter().rev().find(is_own).cloned()
}

/// `preview` with `own` in it.
pub fn preview(
    (states, lanterns): (&mut LimbStates, &mut belt_lantern::Swings),
    maps: &Maps,
    ticks: (u64, f32),
    renderer: &mut Renderer,
    view: BlockRenderView<'_>,
    preview: &PlayerPreview,
    own: EntityRenderInfo,
) -> EntityPreview {
    let stand = Stand::of(preview);
    let mut info = stand.pose(own);
    let mut blocks = Vec::new();
    let mut quads = Vec::new();
    let one = std::slice::from_mut(&mut info);
    held_blocks::raise_arms(view, one);
    limb_poses::hold(states, maps, ticks, renderer, &mut quads, DVec3::ZERO, one);
    held_blocks::in_third_person(renderer, view, &mut blocks, &mut quads, DVec3::ZERO, one);
    belt_lantern::draw(lanterns, renderer, view, &mut blocks, DVec3::ZERO, one);
    worn::push(&mut quads, renderer, &info, DVec3::ZERO);
    EntityPreview {
        rect: stand.rect,
        lit_from_below: false,
        infos: vec![info],
        blocks,
        quads,
    }
}

/// Where 1.20.1's `InventoryScreen` and `CreativeModeInventoryScreen` stand it.
struct Stand {
    /// What it holds may reach over the box.
    rect: [f32; 4],
    feet: Vec2,
    scale: f32,
    /// `atan` of the cursor's way from its eyes, left and up.
    looks: Vec2,
}

impl Stand {
    fn of(preview: &PlayerPreview) -> Self {
        let [x, y, width, height] = preview.rect;
        // By 30 and 20 to the block.
        let (feet, eyes) = if preview.model_scale > 25.0 {
            (Vec2::new(25.0, 67.0), 50.0)
        } else {
            (Vec2::new(15.0, 39.0), 30.0)
        };
        let gui = preview.gui_scale;
        let feet = Vec2::new(x, y) + feet * gui;
        let away = feet - Vec2::Y * eyes * gui - Vec2::from(preview.cursor);
        let scale = preview.model_scale * gui;
        Self {
            rect: [
                x - scale,
                y - scale,
                width + 2.0 * scale,
                height + 2.0 * scale,
            ],
            feet,
            scale,
            looks: Vec2::new(
                (away.x / (40.0 * gui)).atan(),
                (away.y / (40.0 * gui)).atan(),
            ),
        }
    }

    /// `renderEntityInInventoryFollowsMouse`.
    fn pose(&self, own: EntityRenderInfo) -> EntityRenderInfo {
        let turn =
            Quat::from_rotation_z(PI) * Quat::from_rotation_x((self.looks.y * 20.0).to_radians());
        let pose = Mat4::from_translation(self.feet.extend(0.0))
            * Mat4::from_scale(Vec3::new(self.scale, self.scale, -self.scale))
            * Mat4::from_quat(turn);
        let mut info = EntityRenderInfo {
            position: Position::default(),
            body_y_rot_deg: 180.0 + self.looks.x * 20.0,
            head_y_rot_deg: 180.0 + self.looks.x * 40.0,
            head_x_rot_deg: -self.looks.y * 20.0,
            light: LightLevels::FULL_BRIGHT,
            pack_shadow: PackShadow::Player,
            outline_color: None,
            flame: None,
            skip_cull: true,
            gui_pose: Some(pose),
            ..own
        };
        info.player_arms.faces = None;
        info
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stand(cursor: (f32, f32)) -> Stand {
        Stand::of(&PlayerPreview {
            rect: [52.0, 16.0, 98.0, 140.0],
            gui_scale: 2.0,
            model_scale: 30.0,
            cursor,
            armor: [const { None }; 4],
            curios: Vec::new(),
        })
    }

    #[test]
    fn it_stands_where_the_inventory_has_it() {
        let stand = stand((102.0, 50.0));
        assert_eq!(stand.looks, Vec2::ZERO);
        let pose = stand.pose(EntityRenderInfo::default()).gui_pose.unwrap();
        let feet = pose.transform_point3(Vec3::ZERO);
        assert!((feet - Vec3::new(102.0, 150.0, 0.0)).length() < 1e-3);
        // A block up is 30 of the screen's up.
        let up = pose.transform_point3(Vec3::Y);
        assert!((up - Vec3::new(102.0, 90.0, 0.0)).length() < 1e-3);
    }

    #[test]
    fn it_looks_at_the_cursor() {
        let info = stand((302.0, 250.0)).pose(EntityRenderInfo::default());
        assert!(info.head_x_rot_deg > 0.0);
        assert!(info.head_y_rot_deg < info.body_y_rot_deg);
    }
}
