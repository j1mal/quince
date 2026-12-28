//! The body of a bell, which its block's model leaves out, and how it swings:
//! vanilla `BellRenderer`, `BellModel` and `BellBlockEntity`.

use glam::{Mat4, Vec3};

use super::block::model::Direction;

/// Its key in the blocks atlas.
pub const TEXTURE: &str = "entity/bell/bell_body";
/// `BellRenderer` keeps `BlockEntityRenderer.getViewDistance`.
pub const VIEW_DISTANCE: f64 = 64.0;
const TEXTURE_SIZE: [f32; 2] = [32.0; 2];

/// `BellBlockEntity`'s shaking.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    started_at: i64,
    toward: Direction,
}

impl Ring {
    const TICKS: f32 = 50.0;

    /// `BellBlockEntity.triggerEvent`: block event 1, its data the side.
    pub fn from_event(action_id: u8, data: u8, game_time: i64) -> Option<Self> {
        (action_id == 1).then(|| Self {
            started_at: game_time,
            toward: super::piston::from_3d_data_value(data.into()),
        })
    }

    /// How the body turns about its top.
    fn turn(self, game_time: i64, partial_tick: f32) -> Mat4 {
        let ticks = (game_time - self.started_at) as f32 + partial_tick;
        if !(0.0..Self::TICKS).contains(&ticks) {
            return Mat4::IDENTITY;
        }
        let angle = (ticks / std::f32::consts::PI).sin() / (4.0 + ticks / 3.0);
        match self.toward {
            Direction::North => Mat4::from_rotation_x(-angle),
            Direction::South => Mat4::from_rotation_x(angle),
            Direction::East => Mat4::from_rotation_z(-angle),
            Direction::West => Mat4::from_rotation_z(angle),
            Direction::Up | Direction::Down => Mat4::IDENTITY,
        }
    }
}

/// One face: its corners, in blocks from the block's, with their place on the
/// texture, and which way it faces.
pub struct Face {
    pub corners: [(Vec3, [f32; 2]); 4],
    pub normal: Vec3,
}

/// The body's faces.
pub fn faces(ring: Option<Ring>, game_time: i64, partial_tick: f32) -> Vec<Face> {
    let turn = ring.map_or(Mat4::IDENTITY, |ring| ring.turn(game_time, partial_tick));
    let pivot = Vec3::new(8.0, 12.0, 8.0);
    let pose = Mat4::from_translation(pivot) * turn;
    // `BellModel.createBodyLayer`, both from the pivot.
    let body = cube(
        TEXTURE_SIZE,
        [0.0, 0.0],
        Vec3::new(-3.0, -6.0, -3.0),
        [6.0, 7.0, 6.0],
    );
    let base = cube(
        TEXTURE_SIZE,
        [0.0, 13.0],
        Vec3::new(-4.0, -8.0, -4.0),
        [8.0, 2.0, 8.0],
    );
    let placed = |face: Face| Face {
        corners: face
            .corners
            .map(|(at, uv)| (pose.transform_point3(at) / 16.0, uv)),
        normal: pose.transform_vector3(face.normal),
    };
    body.into_iter().chain(base).map(placed).collect()
}

/// `ModelPart.Cube`, whose texture's top is at its lowest y.
pub(super) fn cube(
    [width, height]: [f32; 2],
    [u, v]: [f32; 2],
    from: Vec3,
    [dx, dy, dz]: [f32; 3],
) -> [Face; 6] {
    let corner = |x: u8, y: u8, z: u8| {
        from + Vec3::new(f32::from(x) * dx, f32::from(y) * dy, f32::from(z) * dz)
    };
    let face = |corners: [Vec3; 4], [u0, v0, u1, v1]: [f32; 4], normal| {
        let uvs = [[u1, v0], [u0, v0], [u0, v1], [u1, v1]];
        Face {
            corners: std::array::from_fn(|i| (corners[i], [uvs[i][0] / width, uvs[i][1] / height])),
            normal,
        }
    };
    let (a, b, c, d) = (u + dz, u + dz + dx, u + dz * 2.0 + dx, u + (dz + dx) * 2.0);
    let (side, end) = (v + dz, v + dz + dy);
    let low = [
        corner(0, 0, 0),
        corner(1, 0, 0),
        corner(1, 0, 1),
        corner(0, 0, 1),
    ];
    let high = [
        corner(0, 1, 0),
        corner(1, 1, 0),
        corner(1, 1, 1),
        corner(0, 1, 1),
    ];
    [
        face(
            [low[2], low[3], low[0], low[1]],
            [a, v, b, side],
            Vec3::NEG_Y,
        ),
        face(
            [high[1], high[0], high[3], high[2]],
            [b, side, b + dx, v],
            Vec3::Y,
        ),
        face(
            [low[0], low[3], high[3], high[0]],
            [u, side, a, end],
            Vec3::NEG_X,
        ),
        face(
            [low[1], low[0], high[0], high[1]],
            [a, side, b, end],
            Vec3::NEG_Z,
        ),
        face(
            [low[2], low[1], high[1], high[2]],
            [b, side, c, end],
            Vec3::X,
        ),
        face(
            [low[3], low[2], high[2], high[3]],
            [c, side, d, end],
            Vec3::Z,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_faces_look_outwards() {
        for face in faces(None, 0, 0.0) {
            let [a, b, c, _] = face.corners.map(|(at, _)| at);
            let normal = (b - a).cross(c - b).normalize();
            assert!(normal.dot(face.normal) > 0.99, "{:?}", face.normal);
            for (at, uv) in face.corners {
                assert!((0.25..=0.8125).contains(&at.y));
                assert!(uv.iter().all(|at| (0.0..=1.0).contains(at)));
            }
        }
    }

    #[test]
    fn it_swings_and_settles() {
        let ring = Ring::from_event(1, 3, 100);
        let lowest = |time| {
            let faces = faces(ring, time, 0.0);
            faces[0].corners[0].0
        };
        assert_ne!(lowest(105), lowest(100));
        assert_eq!(lowest(100), lowest(150));
        assert!(Ring::from_event(0, 3, 100).is_none());
    }
}
