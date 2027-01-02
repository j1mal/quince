//! Draws what a recording has for modded gear on its wearer.

use std::sync::Arc;

use glam::{DVec3, Mat4};

use crate::entity::recorded::{self};
use crate::entity::worn::{Gear, PlacedQuad, recorded_gear};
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
        push_placed(quads, &placed, info.light, mirrored, &gear);
    }
}

/// Adds what a recorded mob wears, its limbs being at `frames`.
pub fn push_on_mob(
    quads: &mut Vec<CustomQuad>,
    gear: &recorded::Gear,
    frames: &[Mat4; 6],
    light: LightLevels,
) {
    for gear in gear.worn() {
        let placed = gear.worn.place(frames, false, gear.dye);
        push_placed(quads, &placed, light, false, &gear);
    }
}

fn push_placed(
    quads: &mut Vec<CustomQuad>,
    placed: &[PlacedQuad],
    light: LightLevels,
    mirrored: bool,
    gear: &Gear,
) {
    quads.extend(placed.iter().map(|quad| custom_quad(quad, light, mirrored)));
    if let Some(trim) = &gear.trim {
        let trimmed = placed.iter().filter(|quad| quad.trims);
        quads.extend(trimmed.map(|quad| {
            let mut quad = custom_quad(quad, light, mirrored);
            quad.texture = CustomTexture::Trim(Arc::clone(trim));
            for corner in &mut quad.corners {
                corner.color = [255; 4];
            }
            quad
        }));
    }
    if gear.shines {
        let offset = glint::offset_tint();
        let solid = placed.iter().filter(|quad| !quad.blend.glows());
        quads.extend(solid.map(|quad| shimmer(quad, [offset[0], offset[1]])));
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
    let light = match quad.blend.glows() {
        true => LightLevels::FULL_BRIGHT,
        false => light,
    };
    CustomQuad {
        texture: CustomTexture::Recorded(quad.texture),
        render: quad.blend.render(),
        corners: quad.corners.map(|(at, uv, color)| CustomVertex {
            position: at.into(),
            uv: uv.into(),
            color,
            normal,
            light: light.lane(),
        }),
    }
}
