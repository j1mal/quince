//! A see-through body drawn from its farthest face to its nearest, as 1.20.1's
//! `entityTranslucent` sorts them, so that its far side shows through it.

use glam::{Mat4, Vec3};

use super::{DrawRecord, ENTITY_ALPHA_CUTOFF, EntityInstance, Instances, MobVariant, VisEntity};
use crate::renderer::entity_model::EntityVertex;
use crate::renderer::rhi;

/// A face is two triangles.
const FACE: usize = 6;

/// One mob's faces, `mob` being its place in `vis` and `eye` where the camera
/// is from the anchor of its matrices.
pub(super) fn faces(
    vis: &[VisEntity],
    mob: usize,
    variant: &MobVariant,
    texture_set: rhi::backend::BindGroup,
    eye: Vec3,
    instances: &mut Instances,
) -> Vec<DrawRecord> {
    let v = &vis[mob];
    let mut faces = Vec::new();
    for (&(start, count), part) in variant.model.part_ranges.iter().zip(&v.part_transforms) {
        if count == 0 {
            continue;
        }
        let model = v.entity_mat * *part;
        let record = DrawRecord {
            texture_set,
            vertex_buffer: variant.vertex_buffer.handle(),
            part_start: start,
            part_count: FACE as u32,
            first_instance: instances.len() as u32,
            instance_count: 1,
        };
        instances.push(
            mob,
            EntityInstance {
                model: model.to_cols_array_2d(),
                tint: v.info.base_tint,
                overlay_color: super::NO_OVERLAY,
                uv_params: [0.0, 0.0, ENTITY_ALPHA_CUTOFF, v.info.light.lane()],
            },
        );
        let vertices = &variant.model.vertices[start as usize..(start + count) as usize];
        for (i, face) in vertices.as_chunks::<FACE>().0.iter().enumerate() {
            let part_start = start + (i * FACE) as u32;
            let far = distance(face, &model, eye);
            faces.push((
                far,
                DrawRecord {
                    part_start,
                    ..record
                },
            ));
        }
    }
    faces.sort_by(|a, b| b.0.total_cmp(&a.0));
    faces.into_iter().map(|(_, record)| record).collect()
}

/// How far the middle of a face is, squared.
fn distance(face: &[EntityVertex; FACE], model: &Mat4, eye: Vec3) -> f32 {
    let corners = face.iter().map(|vertex| Vec3::from(vertex.position));
    let (min, max) = corners.fold((Vec3::MAX, Vec3::MIN), |(min, max), at| {
        (min.min(at), max.max(at))
    });
    let middle = (min + max) * 0.5;
    model.transform_point3(middle).distance_squared(eye)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_models_far_face_is_farther() {
        let model = crate::renderer::entity_model::bake_guardian_model(true);
        let at = Mat4::from_translation(Vec3::new(0.0, 0.0, 5.0));
        for &(start, count) in &model.part_ranges {
            assert_eq!(count as usize % FACE, 0);
            // Every six vertices are one flat face.
            let part = &model.vertices[start as usize..(start + count) as usize];
            let faces = part.as_chunks::<FACE>().0;
            for face in faces {
                let same = |axis: usize| {
                    face.iter()
                        .all(|v| (v.position[axis] - face[0].position[axis]).abs() < 1.0e-4)
                };
                assert!((0..3).any(same));
            }
            let along = |sign: f32| {
                let z =
                    |face: &[EntityVertex; FACE]| face.iter().map(|v| v.position[2]).sum::<f32>();
                faces
                    .iter()
                    .max_by(|a, b| (sign * z(a)).total_cmp(&(sign * z(b))))
            };
            if let (Some(far), Some(near)) = (along(1.0), along(-1.0)) {
                assert!(distance(far, &at, Vec3::ZERO) > distance(near, &at, Vec3::ZERO));
            }
        }
    }
}
