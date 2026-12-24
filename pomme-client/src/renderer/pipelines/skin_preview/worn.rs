//! Modded gear on the inventory's player, from its recordings.

use super::*;
use crate::entity::worn::recorded_gear;
use crate::renderer::pipelines::item_entity::FrameArena;

/// The legs' pivots in vanilla model space, right then left.
const LEG_PIVOTS: [Vec3; 2] = [Vec3::new(-1.9, 12.0, 0.0), Vec3::new(1.9, 12.0, 0.0)];

pub(super) type Vertices = FrameArena<Vertex>;

pub(super) fn vertices(device: &rhi::backend::Device) -> Vertices {
    let usage = rhi::BufferUsages::VERTEX;
    FrameArena::new(device, usage, "skin_preview_worn".to_owned())
}

/// Vertices that share a texture and colour.
struct Run {
    texture: u16,
    color: [u8; 4],
    vertices: Vec<Vertex>,
}

/// Where each of [`crate::entity::worn::LIMBS`] is after the body's turn.
fn limbs(head: Mat4, arm_rots: [Vec3; 2]) -> [Mat4; 6] {
    [
        head * MODEL_TO_PREVIEW,
        MODEL_TO_PREVIEW,
        arm_part(ARM_PIVOTS[0], arm_rots[0]),
        arm_part(ARM_PIVOTS[1], arm_rots[1]),
        arm_part(LEG_PIVOTS[0], Vec3::ZERO),
        arm_part(LEG_PIVOTS[1], Vec3::ZERO),
    ]
}

fn runs(p: &PlayerPreview, limbs: &[Mat4; 6]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for (worn, dye) in recorded_gear(&p.armor, &p.curios) {
        for quad in worn.place(limbs, false, dye) {
            let color = quad.corners[0].2;
            let same = |run: &Run| run.texture == quad.texture && run.color == color;
            if !runs.last().is_some_and(same) {
                runs.push(Run {
                    texture: quad.texture,
                    color,
                    vertices: Vec::new(),
                });
            }
            if let Some(run) = runs.last_mut() {
                run.vertices.extend([0, 1, 2, 2, 3, 0].map(|i| Vertex {
                    position: quad.corners[i].0.into(),
                    uv: quad.corners[i].1.into(),
                }));
            }
        }
    }
    runs
}

impl SkinPreviewPipeline {
    /// Draws `p`'s modded gear. The head turns by `head` more than the body,
    /// whose matrix is written already.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_worn(
        &mut self,
        device: &rhi::backend::Device,
        pass: &mut rhi::backend::RenderPassEncoder,
        frame: usize,
        p: &PlayerPreview,
        textures: &CustomGeometryPipeline,
        head: Mat4,
        arm_rots: [Vec3; 2],
    ) {
        let runs = runs(p, &limbs(head, arm_rots));
        if runs.is_empty() {
            return;
        }
        let total = runs.iter().map(|run| run.vertices.len()).sum();
        self.worn.begin_frame(device, frame, total);
        pass.set_pipeline(&self.armor_pipeline);
        for run in runs {
            let first = self.worn.push(frame, &run.vertices);
            let Some(texture) = textures.recorded_texture(run.texture) else {
                continue;
            };
            let tint = run.color.map(|channel| f32::from(channel) / 255.0);
            push_preview_style(pass, tint, ARMOR_ALPHA_CUTOFF);
            pass.set_vertex_buffer(0, self.worn.buffer(frame).handle());
            pass.set_bind_groups(0, &[self.mvp_sets[frame], texture]);
            pass.draw(run.vertices.len() as u32, 1, first, 0);
        }
    }
}
