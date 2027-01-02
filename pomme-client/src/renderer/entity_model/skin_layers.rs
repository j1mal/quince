//! The outer layer of a player's skin as raised pixels, as the mod 3D Skin
//! Layers shows it: where a skin's second layer has a pixel stands a little
//! block, not a flat sheet's spot.

use glam::{IVec2, IVec3, Vec3};

use super::{
    BakedEntityModel, EntityVertex, ModelCube, PLAYER_OVERLAY_PARTS, bake_player_model,
    cube_face_normal, cube_face_positions, generate_cube_vertices,
};
use crate::renderer::block_entity_model::{SkullKind, bake_skull_model};
use crate::renderer::chunk::mesher::pack_uv;

/// How near to the camera a player has to be for it, in blocks
/// (`renderDistanceLOD`).
pub const WITHIN: f64 = 14.0;

/// A player's head on its own, as a block.
const SKULL: &str = "skull";

/// A skin's sheet; no other size gets the layer.
const SHEET: u32 = 64;

/// `OffsetProvider`: how a part's layer is moved, in pixels, then scaled about
/// the part's pivot.
struct Fit {
    shift: Vec3,
    scale: Vec3,
}

impl Fit {
    /// `None` for what has no such layer. `first_person` is for the bare arm
    /// before the eyes.
    fn of(part: &str, slim: bool, first_person: bool) -> Option<Self> {
        let wide = if first_person { 1.1 } else { 1.15 };
        let limb = Vec3::new(wide, 1.035, wide);
        let arm = if slim { 0.499 } else { 0.998 };
        let (shift, scale) = match part {
            "jacket" => (Vec3::new(0.0, -0.2, 0.0), Vec3::new(1.05, 1.035, 1.15)),
            "left_sleeve" => (Vec3::new(arm, -0.1, 0.0), limb),
            "right_sleeve" => (Vec3::new(-arm, -0.1, 0.0), limb),
            "left_pants" | "right_pants" => (Vec3::new(0.0, -0.2, 0.0), limb),
            // Scaled about the middle of the head and raised a little; its box
            // starts 0.6 pixels lower than the head's.
            "hat" | SKULL => {
                let scale = if part == SKULL { 1.1 } else { 1.18 };
                let up = 0.6 + 4.0 - 0.64 - 4.0 / scale;
                (Vec3::new(0.0, up, 0.0), Vec3::splat(scale))
            }
            _ => return None,
        };
        Some(Self { shift, scale })
    }

    /// Moves what was baked from `from` on, in blocks with Y up.
    fn apply(&self, vertices: &mut [EntityVertex]) {
        let up = Vec3::new(1.0, -1.0, 1.0);
        for vertex in vertices {
            let at = Vec3::from(vertex.position) + self.shift * up / 16.0;
            vertex.position = (at * self.scale).to_array();
        }
    }
}

/// The faces of a box, in `cube_face_positions`' order.
const FACES: [IVec3; 6] = [
    IVec3::NEG_Z,
    IVec3::Z,
    IVec3::NEG_Y,
    IVec3::Y,
    IVec3::NEG_X,
    IVec3::X,
];

/// A box of a skin's second layer: its size in pixels, its place on the
/// sheet, and the sheet.
struct Layer<'a> {
    size: IVec3,
    sheet_at: IVec2,
    pixels: &'a [u8],
}

