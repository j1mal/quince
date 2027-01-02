//! Draws the ghosts of [`crate::particle::ghost`] as the mob they are.

use glam::{Mat4, Vec3};
use pomme_registry::builtin::EntityKind;

use crate::entity::components::Position;
use crate::particle::ParticleStore;
use crate::renderer::Renderer;
use crate::renderer::pipelines::entity_renderer::{EntityRenderInfo, PackShadow, Visibility};

/// 1.20.1 shows it in the size of a common guardian, and our model of the
/// elder is this much larger.
const ELDER_SCALE: f32 = 2.35;

pub fn renders(
    store: &ParticleStore,
    renderer: &Renderer,
    partial_tick: f32,
) -> Vec<EntityRenderInfo> {
    let eye = renderer.camera_render_position();
    let frustum = renderer.frustum_planes();
    let seen = store.ghosts.iter().filter(|ghost| {
        let (min, max) = ghost.bounds();
        super::non_living::in_frustum(eye, &frustum, min, max)
    });
    seen.map(|ghost| {
        let (alpha, pose) = ghost.look(renderer.camera_rotation_deg(), partial_tick);
        let mut info = EntityRenderInfo {
            position: Position::from(eye),
            // No turn of its own.
            body_y_rot_deg: 180.0,
            entity_kind: EntityKind::ElderGuardian,
            base_tint: [1.0, 1.0, 1.0, alpha],
            body_transform: Some(pose * Mat4::from_scale(Vec3::splat(1.0 / ELDER_SCALE))),
            skip_cull: true,
            visibility: Visibility::Ghost,
            pack_shadow: PackShadow::Spectator,
            ..Default::default()
        };
        info.guardian.spikes = 1.0;
        info
    })
    .collect()
}
