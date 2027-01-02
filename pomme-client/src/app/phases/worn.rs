//! Draws what a recording has for modded gear on its wearer.

use glam::DVec3;

use crate::entity::recorded::Blend;
use crate::entity::worn::{PlacedQuad, recorded_gear};
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::entity_model::pack_normal;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};
use crate::renderer::pipelines::entity_renderer::{EntityRenderInfo, PackShadow};
use crate::renderer::{Renderer, glint};

/// Adds the modded gear of `info`, relative to `anchor`.
pub fn push(
    quads: &mut Vec<CustomQuad>,
    renderer: &Renderer,
    info: &EntityRenderInfo,
    anchor: DVec3,
) {
    // Drawn for the shadow only, and only the vanilla layers are.
    if info.pack_shadow == PackShadow::FirstPersonPlayer {
        return;
    }
    let recorded = recorded_gear(&info.armor, &info.curios);
    if recorded.is_empty() {
        return;
    }
    let Some(frames) = renderer.limb_frames(info, anchor) else {
        return;
    };
    // A screen's space is, which turns the normals over.
    let mirrored = info.gui_pose.is_some();
    for gear in recorded {
        let placed = gear.worn.place(&frames, info.is_baby, gear.dye);
        quads.extend(
            placed
                .iter()
                .map(|quad| custom_quad(quad, info.light, mirrored)),
        );
        if gear.shines {
            let offset = glint::offset_tint();
            let solid = placed.iter().filter(|quad| quad.blend != Blend::Emissive);
            quads.extend(solid.map(|quad| shimmer(quad, [offset[0], offset[1]])));
        }
    }
}

/// The quad once more, with the glint on it: `armor_glint_uv` of
/// armor_glint.glsl for each corner.
fn shimmer(quad: &PlacedQuad, offset: [f32; 2]) -> CustomQuad {
    let (sin, cos) = 10f32.to_radians().sin_cos();
    CustomQuad {
        texture: CustomTexture::ArmorGlint,
        render: CustomRender::ArmorGlint,
        corners: quad.corners.map(|(at, uv, _)| {
            let uv = uv * 0.16;
            CustomVertex {
                position: at.into(),
                uv: [
                    cos * uv.x - sin * uv.y + offset[0],
                    sin * uv.x + cos * uv.y + offset[1],
                ],
                color: [255; 4],
                normal: [0; 4],
                light: 0.0,
            }
        }),
    }
}

fn custom_quad(quad: &PlacedQuad, light: LightLevels, mirrored: bool) -> CustomQuad {
    let [a, b, c, d] = quad.corners.map(|(at, ..)| at);
    let normal = (c - a).cross(d - b);
    let normal = pack_normal(if mirrored { -normal } else { normal });
    let light = match quad.blend {
        Blend::Emissive => LightLevels::FULL_BRIGHT,
        Blend::Cutout | Blend::Translucent => light,
    };
    CustomQuad {
        texture: CustomTexture::Recorded(quad.texture),
        render: match quad.blend {
            Blend::Cutout => CustomRender::CutoutNoCull,
            Blend::Translucent | Blend::Emissive => CustomRender::Translucent,
        },
        corners: quad.corners.map(|(at, uv, color)| CustomVertex {
            position: at.into(),
            uv: uv.into(),
            color,
            normal,
            light: light.lane(),
        }),
    }
}