impl Layer<'_> {
    fn face_size(&self, face: usize) -> IVec2 {
        let IVec3 { x: w, y: h, z: d } = self.size;
        match face {
            0 | 1 => IVec2::new(w, h),
            2 | 3 => IVec2::new(w, d),
            _ => IVec2::new(d, h),
        }
    }

    fn on_face(&self, spot: IVec2, face: usize) -> bool {
        let inside = spot.cmpge(IVec2::ZERO) & spot.cmplt(self.face_size(face));
        inside.all()
    }

    /// The spot of `face` that shows the block `at`.
    fn spot(&self, at: IVec3, face: usize) -> IVec2 {
        let IVec3 { x: w, z: d, .. } = self.size;
        match face {
            0 => IVec2::new(at.x, at.y),
            1 => IVec2::new(w - 1 - at.x, at.y),
            2 | 3 => IVec2::new(at.x, d - 1 - at.z),
            4 => IVec2::new(d - 1 - at.z, at.y),
            _ => IVec2::new(at.z, at.y),
        }
    }

    /// The block behind a spot of `face`.
    fn block(&self, spot: IVec2, face: usize) -> IVec3 {
        let IVec3 { x: w, y: h, z: d } = self.size;
        match face {
            0 => IVec3::new(spot.x, spot.y, 0),
            1 => IVec3::new(w - 1 - spot.x, spot.y, d - 1),
            2 => IVec3::new(spot.x, 0, d - 1 - spot.y),
            3 => IVec3::new(spot.x, h - 1, d - 1 - spot.y),
            4 => IVec3::new(0, spot.y, d - 1 - spot.x),
            _ => IVec3::new(w - 1, spot.y, spot.x),
        }
    }

    fn on_sheet(&self, spot: IVec2, face: usize) -> IVec2 {
        let IVec3 { x: w, z: d, .. } = self.size;
        let corner = match face {
            0 => IVec2::new(d, d),
            1 => IVec2::new(2 * d + w, d),
            2 => IVec2::new(d, 0),
            3 => IVec2::new(d + w, 0),
            4 => IVec2::new(0, d),
            _ => IVec2::new(d + w, d),
        };
        self.sheet_at + corner + spot
    }

    fn alpha(&self, spot: IVec2, face: usize) -> u8 {
        let at = self.on_sheet(spot, face).as_uvec2();
        let index = (at.y * SHEET + at.x) as usize * 4 + 3;
        self.pixels.get(index).copied().unwrap_or(0)
    }

    /// Whether the spot hides the side of a neighbour with `alpha`: a full one
    /// is only hidden by a full one.
    fn hides(&self, spot: IVec2, face: usize, alpha: u8) -> bool {
        let own = self.alpha(spot, face);
        own != 0 && (alpha != u8::MAX || own == u8::MAX)
    }

    /// The sides of the blocks (`SolidPixelWrapper.addPixel`); their fronts
    /// are the box's own faces. `origin` is the box's corner.
    fn push_sides(&self, origin: Vec3, vertices: &mut Vec<EntityVertex>) {
        for face in 0..FACES.len() {
            let size = self.face_size(face);
            for spot in (0..size.y).flat_map(|v| (0..size.x).map(move |u| IVec2::new(u, v))) {
                if self.alpha(spot, face) != 0 {
                    self.push_block(spot, face, origin, vertices);
                }
            }
        }
    }

    fn push_block(&self, spot: IVec2, face: usize, origin: Vec3, out: &mut Vec<EntityVertex>) {
        let alpha = self.alpha(spot, face);
        let block = self.block(spot, face);
        let back = face ^ 1;
        let mut hidden = [false; 6];
        hidden[face] = true;
        // Edges shared with another face's blocks, each cut to a slant.
        let mut shared = Vec::new();
        let (mut at_edge, mut backed) = (false, false);
        for side in (0..FACES.len()).filter(|side| side / 2 != face / 2) {
            let next = block + FACES[side];
            let beside = self.spot(next, face);
            if self.on_face(beside, face) {
                if self.alpha(beside, face) != 0 {
                    hidden[side] = self.hides(beside, face, alpha);
                    continue;
                }
                // A gap of one before the edge, which the other face closes.
                let far = next + FACES[side];
                hidden[side] = !self.on_face(self.spot(far, face), face)
                    && self.hides(self.spot(far, side), side, alpha);
                continue;
            }
            at_edge = true;
            if self.alpha(self.spot(block, side), side) != 0 {
                backed = true;
                hidden[side] = true;
                shared.push(side);
            } else {
                backed |= self.alpha(self.spot(block - FACES[face], side), side) != 0;
            }
        }
        hidden[back] = !at_edge || backed;

        let cube = ModelCube {
            origin: origin + block.as_vec3(),
            size: Vec3::ONE,
            tex_offset: (0, 0),
            deformation: 0.0,
            mirror: false,
        };
        let positions = cube_face_positions(&cube, true);
        let middle = (self.on_sheet(spot, face).as_vec2() + 0.5) / SHEET as f32;
        let tex_coords = pack_uv(middle.x, middle.y);
        for (slot, corners) in positions.iter().enumerate() {
            if hidden[slot] {
                continue;
            }
            // The last edge that runs across this side cuts a corner off.
            let cut = (shared.iter().rev())
                .find(|&&side| side / 2 != slot / 2 && back / 2 != slot / 2)
                .map(|&side| farthest(corners, [FACES[back], FACES[side]]));
            let kept: Vec<_> = (0..4).filter(|corner| Some(*corner) != cut).collect();
            let normal = cube_face_normal(slot, true, false);
            for turn in 1..kept.len() - 1 {
                out.extend(
                    [kept[0], kept[turn], kept[turn + 1]].map(|corner| EntityVertex {
                        position: corners[corner],
                        tex_coords,
                        normal,
                    }),
                );
            }
        }
    }
}

