//! Filled maps in the hand and in item frames (`MapRenderer`,
//! `ItemInHandRenderer`'s and `ItemFrameRenderer`'s parts for maps).
// TODO: the names of marked banners, and mods' own markers.

use std::f32::consts::PI;

use glam::{Mat4, Vec3};
use pomme_item::ItemStackData;

use crate::renderer::Renderer;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};
use crate::renderer::pipelines::hand::{HandMaps, map_arm, one_handed_arm};
use crate::renderer::pipelines::held_item::HandRenderSelection;
use crate::world::maps::{MARKERS, Maps, SIDE, id_of};

/// A quad from `min` to `max` of a map's own texels, `z` away from it, that
/// takes only the light where it is.
fn quad(
    texture: CustomTexture,
    [u0, v0, u1, v1]: [f32; 4],
    pose: Mat4,
    ([x0, y0], [x1, y1]): ([f32; 2], [f32; 2]),
    z: f32,
    light: LightLevels,
) -> CustomQuad {
    let corner = |x, y, u, v| CustomVertex {
        position: pose.transform_point3(Vec3::new(x, y, z)).to_array(),
        uv: [u, v],
        color: [255; 4],
        normal: [0; 4],
        light: light.lane(),
    };
    CustomQuad {
        texture,
        render: CustomRender::CutoutNoCull,
        corners: [
            corner(x0, y1, u0, v1),
            corner(x1, y1, u1, v1),
            corner(x1, y0, u1, v0),
            corner(x0, y0, u0, v0),
        ],
    }
}

/// `MapInstance.draw`: map `id` at `pose`, the space of its texels.
pub(super) fn picture(
    quads: &mut Vec<CustomQuad>,
    renderer: &mut Renderer,
    maps: &Maps,
    id: i32,
    pose: Mat4,
    light: LightLevels,
    framed: bool,
) {
    let Some(map) = maps.get(id) else {
        return;
    };
    if let Some(region) = renderer.map_region(id, map) {
        let whole = ([0.0; 2], [SIDE as f32; 2]);
        quads.push(quad(CustomTexture::Maps, region, pose, whole, -0.01, light));
    }
    let mut shown = 0;
    for marker in &map.markers {
        let Some(&(_, in_frames)) = MARKERS.get(marker.kind as usize) else {
            continue;
        };
        if framed && !in_frames {
            continue;
        }
        let middle = SIDE as f32 / 2.0;
        let [x, y] = [marker.x, marker.y].map(|at| f32::from(at) / 2.0 + middle);
        let pose = pose
            * Mat4::from_translation(Vec3::new(x, y, -0.02))
            * Mat4::from_rotation_z(f32::from(marker.turn) * PI / 8.0)
            * Mat4::from_scale(Vec3::new(4.0, 4.0, 3.0))
            * Mat4::from_translation(Vec3::new(-0.125, 0.125, 0.0));
        quads.push(quad(
            CustomTexture::MapMarker(marker.kind as u8),
            // Its picture's top is drawn at the greater y.
            [0.0, 1.0, 1.0, 0.0],
            pose,
            ([-1.0; 2], [1.0; 2]),
            shown as f32 * -0.001,
            light,
        ));
        shown += 1;
    }
}

/// Map `id` on its paper, which has a back.
pub(super) fn opened(
    quads: &mut Vec<CustomQuad>,
    renderer: &mut Renderer,
    maps: &Maps,
    id: i32,
    pose: Mat4,
    light: LightLevels,
) {
    let paper = CustomTexture::MapBackground {
        empty: maps.get(id).is_some(),
    };
    let whole = ([-7.0; 2], [135.0; 2]);
    quads.push(quad(paper, [0.0, 0.0, 1.0, 1.0], pose, whole, 0.0, light));
    picture(quads, renderer, maps, id, pose, light, false);
}

/// Whether a frame with `stack` has a map in it, which it draws at `pose`, its
/// own space, with its rotation, whether it glows and whether it is invisible.
pub fn framed(
    quads: &mut Vec<CustomQuad>,
    renderer: &mut Renderer,
    maps: &Maps,
    stack: &ItemStackData,
    pose: Mat4,
    (rotation, glow, invisible): (i32, bool, bool),
    light: LightLevels,
) -> bool {
    let Some(id) = id_of(stack) else {
        return false;
    };
    let pose = pose * framed_pose(rotation, invisible);
    // `ItemFrameRenderer`'s own for a glowing frame's.
    let light = if glow {
        LightLevels::new(15, 13)
    } else {
        light
    };
    picture(quads, renderer, maps, id, pose, light, true);
    true
}

fn framed_pose(rotation: i32, invisible: bool) -> Mat4 {
    let depth = if invisible { 0.5 } else { 0.4375 };
    let quarters = rotation.rem_euclid(4) as f32;
    Mat4::from_translation(Vec3::new(0.0, 0.0, depth))
        * Mat4::from_rotation_z(quarters * PI / 2.0 + PI)
        * Mat4::from_scale(Vec3::splat(1.0 / SIDE as f32))
        * Mat4::from_translation(Vec3::new(-64.0, -64.0, -1.0))
}

