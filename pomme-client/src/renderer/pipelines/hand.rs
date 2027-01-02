use glam::camera::rh::proj;
use glam::{Mat3, Mat4, Vec3};

use crate::player::default_skin;
use crate::player::skin::SkinData;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::entity_model::{EntityVertex, pack_normal, skin_layers};
use crate::renderer::pipelines::lightmap::Lightmap;
use crate::renderer::{rhi, shader, util};
use crate::resources::ResourceManager;
use crate::world::block::model::CardinalLightType;

const NEAR: f32 = 0.05;
const FAR: f32 = 10.0;
/// What a box takes.
const BOX_VERTICES: u32 = 36;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct HandVertex {
    position: [f32; 3],
    uv: [f32; 2],
    normal: [i8; 4],
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct HandUniform {
    mvp: [[f32; 4]; 4],
    /// The model's normals into world space, as a `mat4` for std140.
    normal_matrix: [[f32; 4]; 4],
    /// x = the player's light lane, y = `entity_light::mode`.
    light: [f32; 4],
}

/// The filled maps in the player's hands.
#[derive(Default)]
pub struct HandMaps {
    /// In the hands' space.
    pub quads: Vec<super::custom_geometry::CustomQuad>,
    /// The arms that hold them, and whether each is the right one.
    pub arms: Vec<(Mat4, bool)>,
    /// Which hands hold one, the main one first.
    pub hands: [bool; 2],
    /// What else they hold in a place of its own.
    pub blocks: [Option<HeldBlock>; 2],
}

/// A block's own model in a hand, in place of its item's.
pub struct HeldBlock {
    pub mesh: std::sync::Arc<str>,
    pub tints: std::sync::Arc<[u32]>,
    /// From the middle of the block to the hands' space.
    pub place: Mat4,
}

impl HandMaps {
    /// Puts the blocks in place of the items.
    pub fn place_blocks(
        &mut self,
        items: &mut [Option<super::held_item::HeldItemInfo>; 2],
        anims: &mut [Option<super::held_item::UseAnim>; 2],
    ) {
        for (hand, block) in self.blocks.iter_mut().enumerate() {
            let Some(block) = block.take() else { continue };
            anims[hand] = Some(super::held_item::UseAnim::Carry(block.place));
            items[hand] = Some(super::held_item::HeldItemInfo {
                display: None,
                model: block.mesh.to_string(),
                item_tints: block.tints.to_vec(),
                has_3d_model: true,
                charged_crossbow: false,
                shield: false,
            });
        }
    }
}

/// Everything the arms of a frame share.
#[derive(Clone, Copy)]
pub struct ArmView {
    /// The projection, moved with the view.
    pub view_proj: Mat4,
    pub hand_pose: Mat4,
    pub light: LightLevels,
    pub cardinal_light: CardinalLightType,
}

pub struct HandPipeline {
    pipeline: rhi::backend::RenderPipeline,
    pipeline_layout: rhi::backend::PipelineLayout,
    mvp_layout: rhi::backend::BindGroupLayout,
    skin_layout: rhi::backend::BindGroupLayout,
    /// The bare arm's or the first of a map's, then those of the second.
    mvp_sets: [Vec<rhi::backend::BindGroup>; 2],
    skin_set: rhi::backend::BindGroup,
    mvp_buffers: [Vec<rhi::backend::Buffer>; 2],
    /// The shared [`Lightmap`]'s group, set 2.
    lightmap_set: rhi::backend::BindGroup,
    vertex_buffer: rhi::backend::Buffer,
    /// Where the raised sleeves of the right and the left arm are, after the
    /// right arm's two boxes and the left's.
    raised: [std::ops::Range<u32>; 2],
    skin: rhi::backend::Texture,
    skin_sampler: rhi::backend::Sampler,
    custom_skin: bool,
}

impl HandPipeline {
    pub fn new(
        device: &rhi::backend::Device,
        targets: rhi::backend::PipelineTargets,
        resources: &dyn ResourceManager,
        lightmap: &Lightmap,
    ) -> Self {
        let mvp_layout = rhi::backend::create_bind_group_layout(device, util::VERTEX_UNIFORM);
        let skin_layout = rhi::backend::create_bind_group_layout(device, util::FRAGMENT_TEXTURE);
        let pipeline_layout = rhi::backend::create_pipeline_layout(
            device,
            &[mvp_layout, skin_layout, lightmap.layout],
            None,
        );

        let pipeline = create_pipeline(device, targets, pipeline_layout);

        let size = size_of::<HandUniform>() as u64;
        let [first, second] = ["hand_uniform", "second_hand_uniform"]
            .map(|name| util::create_uniform_sets(device, mvp_layout, size, name));
        let (mvp_sets, mvp_buffers) = ([first.0, second.0], [first.1, second.1]);

        let skin_data = load_skin(resources);
        let (skin_w, skin_h) = (skin_data.width, skin_data.height);
        let skin = upload_skin_to_gpu(device, &skin_data.pixels, skin_w, skin_h);

        let skin_sampler = rhi::backend::create_sampler(device, &rhi::SamplerDesc::NEAREST);

        let skin_set = util::create_texture_group(device, skin_layout, skin.handle(), skin_sampler);

        // Wide arms until the profile's skin (and its model flag) is fetched.
        let (vertex_buffer, raised) = create_arm_vertex_buffer(device, &skin_data);

        tracing::info!("Hand pipeline initialized (skin {skin_w}x{skin_h})");

        Self {
            pipeline,
            pipeline_layout,
            mvp_layout,
            skin_layout,
            mvp_sets,
            skin_set,
            mvp_buffers,
            lightmap_set: lightmap.group,
            vertex_buffer,
            raised,
            skin,
            skin_sampler,
            custom_skin: false,
        }
    }

    /// Draws an arm at `model`, `slot` being the first or second of the frame.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_arm(
        &mut self,
        pass: &mut rhi::backend::RenderPassEncoder,
        frame: usize,
        slot: usize,
        view: ArmView,
        model: Mat4,
        right_arm: bool,
        sleeve: bool,
    ) {
        let ArmView {
            view_proj,
            hand_pose,
            light,
            cardinal_light,
        } = view;
        let mvp = view_proj * model;
        let normal_matrix = Mat3::from_mat4(hand_pose * model).inverse().transpose();
        let uniform = HandUniform {
            mvp: mvp.to_cols_array_2d(),
            normal_matrix: Mat4::from_mat3(normal_matrix).to_cols_array_2d(),
            light: [
                light.lane(),
                crate::renderer::entity_light::mode(cardinal_light) as f32,
                0.0,
                0.0,
            ],
        };
        let bytes = bytemuck::bytes_of(&uniform);
        self.mvp_buffers[slot][frame].write(bytes);

        pass.set_pipeline(&self.pipeline);
        pass.set_bind_groups(
            0,
            &[self.mvp_sets[slot][frame], self.skin_set, self.lightmap_set],
        );
        pass.set_vertex_buffer(0, self.vertex_buffer.handle());
        let first_vertex = if right_arm { 0 } else { 2 * BOX_VERTICES };
        let raised = self.raised[usize::from(!right_arm)].clone();
        let raised = Some(raised).filter(|raised| {
            sleeve && !raised.is_empty() && crate::pack_features::Feature::SkinLayers.is_on()
        });
        // The arm's box, then its sleeve's.
        let boxes = if sleeve && raised.is_none() { 2 } else { 1 };
        pass.draw(boxes * BOX_VERTICES, 1, first_vertex, 0);
        if let Some(raised) = raised {
            pass.draw(raised.len() as u32, 1, raised.start, 0);
        }
    }

    pub fn skin_texture(&self) -> rhi::backend::TextureHandle {
        self.skin.handle()
    }

    pub fn skin_sampler(&self) -> rhi::backend::Sampler {
        self.skin_sampler
    }

    pub fn reload_skin(&mut self, device: &rhi::backend::Device, skin: &SkinData) {
        self.custom_skin = true;
        let texture = upload_skin_to_gpu(device, &skin.pixels, skin.width, skin.height);

        std::mem::replace(&mut self.skin, texture).destroy(device);
        self.skin_set.replace(
            device,
            self.skin_layout,
            &util::texture_binding(self.skin.handle(), self.skin_sampler),
        );

        let (vertex_buffer, raised) = create_arm_vertex_buffer(device, skin);
        std::mem::replace(&mut self.vertex_buffer, vertex_buffer).destroy(device);
        self.raised = raised;

        tracing::info!(
            "Skin reloaded: {}x{} (slim: {})",
            skin.width,
            skin.height,
            skin.slim
        );
    }

    /// Whether the profile's own skin is shown, not a default one.
    pub fn has_profile_skin(&self) -> bool {
        self.custom_skin
    }

    /// Shows `DefaultPlayerSkin`'s skin `index`; whether it is slim.
    pub fn reload_default_skin(
        &mut self,
        device: &rhi::backend::Device,
        resources: &dyn ResourceManager,
        index: usize,
    ) -> bool {
        let (pixels, width, height) =
            util::load_asset_png(resources, &default_skin::TEXTURES[index][0])
                .unwrap_or_else(fallback_skin);
        let slim = index < default_skin::SLIM_COUNT;
        self.reload_skin(
            device,
            &SkinData {
                pixels,
                width,
                height,
                slim,
            },
        );
        self.custom_skin = false;
        slim
    }

    pub fn recreate_pipeline(
        &mut self,
        device: &rhi::backend::Device,
        targets: rhi::backend::PipelineTargets,
    ) {
        self.pipeline.destroy(device);
        self.pipeline = create_pipeline(device, targets, self.pipeline_layout);
    }

    pub fn destroy(&mut self, device: &rhi::backend::Device) {
        for buffers in &mut self.mvp_buffers {
            util::destroy_buffers(device, buffers);
        }
        std::mem::take(&mut self.vertex_buffer).destroy(device);

        self.skin_sampler.destroy(device);
        std::mem::take(&mut self.skin).destroy(device);

        self.pipeline.destroy(device);
        self.pipeline_layout.destroy(device);
        for sets in &mut self.mvp_sets {
            util::destroy_bind_groups(device, sets.drain(..));
        }
        self.skin_set.destroy(device);
        self.mvp_layout.destroy(device);
        self.skin_layout.destroy(device);
    }
}

