//! Shulker: `ShulkerModel`, its `setupAnim` and `ShulkerRenderer`'s turn.

use std::f32::consts::PI;

use glam::{EulerRot, Mat4, Vec3};

use super::{BakedEntityModel, PartAnim, bake_model, find_part, vbox, vpart};
use crate::physics::movement::mth_sin;
use crate::world::block::model::Direction;

/// Vanilla `ShulkerModel.createBodyLayer`, 64x64.
pub fn bake_shulker_model() -> BakedEntityModel {
    let ground = Vec3::new(0.0, 24.0, 0.0);
    bake_model(
        vec![
            vpart(
                "lid",
                None,
                ground,
                vec![vbox((0, 0), (-8.0, -16.0, -8.0), (16.0, 12.0, 16.0))],
            ),
            vpart(
                "base",
                None,
                ground,
                vec![vbox((0, 28), (-8.0, -8.0, -8.0), (16.0, 8.0, 16.0))],
            ),
            vpart(
                "head",
                None,
                Vec3::new(0.0, 12.0, 0.0),
                vec![vbox((0, 52), (-3.0, 0.0, -3.0), (6.0, 6.0, 6.0))],
            ),
        ],
        64,
        64,
    )
}

/// Vanilla `ShulkerModel.setupAnim`: the lid lifts and turns by `peek`, and
/// sways once it is more than half open. `head_y_rot` is from the body, which
/// `ShulkerRenderer` turns by half a turn.
pub fn compute_shulker_anim(
    model: &BakedEntityModel,
    peek: f32,
    age_in_ticks: f32,
    [head_x_rot, head_y_rot]: [f32; 2],
) -> PartAnim {
    let mut anim = PartAnim::default();
    let turn = (0.5 + peek) * PI;
    let sway = if turn > PI {
        mth_sin(age_in_ticks * 0.1) * 0.7
    } else {
        0.0
    };
    if let Some(lid) = find_part(&model.parts, "lid") {
        // From its place in the model, 24 down.
        let lift = mth_sin(turn) * 8.0 + sway - 8.0;
        anim.translation.push((lid, Vec3::new(0.0, lift, 0.0)));
        if peek > 0.3 {
            let twist = (mth_sin(turn) - 1.0).powi(4) * PI * 0.125;
            anim.rotation.push((lid, Vec3::new(0.0, twist, 0.0)));
        }
    }
    if let Some(head) = find_part(&model.parts, "head") {
        let look = Vec3::new(head_x_rot.to_radians(), head_y_rot.to_radians(), 0.0);
        anim.rotation.push((head, look));
    }
    anim
}

/// `ShulkerRenderer.setupRotations`: its foot against the `face` it holds.
pub fn shulker_body_transform(face: Direction) -> Mat4 {
    let quarter = PI / 2.0;
    // `Direction.getRotation` of the way it opens.
    let [x, y, z] = match face.opposite() {
        Direction::Up => [0.0; 3],
        Direction::Down => [PI, 0.0, 0.0],
        Direction::South => [quarter, 0.0, 0.0],
        Direction::North => [quarter, 0.0, PI],
        Direction::West => [quarter, 0.0, quarter],
        Direction::East => [quarter, 0.0, -quarter],
    };
    let middle = Vec3::new(0.0, 0.5, 0.0);
    Mat4::from_translation(middle)
        * Mat4::from_euler(EulerRot::XYZ, x, y, z)
        * Mat4::from_translation(-middle)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It opens away from the face it holds.
    #[test]
    fn its_foot_is_on_the_face_it_holds() {
        for face in [
            Direction::Down,
            Direction::Up,
            Direction::North,
            Direction::South,
            Direction::West,
            Direction::East,
        ] {
            let turned = shulker_body_transform(face);
            let foot = turned.transform_point3(Vec3::ZERO) - Vec3::new(0.0, 0.5, 0.0);
            assert!(
                (foot - face.step().as_vec3() * 0.5).length() < 1.0e-5,
                "{face:?}"
            );
        }
    }

    /// Shut, the lid is where the model has it; open, a block up.
    #[test]
    fn the_lid_lifts_by_a_block() {
        let model = bake_shulker_model();
        let lift = |peek| {
            compute_shulker_anim(&model, peek, 0.0, [0.0; 2]).translation[0]
                .1
                .y
        };
        assert!(lift(0.0).abs() < 1.0e-3);
        assert!((lift(1.0) + 16.0).abs() < 1.0e-3);
    }
}