/// `calculateMapTilt`: 0 with the map before the eyes, 1 with it low.
fn tilt(pitch: f32) -> f32 {
    let down = (1.0 - pitch / 45.0 + 0.1).clamp(0.0, 1.0);
    -(down * PI).cos() * 0.5 + 0.5
}

/// `renderTwoHandedMap`: the arms' space, then the map's.
fn two_handed(pitch: f32, swing: f32) -> [Mat4; 2] {
    let root = (swing.sqrt() * PI).sin();
    let tilt = tilt(pitch);
    let low = -0.2 * (swing * PI).sin();
    let arms = Mat4::from_translation(Vec3::new(
        0.0,
        -low / 2.0 + 0.04 - tilt * 0.5,
        -0.4 * root - 0.72,
    )) * Mat4::from_rotation_x((tilt * -85.0).to_radians());
    let map = arms
        * Mat4::from_rotation_x((root * 20.0).to_radians())
        * Mat4::from_scale(Vec3::splat(2.0));
    [arms * Mat4::from_rotation_y(PI / 2.0), map]
}

/// `renderOneHandedMap`: the arm's space, then the map's.
fn one_handed(side: f32, swing: f32) -> [Mat4; 2] {
    let near = Mat4::from_translation(Vec3::new(side * 0.125, -0.125, 0.0));
    let root = swing.sqrt();
    let out = (root * PI).sin();
    let offset = Vec3::new(
        side * -0.5 * out,
        0.4 * (root * 2.0 * PI).sin() - 0.3 * out,
        -0.3 * (swing * PI).sin(),
    );
    let map = near
        * Mat4::from_translation(Vec3::new(side * 0.51, -0.08, -0.75) + offset)
        * Mat4::from_rotation_x((out * -45.0).to_radians())
        * Mat4::from_rotation_y((side * out * -30.0).to_radians());
    [
        near * Mat4::from_rotation_z((side * 10.0).to_radians()),
        map,
    ]
}

/// `renderMap`: from a hand's space to the texels of the map in it.
fn texels() -> Mat4 {
    Mat4::from_rotation_y(PI)
        * Mat4::from_rotation_z(PI)
        * Mat4::from_scale(Vec3::splat(0.38))
        * Mat4::from_translation(Vec3::new(-0.5, -0.5, 0.0))
        * Mat4::from_scale(Vec3::splat(1.0 / SIDE as f32))
}

/// The maps in the player's hands, the main one's stack first.
pub fn in_hands(
    renderer: &mut Renderer,
    maps: &Maps,
    stacks: [Option<&ItemStackData>; 2],
    shown: HandRenderSelection,
    swing: [f32; 2],
    main_right: bool,
    light: LightLevels,
) -> HandMaps {
    let (_, pitch) = renderer.camera_effective_look_deg();
    let ids = stacks.map(|stack| stack.and_then(id_of));
    let mut held = HandMaps {
        hands: ids.map(|id| id.is_some()),
        ..Default::default()
    };
    for (hand, id) in ids.into_iter().enumerate() {
        let Some(id) = id.filter(|_| [shown.main, shown.off][hand]) else {
            continue;
        };
        let pose = if hand == 0 && stacks[1].is_none() {
            let [arms, map] = two_handed(pitch, swing[0]);
            held.arms
                .extend([true, false].map(|right| (arms * map_arm(right), right)));
            map
        } else {
            let right = main_right == (hand == 0);
            let [arm, map] = one_handed(if right { 1.0 } else { -1.0 }, swing[hand]);
            held.arms
                .push((arm * one_handed_arm(swing[hand], right), right));
            map
        } * texels();
        held.quads.push(quad(
            CustomTexture::MapBackground {
                empty: maps.get(id).is_some(),
            },
            [0.0, 0.0, 1.0, 1.0],
            pose,
            ([-7.0; 2], [135.0; 2]),
            0.0,
            light,
        ));
        picture(&mut held.quads, renderer, maps, id, pose, light, false);
    }
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn a_map_is_upright_in_the_hand_and_faces_the_player() {
        let pose = two_handed(0.0, 0.0)[1] * texels();
        let [left_top, right_top, left_bottom] = [[0.0, 0.0], [128.0, 0.0], [0.0, 128.0]]
            .map(|[x, y]| pose.transform_point3(Vec3::new(x, y, 0.0)));
        assert!(left_top.x < right_top.x && left_top.y > left_bottom.y);
        let raised = pose.transform_point3(Vec3::new(0.0, 0.0, -1.0));
        assert!(raised.z > left_top.z, "what is on it is nearer");
    }

    #[test]
    fn looking_down_brings_the_map_up() {
        assert!(tilt(0.0) > 0.99 && tilt(90.0) < 0.01);
        let height = |pitch| two_handed(pitch, 0.0)[1].w_axis.y;
        assert!(height(60.0) > height(0.0));
    }

    #[test]
    fn a_framed_map_fills_its_block_and_turns_by_quarters() {
        let corner = |rotation| framed_pose(rotation, false).transform_point3(Vec3::ZERO);
        let depth = 0.4375 - 1.0 / 128.0;
        assert!(close(corner(0), Vec3::new(0.5, 0.5, depth)));
        assert!(close(corner(2), Vec3::new(-0.5, -0.5, depth)));
        assert!(close(corner(5), corner(1)));
    }
}