/// The corner farthest along the first of `ways`, then the second. The corners
/// are with Y up, the ways with Y down.
fn farthest(corners: &[[f32; 3]; 4], ways: [IVec3; 2]) -> usize {
    let along = |corner: usize| {
        let at = Vec3::from(corners[corner]) * Vec3::new(1.0, -1.0, 1.0);
        ways.map(|way| at.dot(way.as_vec3()))
    };
    let mut best = 0;
    for corner in 1..corners.len() {
        let (new, old) = (along(corner), along(best));
        let ahead = new[0] - old[0];
        if ahead > 1e-4 || ahead > -1e-4 && new[1] - old[1] > 1e-4 {
            best = corner;
        }
    }
    best
}

fn bake_layer(layer: &Layer, cube: &ModelCube, fit: &Fit) -> Vec<EntityVertex> {
    let mut vertices = Vec::new();
    generate_cube_vertices(cube, SHEET, SHEET, super::FACE_ALL, true, &mut vertices);
    layer.push_sides(cube.origin, &mut vertices);
    fit.apply(&mut vertices);
    vertices
}

fn layer_of(cube: &ModelCube, pixels: &[u8], fit: &Fit) -> Vec<EntityVertex> {
    let cube = ModelCube {
        deformation: 0.0,
        ..*cube
    };
    let layer = Layer {
        size: cube.size.as_ivec3(),
        sheet_at: cube.tex_offset.into(),
        pixels,
    };
    bake_layer(&layer, &cube, fit)
}

fn has_layers(pixels: &[u8], width: u32, height: u32) -> bool {
    (width, height) == (SHEET, SHEET) && pixels.len() == (SHEET * SHEET * 4) as usize
}

/// A player's model with the skin's raised layer, or the usual one for a skin
/// of another size.
pub fn bake(pixels: &[u8], width: u32, height: u32, slim: bool) -> BakedEntityModel {
    let mut model = bake_player_model(slim);
    if !has_layers(pixels, width, height) {
        return model;
    }
    let mut vertices = Vec::new();
    let mut ranges = Vec::new();
    for (part, &(start, count)) in model.part_ranges.iter().enumerate() {
        let name = model.parts[part].name.as_str();
        let is_layer = PLAYER_OVERLAY_PARTS.iter().any(|layer| layer.name == name);
        let baked = match Fit::of(name, slim, false).filter(|_| is_layer) {
            Some(fit) => layer_of(&model.parts[part].cubes[0], pixels, &fit),
            None => model.vertices[start as usize..(start + count) as usize].to_vec(),
        };
        ranges.push((vertices.len() as u32, baked.len() as u32));
        vertices.extend(baked);
    }
    model.vertices = vertices;
    model.part_ranges = ranges;
    model
}

/// A player's head as a block: its model with the skin's raised layer.
pub fn bake_skull(pixels: &[u8]) -> Option<BakedEntityModel> {
    let mut model = bake_skull_model(SkullKind::Player);
    let fit = Fit::of(SKULL, false, false).filter(|_| has_layers(pixels, SHEET, SHEET))?;
    let [head, hat] = model.parts.first()?.cubes[..] else {
        return None;
    };
    let mut vertices = Vec::new();
    generate_cube_vertices(&head, SHEET, SHEET, super::FACE_ALL, true, &mut vertices);
    vertices.extend(layer_of(&hat, pixels, &fit));
    // Blocks' models keep vanilla's Y.
    for vertex in &mut vertices {
        vertex.position[1] *= -1.0;
        vertex.normal[1] = -vertex.normal[1];
    }
    model.part_ranges = vec![(0, vertices.len() as u32)];
    model.vertices = vertices;
    Some(model)
}