/// Vanilla `ItemInHandRenderer`'s `invert`: 1 for the right arm, -1 for the
/// left.
pub(super) fn arm_invert(right_arm: bool) -> f32 {
    if right_arm { 1.0 } else { -1.0 }
}

/// Vanilla `ItemInHandRenderer.renderPlayerArm`, mirrored by `invert`.
fn arm_matrix(swing_progress: f32, invert: f32) -> Mat4 {
    let sp = swing_progress;
    let sqrt_sp = sp.sqrt();
    let pi = std::f32::consts::PI;

    let x_off = -0.3 * (sqrt_sp * pi).sin();
    let y_off = 0.4 * (sqrt_sp * pi * 2.0).sin();
    let z_off = -0.4 * (sp * pi).sin();

    let swing_y = invert * (sqrt_sp * pi).sin() * 70.0_f32.to_radians();
    let swing_z = invert * (sp * sp * pi).sin() * (-20.0_f32).to_radians();

    Mat4::from_translation(Vec3::new(
        invert * (x_off + 0.64),
        y_off - 0.6,
        z_off - 0.72,
    )) * Mat4::from_rotation_y((invert * 45.0_f32).to_radians())
        * Mat4::from_rotation_y(swing_y)
        * Mat4::from_rotation_z(swing_z)
        * Mat4::from_translation(Vec3::new(-invert, 3.6, 3.5))
        * Mat4::from_rotation_z((invert * 120.0_f32).to_radians())
        * Mat4::from_rotation_x(200.0_f32.to_radians())
        * Mat4::from_rotation_y((invert * -135.0_f32).to_radians())
        * Mat4::from_translation(Vec3::new(invert * 5.6, 0.0, 0.0))
        * arm_part(invert)
}

