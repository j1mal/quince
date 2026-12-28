//! What is drawn on a blackboard (`BlackboardBakedModel`): Supplementaries'.
//! The block's model is an empty one. `blackboards` in
//! `modded/compat/<mod>.json` says which blocks they are.

use std::sync::LazyLock;

use glam::{Mat4, Vec3, vec3};
use pomme_registry::builtin::BlockEntityKind;
use serde::Deserialize;
use simdnbt::owned::NbtCompound;

use super::bell::Face;
use super::block::PropMap;
use super::shown_items::y_rot;

/// As far as blocks with a renderer are looked at; the mod draws it with the
/// block, at any distance.
pub const VIEW_DISTANCE: f64 = 128.0;
/// Pixels to a side.
const SIDE: usize = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Blackboards {
    blocks: Vec<String>,
    /// Behind what isn't drawn on.
    black: String,
    /// What chalk colours.
    white: String,
}

static BLACKBOARDS: LazyLock<Option<Blackboards>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        blackboards: Option<Blackboards>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return None;
    }
    let read = |json| serde_json::from_str::<File>(json).ok()?.blackboards;
    crate::compat::FILES.iter().find_map(|(_, json)| read(json))
});

/// Every texture a drawing may show, for them to load.
pub fn textures() -> impl Iterator<Item = &'static str> {
    let boards = BLACKBOARDS.iter();
    boards.flat_map(|boards| [boards.black.as_str(), &boards.white])
}

fn of(block: &str) -> Option<&'static Blackboards> {
    let listed = |boards: &&Blackboards| boards.blocks.iter().any(|name| name == block);
    BLACKBOARDS.as_ref().filter(listed)
}

/// The entity of the block `name`, if it is a blackboard.
pub fn entity_of(name: &str) -> Option<BlockEntityKind> {
    of(name).and_then(|_| name.parse().ok())
}

/// Pixels of one colour above each other.
pub struct Stroke {
    pub texture: &'static str,
    pub color: u32,
    /// Whether it is as bright as a lamp.
    pub glows: bool,
    pub face: Face,
}

/// What is drawn on the block `name`, if it is a blackboard. A new one is all
/// black.
pub fn drawing(name: &str, props: &PropMap, nbt: &NbtCompound) -> Option<Vec<Stroke>> {
    let boards = of(name)?;
    let glows = props.get("glowing") == Some("true");
    let columns = nbt.long_array("Pixels").unwrap_or_default();
    let turn = Mat4::from_rotation_y((180.0 - y_rot(props.get("facing"))).to_radians());
    let middle = Vec3::splat(0.5);
    let pose = Mat4::from_translation(middle) * turn * Mat4::from_translation(-middle);
    let mut strokes = Vec::new();
    for x in 0..SIDE {
        let column = columns.get(x).copied().unwrap_or(0);
        let pixel = |y: usize| (column >> (y * 4) & 0xF) as u8;
        let mut top = 0;
        for y in 1..=SIDE {
            if y < SIDE && pixel(y) == pixel(top) {
                continue;
            }
            strokes.push(Stroke {
                texture: match pixel(top) {
                    0 => &boards.black,
                    _ => &boards.white,
                },
                color: chalk(pixel(top)),
                glows: glows && pixel(top) != 0,
                face: pixels(pose, x, top, y),
            });
            top = y;
        }
    }
    Some(strokes)
}

/// `BlackboardBlock.colorFromByte`: white is 1 and black 0, and orange has
/// black's number.
fn chalk(pixel: u8) -> u32 {
    match pixel {
        0 | 1 => 0xFF_FFFF,
        15 => super::maps::dye_color(1),
        dye => super::maps::dye_color(dye),
    }
}

/// Column `x`, from its pixel `top` to before `end`, counted from the top left.
fn pixels(pose: Mat4, x: usize, top: usize, end: usize) -> Face {
    let [left, right, top, end] = [x, x + 1, top, end].map(|at| at as f32 / SIDE as f32);
    let corner = |u: f32, v: f32| {
        let at = vec3(1.0 - u, 1.0 - v, 11.0 / 16.0);
        (pose.transform_point3(at), [u, v])
    };
    Face {
        corners: [
            corner(left, top),
            corner(left, end),
            corner(right, end),
            corner(right, top),
        ],
        normal: pose.transform_vector3(Vec3::NEG_Z),
    }
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    fn drawn(facing: &'static str, columns: Vec<i64>) -> Vec<Stroke> {
        let props = PropMap::from_pairs(vec![("facing", facing)]);
        let nbt = NbtCompound::from_values(vec![("Pixels".into(), NbtTag::LongArray(columns))]);
        drawing("supplementaries:blackboard", &props, &nbt).unwrap()
    }

    #[test]
    fn a_new_board_is_black() {
        let strokes = drawn("north", Vec::new());
        assert_eq!(strokes.len(), SIDE);
        assert!(
            strokes
                .iter()
                .all(|stroke| stroke.texture.contains("black"))
        );
    }

    #[test]
    fn pixels_of_one_colour_are_one_stroke() {
        // Three white ones, twelve black ones and an orange one.
        let strokes = drawn("north", vec![0xF000_0000_0000_0111_u64 as i64]);
        let colors: Vec<_> = strokes[..3].iter().map(|stroke| stroke.color).collect();
        assert_eq!(colors, [0xFF_FFFF, 0xFF_FFFF, 0xD8_7F33]);
        assert_eq!(strokes.len(), SIDE + 2);
        let last = strokes[2].face.corners.map(|(at, _)| at.y);
        assert!(last.iter().all(|y| *y <= 1.0 / 16.0));
    }

    #[test]
    fn a_board_that_is_too_wide_is_cut_off() {
        assert_eq!(drawn("east", vec![0; 5000]).len(), SIDE);
    }

    #[test]
    fn strokes_face_as_the_block_does() {
        let normal = |facing| drawn(facing, Vec::new())[0].face.normal;
        assert!((normal("north") - Vec3::NEG_Z).length() < 1e-5);
        assert!((normal("south") - Vec3::Z).length() < 1e-5);
        assert!((normal("east") - Vec3::X).length() < 1e-5);
        assert!((normal("west") - Vec3::NEG_X).length() < 1e-5);
    }
}
