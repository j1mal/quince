//! The shimmer on worn enchanted armour (`RenderType.armorEntityGlint`): the
//! piece's mesh once more, showing only where the piece itself is.

use super::entity_renderer::{INSTANCED_BUFFERS, SWIRL_BLEND};
use crate::renderer::{glint, rhi, shader, util};
use crate::resources::managers::ResourceManager;

/// Drawn only on what the armour just drew.
pub(super) const DEPTH: rhi::DepthState = rhi::DepthState {
    compare: rhi::CompareFunction::Equal,
    ..rhi::DepthState::READ_ONLY
};

pub(super) struct ArmorGlint {
    pub pipeline: rhi::backend::RenderPipeline,
    /// The texture, laid out as an entity's.
    pub set: rhi::backend::BindGroup,
    texture: rhi::backend::Texture,
    sampler: rhi::backend::Sampler,
    layout: rhi::backend::PipelineLayout,
}

impl ArmorGlint {
    pub fn new(
        device: &rhi::backend::Device,
        targets: rhi::backend::PipelineTargets,
        layout: rhi::backend::PipelineLayout,
        texture_layout: rhi::backend::BindGroupLayout,
        resources: &dyn ResourceManager,
    ) -> Self {
        let texture = texture(device, resources);
        let sampler = rhi::backend::create_sampler(device, &rhi::SamplerDesc::LINEAR_REPEAT);
        Self {
            pipeline: pipeline(device, targets, layout),
            set: util::create_texture_group(device, texture_layout, texture.handle(), sampler),
            texture,
            sampler,
            layout,
        }
    }

    pub fn reload(
        &mut self,
        device: &rhi::backend::Device,
        texture_layout: rhi::backend::BindGroupLayout,
        resources: &dyn ResourceManager,
    ) {
        let texture = texture(device, resources);
        self.set.destroy(device);
        self.set =
            util::create_texture_group(device, texture_layout, texture.handle(), self.sampler);
        std::mem::replace(&mut self.texture, texture).destroy(device);
    }

    pub fn recreate_pipeline(
        &mut self,
        device: &rhi::backend::Device,
        targets: rhi::backend::PipelineTargets,
    ) {
        self.pipeline.destroy(device);
        self.pipeline = pipeline(device, targets, self.layout);
    }

    pub fn destroy(&mut self, device: &rhi::backend::Device) {
        self.pipeline.destroy(device);
        self.set.destroy(device);
        std::mem::take(&mut self.texture).destroy(device);
        self.sampler.destroy(device);
    }
}

pub(super) fn texture(
    device: &rhi::backend::Device,
    resources: &dyn ResourceManager,
) -> rhi::backend::Texture {
    let (pixels, width, height) = glint::load_armor(resources);
    util::create_sampled_texture(device, "armor_glint", &pixels, width, height)
}

fn pipeline(
    device: &rhi::backend::Device,
    targets: rhi::backend::PipelineTargets,
    layout: rhi::backend::PipelineLayout,
) -> rhi::backend::RenderPipeline {
    rhi::backend::create_render_pipeline(
        device,
        targets,
        layout,
        &rhi::RenderPipelineDesc {
            cull_mode: rhi::CullMode::None,
            depth: Some(DEPTH),
            blend: Some(SWIRL_BLEND),
            ..rhi::RenderPipelineDesc::new(
                "armor_glint",
                shader::include_shader!("entity.vert"),
                shader::include_shader!("entity_glint.frag"),
                &INSTANCED_BUFFERS,
            )
        },
    )
}