/// `PlayerModel`'s arm pivots at (-5, 2, 0) on the right and (5, 2, 0) on the
/// left; `renderHand` sets their zRot to 0.1 and -0.1.
pub fn arm_part(invert: f32) -> Mat4 {
    let pivot = Vec3::new(invert * -5.0 / 16.0, 2.0 / 16.0, 0.0);
    Mat4::from_translation(pivot) * Mat4::from_rotation_z(invert * 0.1)
}

/// The bare arm, which also holds a map alone.
pub fn one_handed_arm(swing_progress: f32, right_arm: bool) -> Mat4 {
    arm_matrix(swing_progress, arm_invert(right_arm))
}

/// `ItemInHandRenderer.renderMapHand`: an arm on a map that both hold.
pub fn map_arm(right_arm: bool) -> Mat4 {
    let invert = arm_invert(right_arm);
    Mat4::from_rotation_y(92.0_f32.to_radians())
        * Mat4::from_rotation_x(45.0_f32.to_radians())
        * Mat4::from_rotation_z((invert * -41.0_f32).to_radians())
        * Mat4::from_translation(Vec3::new(invert * 0.3, -1.1, 0.45))
        * arm_part(invert)
}

pub fn projection(aspect: f32, hud_fov: f32) -> Mat4 {
    let mut proj = proj::directx::perspective(hud_fov, aspect, NEAR, FAR);
    proj.y_axis.y *= -1.0;
    proj
}

