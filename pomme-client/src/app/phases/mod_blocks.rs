//! What renderers of mods' block entities add to the block's model.

use std::f32::consts::PI;

use glam::{DVec3, Mat4, Vec3, vec3};

use crate::renderer::chunk::atlas::AtlasUVMap;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::entity_model::pack_normal;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};
use crate::world::block::BlockStateData;
use crate::world::cauldrons::Surface;

/// `BlockEntityRenderer.getViewDistance`.
pub const VIEW_DISTANCE: f64 = 64.0;

/// The surface of what a cauldron at `origin` holds.
pub fn push_surface(
    quads: &mut Vec<CustomQuad>,
    atlas: &AtlasUVMap,
    surface: &Surface,
    origin: Vec3,
    light: LightLevels,
) {
    let sprite = atlas.get_region(surface.texture);
    let light = LightLevels::new(light.sky(), light.block().max(surface.light)).lane();
    let [_, r, g, b] = surface.color.to_be_bytes();
    let (near, far) = (2.0 / 16.0, 14.0 / 16.0);
    quads.push(CustomQuad {
        texture: CustomTexture::BlockAtlas,
        render: CustomRender::Translucent,
        corners: [(near, near), (near, far), (far, far), (far, near)].map(|(x, z)| CustomVertex {
            position: (origin + vec3(x, surface.height, z)).into(),
            uv: [
                sprite.u_min + (sprite.u_max - sprite.u_min) * x,
                sprite.v_min + (sprite.v_max - sprite.v_min) * z,
            ],
            color: [r, g, b, 255],
            normal: pack_normal(Vec3::Y),
            light,
        }),
    });
}

pub const WAYSTONE_RUNES: &str = "minecraft:textures/waystone_overlays/waystone_active.png";
/// `WaystoneModel`'s box: its corner, its size, and its place on the sheet.
const RUNES_FROM: Vec3 = vec3(-10.0, -48.0, -10.0);
const RUNES_SIZE: Vec3 = vec3(20.0, 28.0, 20.0);
const RUNES_AT: (f32, f32) = (144.0, 0.0);
const RUNES_SHEET: f32 = 256.0;

/// The glowing runes of the waystones the player has activated, as
/// `WaystoneRenderer` draws them.
pub fn push_waystones<'a>(
    quads: &mut Vec<CustomQuad>,
    known: impl Iterator<Item = (i32, i32, i32)>,
    block_at: impl Fn((i32, i32, i32)) -> &'a BlockStateData,
    camera: DVec3,
    anchor: DVec3,
) {
    let Some(texture) = crate::entity::recorded::texture_index(WAYSTONE_RUNES) else {
        return;
    };
    for (x, y, z) in known {
        // The server names either half.
        let upper = block_at((x, y, z)).properties().get("half") == Some("upper");
        let at = (x, y - i32::from(upper), z);
        let corner = DVec3::new(at.0.into(), at.1.into(), at.2.into());
        if (corner + 0.5).distance_squared(camera) >= VIEW_DISTANCE * VIEW_DISTANCE {
            continue;
        }
        let block = block_at(at);
        let Some(color) = rune_color(block.id()) else {
            continue;
        };
        let property = |name| block.properties().get(name);
        if property("half") != Some("lower") {
            continue;
        }
        // `Direction.toYRot`.
        let turn: f32 = match property("facing") {
            Some("west") => 90.0,
            Some("north") => 180.0,
            Some("east") => 270.0,
            _ => 0.0,
        };
        let pose = Mat4::from_translation((corner - anchor).as_vec3() + vec3(0.5, 0.0, 0.5))
            * Mat4::from_rotation_y(turn.to_radians())
            * Mat4::from_rotation_x(PI)
            * Mat4::from_scale(Vec3::splat(0.5 * 1.05 / 16.0));
        push_runes(quads, texture, pose, color);
    }
}

/// `WaystoneStyles`' rune colours; `None` if `block` isn't a waystone.
fn rune_color(block: &str) -> Option<[u8; 3]> {
    match block.strip_prefix("waystones:")? {
        "waystone" | "mossy_waystone" | "sandy_waystone" | "deepslate_waystone" => Some([255; 3]),
        "blackstone_waystone" => Some([0x99, 0x33, 0x33]),
        "end_stone_waystone" => Some([0x72, 0x00, 0xFF]),
        _ => None,
    }
}

/// `ModelPart.Cube` for the one box.
fn push_runes(quads: &mut Vec<CustomQuad>, texture: u16, pose: Mat4, [r, g, b]: [u8; 3]) {
    let (from, size) = (RUNES_FROM, RUNES_SIZE);
    let (u, v) = RUNES_AT;
    let corner = |x: f32, y: f32, z: f32| pose.transform_point3(from + size * vec3(x, y, z));
    let [a, b0, c, d] = [
        corner(0., 0., 0.),
        corner(1., 0., 0.),
        corner(1., 1., 0.),
        corner(0., 1., 0.),
    ];
    let [e, f, g0, h] = [
        corner(0., 0., 1.),
        corner(1., 0., 1.),
        corner(1., 1., 1.),
        corner(0., 1., 1.),
    ];
    let (u1, u2) = (u + size.z, u + size.z + size.x);
    let (u3, v1) = (u2 + size.z, v + size.z);
    let v2 = v1 + size.y;
    let faces = [
        ([f, e, a, b0], [u1, v, u2, v1]),
        ([c, d, h, g0], [u2, v1, u2 + size.x, v]),
        ([a, e, h, d], [u, v1, u1, v2]),
        ([b0, a, d, c], [u1, v1, u2, v2]),
        ([f, b0, c, g0], [u2, v1, u3, v2]),
        ([e, f, g0, h], [u3, v1, u3 + size.x, v2]),
    ];
    for (corners, [u1, v1, u2, v2]) in faces {
        let normal = pack_normal((corners[2] - corners[0]).cross(corners[3] - corners[1]));
        let uvs = [(u2, v1), (u1, v1), (u1, v2), (u2, v2)];
        quads.push(CustomQuad {
            texture: CustomTexture::Recorded(texture),
            render: CustomRender::CutoutNoCull,
            corners: std::array::from_fn(|i| CustomVertex {
                position: corners[i].into(),
                uv: [uvs[i].0 / RUNES_SHEET, uvs[i].1 / RUNES_SHEET],
                color: [r, g, b, 255],
                normal,
                light: LightLevels::FULL_BRIGHT.lane(),
            }),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runes_sit_around_the_top_of_the_stone() {
        let mut quads = Vec::new();
        let pose = Mat4::from_rotation_x(PI) * Mat4::from_scale(Vec3::splat(0.5 * 1.05 / 16.0));
        push_runes(&mut quads, 0, pose, [255; 3]);
        assert_eq!(quads.len(), 6);
        let heights = quads.iter().flat_map(|q| &q.corners).map(|v| v.position[1]);
        let (low, high) = heights.fold((9.0f32, 0.0f32), |(l, h), y| (l.min(y), h.max(y)));
        assert!((low - 0.656).abs() < 0.01 && (high - 1.575).abs() < 0.01);
        assert_eq!(rune_color("waystones:warp_plate"), None);
    }
}
