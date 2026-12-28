//! The models of copper golems' statues, which Pomme leaves out.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_3, FRAC_PI_4, PI};

use glam::Vec3;

use super::entity_model::{BakedEntityModel, EntityPart, ModelCube, bake_model_y_up};

/// A copper golem's statue standing, sitting, running and as a star, in the
/// models' own y-down space.
pub fn bake() -> Vec<BakedEntityModel> {
    let part = |name: &str, parent, offset: [f32; 3], rotation: [f32; 3], cubes| EntityPart {
        name: name.into(),
        offset: offset.into(),
        default_rotation: rotation.into(),
        cubes,
        parent,
    };
    let boxed = |tex_offset, origin: [f32; 3], size: [f32; 3], deformation| ModelCube {
        deformation,
        origin: Vec3::from(origin),
        size: Vec3::from(size),
        tex_offset,
        mirror: false,
    };
    // `CopperGolemModel.createBodyLayer`, less its own 24 down.
    let standing = vec![
        part(
            "body",
            None,
            [0.0, -5.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![boxed((0, 15), [-4.0, -6.0, -3.0], [8.0, 6.0, 6.0], 0.0)],
        ),
        part(
            "head",
            Some(0),
            [0.0, -6.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![
                boxed((0, 0), [-4.0, -5.0, -5.0], [8.0, 5.0, 10.0], 0.015),
                boxed((56, 0), [-1.0, -2.0, -6.0], [2.0, 3.0, 2.0], 0.0),
                boxed((37, 8), [-1.0, -9.0, -1.0], [2.0, 4.0, 2.0], -0.015),
                boxed((37, 0), [-2.0, -13.0, -2.0], [4.0, 4.0, 4.0], -0.015),
            ],
        ),
        part(
            "right_arm",
            Some(0),
            [-4.0, -6.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![boxed((36, 16), [-3.0, -1.0, -2.0], [3.0, 10.0, 4.0], 0.0)],
        ),
        part(
            "left_arm",
            Some(0),
            [4.0, -6.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![boxed((50, 16), [0.0, -1.0, -2.0], [3.0, 10.0, 4.0], 0.0)],
        ),
        part(
            "right_leg",
            None,
            [0.0, -5.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![boxed((0, 27), [-4.0, 0.0, -2.0], [4.0, 5.0, 4.0], 0.0)],
        ),
        part(
            "left_leg",
            None,
            [0.0, -5.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![boxed((16, 27), [0.0, 0.0, -2.0], [4.0, 5.0, 4.0], 0.0)],
        ),
    ];
    // `createSittingPoseBodyLayer`.
    let sitting = vec![
        part(
            "body",
            None,
            [0.0, -3.0, 2.325],
            [0.0, 0.0, 0.0],
            vec![
                boxed((3, 19), [-3.0, -4.0, -4.525], [6.0, 1.0, 6.0], 0.0),
                boxed((0, 15), [-4.0, -3.0, -3.525], [8.0, 6.0, 6.0], 0.0),
            ],
        ),
        part(
            "body_r1",
            Some(0),
            [0.0, -1.0, -4.325],
            [0.0, 0.0, -PI],
            vec![boxed((3, 18), [-4.0, -3.0, -2.2], [8.0, 6.0, 3.0], 0.0)],
        ),
        part(
            "head",
            Some(0),
            [0.0, -6.0, -0.2],
            [0.0, 0.0, 0.0],
            vec![
                boxed((37, 8), [-1.0, -7.0, -3.3], [2.0, 4.0, 2.0], -0.015),
                boxed((37, 0), [-2.0, -11.0, -4.3], [4.0, 4.0, 4.0], -0.015),
                boxed((0, 0), [-4.0, -3.0, -7.325], [8.0, 5.0, 10.0], 0.0),
                boxed((56, 0), [-1.0, 0.0, -8.325], [2.0, 3.0, 2.0], 0.0),
            ],
        ),
        part(
            "right_arm",
            Some(0),
            [-4.0, -5.6, -1.8],
            [0.4363, 0.0, 0.0],
            vec![],
        ),
        part(
            "right_arm_r1",
            Some(3),
            [0.0, 0.0893, 0.1198],
            [-FRAC_PI_3, 0.0, 0.0],
            vec![boxed(
                (36, 16),
                [-3.075, -0.9733, -1.9966],
                [3.0, 10.0, 4.0],
                0.0,
            )],
        ),
        part(
            "left_arm",
            Some(0),
            [4.0, -5.6, -1.7],
            [0.4363, 0.0, 0.0],
            vec![],
        ),
        part(
            "left_arm_r1",
            Some(5),
            [0.0, -0.0015, -0.0808],
            [-FRAC_PI_3, 0.0, 0.0],
            vec![boxed(
                (50, 16),
                [0.075, -1.0443, -1.8997],
                [3.0, 10.0, 4.0],
                0.0,
            )],
        ),
        part(
            "right_leg",
            None,
            [-2.1, -2.1, -2.075],
            [0.0, 0.0, 0.0],
            vec![],
        ),
        part(
            "right_leg_r1",
            Some(7),
            [0.05, -1.9, 1.075],
            [-FRAC_PI_2, 0.0, 0.0],
            vec![boxed((0, 27), [-2.0, 0.975, 0.0], [4.0, 5.0, 4.0], 0.0)],
        ),
        part(
            "left_leg",
            None,
            [2.0, -2.0, -2.075],
            [0.0, 0.0, 0.0],
            vec![],
        ),
        part(
            "left_leg_r1",
            Some(9),
            [0.05, -2.0, 1.075],
            [-FRAC_PI_2, 0.0, 0.0],
            vec![boxed((16, 27), [-2.0, 0.975, 0.0], [4.0, 5.0, 4.0], 0.0)],
        ),
    ];
    // `createRunningPoseBodyLayer`.
    let running = vec![
        part("body", None, [-1.064, -5.0, 0.0], [0.0, 0.0, 0.0], vec![]),
        part(
            "body_r1",
            Some(0),
            [1.1, 0.1, 0.7],
            [0.1204, -0.0064, -0.0779],
            vec![boxed((0, 15), [-4.02, -6.116, -3.5], [8.0, 6.0, 6.0], 0.0)],
        ),
        part(
            "head",
            Some(0),
            [0.7, -5.6, -1.8],
            [0.0, 0.0, 0.0],
            vec![
                boxed((0, 0), [-4.0, -5.1, -5.0], [8.0, 5.0, 10.0], 0.0),
                boxed((56, 0), [-1.02, -2.1, -6.0], [2.0, 3.0, 2.0], 0.0),
                boxed((37, 8), [-1.02, -9.1, -1.0], [2.0, 4.0, 2.0], -0.015),
                boxed((37, 0), [-2.0, -13.1, -2.0], [4.0, 4.0, 4.0], -0.015),
            ],
        ),
        part(
            "right_arm",
            Some(0),
            [-4.0, -6.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![],
        ),
        part(
            "right_arm_r1",
            Some(3),
            [0.7, -0.248, -1.62],
            [1.0036, 0.0, 0.0],
            vec![boxed(
                (36, 16),
                [-3.052, -1.11, -2.036],
                [3.0, 10.0, 4.0],
                0.0,
            )],
        ),
        part(
            "left_arm",
            Some(0),
            [4.0, -6.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![],
        ),
        part(
            "left_arm_r1",
            Some(5),
            [0.732, 0.0, 0.0],
            [-0.8715, -0.0535, -0.0449],
            vec![boxed((50, 16), [0.032, -1.1, -2.0], [3.0, 10.0, 4.0], 0.0)],
        ),
        part(
            "right_leg",
            None,
            [-3.064, -5.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![],
        ),
        part(
            "right_leg_r1",
            Some(7),
            [1.048, 0.0, -0.9],
            [-0.8727, 0.0, 0.0],
            vec![boxed((0, 27), [-1.856, -0.1, -1.09], [4.0, 5.0, 4.0], 0.0)],
        ),
        part(
            "left_leg",
            None,
            [0.936, -5.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![],
        ),
        part(
            "left_leg_r1",
            Some(9),
            [1.0, 0.0, 0.0],
            [FRAC_PI_4, 0.0, 0.0],
            vec![boxed((16, 27), [-2.088, -0.1, -2.0], [4.0, 5.0, 4.0], 0.0)],
        ),
    ];
    // `createStarPoseBodyLayer`.
    let star = vec![
        part(
            "body",
            None,
            [0.0, -5.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![boxed((0, 15), [-4.0, -6.0, -3.0], [8.0, 6.0, 6.0], 0.0)],
        ),
        part(
            "head",
            Some(0),
            [0.0, -6.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![
                boxed((0, 0), [-4.0, -5.0, -5.0], [8.0, 5.0, 10.0], 0.0),
                boxed((56, 0), [-1.0, -2.0, -6.0], [2.0, 3.0, 2.0], 0.0),
                boxed((37, 8), [-1.0, -9.0, -1.0], [2.0, 4.0, 2.0], -0.015),
                boxed((37, 0), [-2.0, -13.0, -2.0], [4.0, 4.0, 4.0], -0.015),
            ],
        ),
        part(
            "right_arm",
            Some(0),
            [-4.0, -6.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![],
        ),
        part(
            "right_arm_r1",
            Some(2),
            [1.0, 1.0, 0.0],
            [0.0, 0.0, 1.9199],
            vec![boxed((36, 16), [-1.5, -5.0, -2.0], [3.0, 10.0, 4.0], 0.0)],
        ),
        part(
            "left_arm",
            Some(0),
            [4.0, -6.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![],
        ),
        part(
            "left_arm_r1",
            Some(4),
            [-1.0, 1.0, 0.0],
            [0.0, 0.0, -1.9199],
            vec![boxed((50, 16), [-1.5, -5.0, -2.0], [3.0, 10.0, 4.0], 0.0)],
        ),
        part(
            "right_leg",
            None,
            [-3.0, -5.0, 0.0],
            [0.0, 0.0, 0.0],
            vec![],
        ),
        part(
            "right_leg_r1",
            Some(6),
            [0.35, 2.0, 0.01],
            [0.0, 0.0, 0.2618],
            vec![boxed((0, 27), [-2.0, -2.5, -2.0], [4.0, 5.0, 4.0], 0.0)],
        ),
        part("left_leg", None, [1.0, -5.0, 0.0], [0.0, 0.0, 0.0], vec![]),
        part(
            "left_leg_r1",
            Some(8),
            [1.65, 2.0, 0.0],
            [0.0, 0.0, -0.2618],
            vec![boxed((16, 27), [-2.0, -2.5, -2.0], [4.0, 5.0, 4.0], 0.0)],
        ),
    ];
    [standing, sitting, running, star]
        .map(|parts| bake_model_y_up(parts, 64, 64))
        .into()
}