fn create_arm_vertex_buffer(
    device: &rhi::backend::Device,
    skin: &SkinData,
) -> (rhi::backend::Buffer, [std::ops::Range<u32>; 2]) {
    let (width, height, slim) = (skin.width, skin.height, skin.slim);
    // The right arm, then the left.
    let mut vertices = build_arm_vertices(width, height, slim, true);
    vertices.extend(build_arm_vertices(width, height, slim, false));
    let raised = [true, false].map(|right| {
        let start = vertices.len() as u32;
        let sleeve = skin_layers::bake_sleeve(&skin.pixels, width, height, slim, right);
        vertices.extend(sleeve.iter().map(hand_vertex));
        start..vertices.len() as u32
    });
    let buffer = rhi::backend::Buffer::with_data(
        device,
        "hand_vertices",
        bytemuck::cast_slice(&vertices),
        rhi::BufferUsages::VERTEX,
    );
    (buffer, raised)
}

/// An entity model's vertex as the hand's, which has Y down.
fn hand_vertex(vertex: &EntityVertex) -> HandVertex {
    let [x, y, z] = vertex.position;
    let [nx, ny, nz, _] = vertex.normal;
    HandVertex {
        position: [x, -y, z],
        uv: vertex
            .tex_coords
            .map(|uv| f32::from(uv) / f32::from(u16::MAX)),
        normal: [nx, -ny, nz, 0],
    }
}

// TODO: build the arm and sleeve from `bake_player_model`'s parts instead of
// repeating their boxes (the menu preview's `build_arm_mesh` repeats them too).
/// The arm, then its sleeve overlay (vanilla's `sleeve` cube, inflated by
/// 0.25).
fn build_arm_vertices(skin_w: u32, skin_h: u32, slim: bool, right: bool) -> Vec<HandVertex> {
    let mut verts = build_arm_box(skin_w, skin_h, slim, right, false);
    verts.extend(build_arm_box(skin_w, skin_h, slim, right, true));
    verts
}

fn build_arm_box(
    skin_w: u32,
    skin_h: u32,
    slim: bool,
    right: bool,
    sleeve: bool,
) -> Vec<HandVertex> {
    let sw = skin_w as f32;
    let sh = skin_h as f32;

    // Vanilla right arm addBox(-3, -2, -2, 4, 12, 4), or the slim layout's
    // addBox(-2, -2, -2, 3, 12, 4); the left arm's starts at x -1 either way.
    // Scaled to blocks (1/16). Model space is Y-down: y0 is the shoulder
    // end, y1 the hand end.
    let w = if slim { 3.0 } else { 4.0 };
    let x0: f32 = match (right, slim) {
        (false, _) => -1.0,
        (true, true) => -2.0,
        (true, false) => -3.0,
    } / 16.0;
    let x1: f32 = x0 + w / 16.0;
    let e: f32 = if sleeve { 0.25 / 16.0 } else { 0.0 };
    let (x0, x1) = (x0 - e, x1 + e);
    let y0: f32 = -2.0 / 16.0 - e;
    let y1: f32 = 10.0 / 16.0 + e;
    let z0: f32 = -2.0 / 16.0 - e;
    let z1: f32 = 2.0 / 16.0 + e;

    // texOffs(40, 16) on the right, (32, 48) on the left; h=12 d=4
    let (u0, v0) = match (right, sleeve) {
        (true, false) => (40.0, 16.0),
        (true, true) => (40.0, 32.0),
        (false, false) => (32.0, 48.0),
        (false, true) => (48.0, 48.0),
    };
    let h = 12.0;
    let d = 4.0;

    let u1 = u0 + d;
    let u2 = u1 + w;
    let u3 = u2 + d;
    let u4 = u3 + w;
    let v1 = v0 + d;
    let v2 = v1 + h;

    // Corner naming follows vanilla ModelPart.Cube (t* = min Z, l* = max Z)
    let t0 = [x0, y0, z0];
    let t1 = [x1, y0, z0];
    let t2 = [x1, y1, z0];
    let t3 = [x0, y1, z0];
    let l0 = [x0, y0, z1];
    let l1 = [x1, y0, z1];
    let l2 = [x1, y1, z1];
    let l3 = [x0, y1, z1];

    let mut verts = Vec::with_capacity(36);

    // UV corner order matches vanilla ModelPart.Polygon
    let mut quad = |positions: [[f32; 3]; 4], uv_px: [f32; 4], normal: Vec3| {
        let normal = pack_normal(normal);
        let ua = uv_px[0] / sw;
        let va = uv_px[1] / sh;
        let ub = uv_px[2] / sw;
        let vb = uv_px[3] / sh;
        let uvs = [[ub, va], [ua, va], [ua, vb], [ub, vb]];
        for &i in &[0usize, 1, 2, 0, 2, 3] {
            verts.push(HandVertex {
                position: positions[i],
                uv: uvs[i],
                normal,
            });
        }
    };

    quad([l1, l0, t0, t1], [u1, v0, u2, v1], Vec3::NEG_Y); // down (shoulder cap)
    quad([t2, t3, l3, l2], [u2, v1, u2 + w, v0], Vec3::Y); // up (hand cap, V reversed as vanilla)
    quad([t0, l0, l3, t3], [u0, v1, u1, v2], Vec3::NEG_X); // west (outer)
    quad([t1, t0, t3, t2], [u1, v1, u2, v2], Vec3::NEG_Z); // north (front)
    quad([l1, t1, t2, l2], [u2, v1, u3, v2], Vec3::X); // east (inner)
    quad([l0, l1, l2, l3], [u3, v1, u4, v2], Vec3::Z); // south (back)

    verts
}