/// The raised sleeve of the arm before the eyes, with Y up; empty for a skin
/// without one.
pub fn bake_sleeve(
    pixels: &[u8],
    width: u32,
    height: u32,
    slim: bool,
    right: bool,
) -> Vec<EntityVertex> {
    let model = bake_player_model(slim);
    let name = if right { "right_sleeve" } else { "left_sleeve" };
    let part = model.parts.iter().position(|part| part.name == name);
    match (part, Fit::of(name, slim, true)) {
        (Some(part), Some(fit)) if has_layers(pixels, width, height) => {
            layer_of(&model.parts[part].cubes[0], pixels, &fit)
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(spots: &[(u32, u32)]) -> Vec<u8> {
        let mut pixels = vec![0; (SHEET * SHEET * 4) as usize];
        for (u, v) in spots {
            pixels[(v * SHEET + u) as usize * 4 + 3] = 255;
        }
        pixels
    }

    fn sides(spots: &[(u32, u32)]) -> usize {
        let layer = Layer {
            size: IVec3::new(8, 8, 8),
            sheet_at: IVec2::new(32, 0),
            pixels: &skin(spots),
        };
        let mut vertices = Vec::new();
        layer.push_sides(Vec3::ZERO, &mut vertices);
        assert_eq!(vertices.len() % 3, 0);
        vertices.len() / 3
    }

    #[test]
    fn a_skull_stands_where_the_flat_one_does() {
        let model = bake_skull(&skin(&[(40, 8)])).unwrap();
        let flat = bake_skull_model(SkullKind::Player);
        let (raised, flat) = (&model.vertices, &flat.vertices);
        assert!(raised.len() > flat.len());
        for (raised, flat) in raised.iter().zip(&flat[..36]) {
            assert_eq!(raised.position, flat.position);
            assert_eq!(raised.normal, flat.normal);
        }
        // The hat's box is a little larger than the head.
        let hat = raised[36..].iter().map(|vertex| vertex.position[1]);
        let (low, high) = hat.fold((0.0_f32, 0.0_f32), |(low, high), y| {
            (low.min(y), high.max(y))
        });
        assert!(low < -0.5 && low > -0.6, "{low}");
        assert!((0.0..0.06).contains(&high), "{high}");
    }

    #[test]
    fn a_pixel_stands_out_with_its_four_sides() {
        // In the middle of the hat's front: no back either.
        assert_eq!(sides(&[(43, 11)]), 8);
        // Two side by side hide what they share.
        assert_eq!(sides(&[(43, 11), (44, 11)]), 12);
    }

    #[test]
    fn a_pixel_at_an_edge_closes_its_back_unless_the_other_face_has_one() {
        // The front's left column, then the west face's pixel beside it.
        assert_eq!(sides(&[(40, 11)]), 10);
        // Both lose the side between them, and two sides are cut to a slant.
        assert_eq!(sides(&[(40, 11), (39, 11)]), 2 * (2 + 1 + 1));
    }

    #[test]
    fn every_spot_is_on_the_face_its_block_shows() {
        let layer = Layer {
            size: IVec3::new(4, 12, 3),
            sheet_at: IVec2::ZERO,
            pixels: &[],
        };
        for (face, step) in FACES.into_iter().enumerate() {
            let size = layer.face_size(face);
            for spot in (0..size.y).flat_map(|v| (0..size.x).map(move |u| IVec2::new(u, v))) {
                let block = layer.block(spot, face);
                assert_eq!(layer.spot(block, face), spot);
                // Out of that face there is nothing more of the box.
                let out = block + step;
                assert!(out.cmplt(IVec3::ZERO).any() || out.cmpge(layer.size).any());
            }
        }
    }

    #[test]
    fn the_hat_is_larger_about_the_middle_of_the_head() {
        let model = bake(&skin(&[]), SHEET, SHEET, false);
        let part = model.parts.iter().position(|p| p.name == "hat").unwrap();
        let (start, count) = model.part_ranges[part];
        assert_eq!(count, 36);
        let hat = &model.vertices[start as usize..][..count as usize];
        let most =
            |axis: usize| (hat.iter().map(|v| v.position[axis] * 16.0)).fold(f32::MIN, f32::max);
        assert!((most(0) - 4.72).abs() < 1e-3);
        // 8 pixels up, 4 of them scaled, less the 0.6 and plus the 0.64.
        assert!((most(1) - (4.0 + 1.18 * 4.04)).abs() < 1e-3, "{}", most(1));
    }

    #[test]
    fn a_skin_of_another_size_stays_flat() {
        let model = bake(&[255; 64 * 32 * 4], 64, 32, true);
        assert_eq!(model.vertices.len(), bake_player_model(true).vertices.len());
        assert!(bake_sleeve(&[], 64, 64, true, true).is_empty());
    }
}