/// Wide Steve's.
fn load_skin(resources: &dyn ResourceManager) -> SkinData {
    let steve = &default_skin::TEXTURES[default_skin::STEVE][0];
    let (pixels, width, height) = util::load_asset_png(resources, steve).unwrap_or_else(|| {
        tracing::warn!("Failed to load skin from {steve}, using fallback");
        fallback_skin()
    });

    SkinData {
        pixels,
        width,
        height,
        slim: false,
    }
}

fn upload_skin_to_gpu(
    device: &rhi::backend::Device,
    pixels: &[u8],
    width: u32,
    height: u32,
) -> rhi::backend::Texture {
    util::create_sampled_texture(device, "skin", pixels, width, height)
}

fn fallback_skin() -> (Vec<u8>, u32, u32) {
    let w = 64u32;
    let h = 64u32;
    let pixels = [196u8, 161, 125, 255].repeat((w * h) as usize);
    (pixels, w, h)
}

fn create_pipeline(
    device: &rhi::backend::Device,
    targets: rhi::backend::PipelineTargets,
    layout: rhi::backend::PipelineLayout,
) -> rhi::backend::RenderPipeline {
    rhi::backend::create_render_pipeline(
        device,
        targets,
        layout,
        &rhi::RenderPipelineDesc {
            depth: Some(rhi::DepthState {
                compare: rhi::CompareFunction::Less,
                ..rhi::DepthState::WRITE
            }),
            ..rhi::RenderPipelineDesc::new(
                "hand",
                shader::include_shader!("hand.vert"),
                shader::include_shader!("hand.frag"),
                &[rhi::vertex_buffer!(
                    HandVertex,
                    [Float32x3, Float32x2, Snorm8x4]
                )],
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arm_draws_its_box_then_its_sleeve() {
        let verts = build_arm_vertices(64, 64, false, true);
        assert_eq!(verts.len(), 72);
        let (arm, sleeve) = verts.split_at(36);
        let width = |v: &[HandVertex]| {
            let xs = v.iter().map(|v| v.position[0]);
            xs.clone().fold(f32::MIN, f32::max) - xs.fold(f32::MAX, f32::min)
        };
        assert!((width(sleeve) - width(arm) - 0.5 / 16.0).abs() < 1e-6);
    }

    #[test]
    fn the_left_arm_mirrors_the_right() {
        let flip = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        for swing in [0.0, 0.3, 0.7, 1.0] {
            let mirrored = flip * arm_matrix(swing, 1.0) * flip;
            assert!(
                arm_matrix(swing, -1.0).abs_diff_eq(mirrored, 1e-4),
                "swing {swing}"
            );
        }
        for slim in [false, true] {
            let x_range = |right| {
                let verts = build_arm_vertices(64, 64, slim, right);
                let xs = verts.iter().map(|v| v.position[0]);
                (
                    xs.clone().fold(f32::MAX, f32::min),
                    xs.fold(f32::MIN, f32::max),
                )
            };
            let (right_min, right_max) = x_range(true);
            assert_eq!(x_range(false), (-right_max, -right_min), "slim {slim}");
        }
    }
}
