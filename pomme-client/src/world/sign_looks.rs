//! Text on signs as a pack's mods have it: where it stands on a board of
//! another size (`signs` in a compat file) and its colours (`sign_inks`, and
//! `sign_kinds` for a mod's signs with their own).

use std::sync::LazyLock;

use glam::{Mat4, Vec3};
use serde::Deserialize;

use crate::ui::pack_tooltips::{section, sections};
use crate::world::block_entity::{SignBlock, SignText, scale_color};
use crate::world::modded_signs::wood_name;

/// Boards of blocks as large as the game's pixels.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Boards {
    /// A blockstate that names `models` if the pack does have these boards.
    known_by: String,
    models: String,
    /// How high the middle of the text is on a standing and on a wall sign.
    standing: f32,
    wall: f32,
    /// How far it is from the middle of the board.
    out: f32,
    /// How much brighter ink is than the game's.
    brighter: f32,
}

/// Signs whose blocks are named `<..><wood>_sign`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Kind {
    wood: String,
    /// The part of the dye's colour its text has, 0.4 on the game's.
    ink: f32,
    /// How many pixels lower its lines are.
    down: f32,
}

static BOARDS: LazyLock<Option<Boards>> = LazyLock::new(|| {
    let boards: Boards = section("signs")?;
    let known = pomme_modpack::active()?.resource(&boards.known_by).ok()?;
    let known = String::from_utf8_lossy(&known).contains(&boards.models);
    known.then_some(boards)
});

/// The colours of text that doesn't glow, by dye.
static INKS: LazyLock<Option<[u32; 16]>> = LazyLock::new(|| {
    let inks: [String; 16] = section("sign_inks")?;
    parse_inks(&inks)
});

static KINDS: LazyLock<Vec<Kind>> = LazyLock::new(|| sections("sign_kinds").collect());

fn parse_inks(inks: &[String; 16]) -> Option<[u32; 16]> {
    let mut colors = [0; 16];
    for (color, ink) in colors.iter_mut().zip(inks) {
        *color = u32::from_str_radix(ink, 16).ok()?;
    }
    Some(colors)
}

fn kind(block: SignBlock) -> Option<&'static Kind> {
    let wood = wood_name(block.wood)?;
    KINDS.iter().find(|kind| wood.ends_with(&kind.wood))
}

/// Where the middle of a face's text is, turned the way it is read, if that
/// isn't where the game has it.
pub fn text_place(block: SignBlock, front: bool) -> Option<Mat4> {
    let boards = BOARDS.as_ref().filter(|_| !block.hanging)?;
    Some(boards.text_place(block, front))
}

impl Boards {
    fn text_place(&self, block: SignBlock, front: bool) -> Mat4 {
        let (height, back) = if block.wall {
            (self.wall, -0.4375)
        } else {
            (self.standing, 0.0)
        };
        let flip = if front { 0f32 } else { 180.0 };
        Mat4::from_translation(Vec3::new(0.5, height, 0.5))
            * Mat4::from_rotation_y((-block.angle).to_radians())
            * Mat4::from_translation(Vec3::new(0.0, 0.0, back))
            * Mat4::from_rotation_y(flip.to_radians())
            * Mat4::from_translation(Vec3::new(0.0, 0.0, self.out))
    }
}

/// How many pixels lower than the game's the lines are.
pub fn lines_down(block: SignBlock) -> f32 {
    kind(block).map_or(0.0, |kind| kind.down)
}

/// The colour a face is written in and the one around glowing text.
pub fn inks(text: &SignText, block: SignBlock, front: bool) -> (u32, u32) {
    let game = (text.ink_color(), text.dark_color());
    let Some(boards) = BOARDS.as_ref() else {
        let own = kind(block).filter(|_| !text.has_glowing_text);
        let own = own.map(|kind| scale_color(text.text_color(), kind.ink));
        return (written(text, block).or(own).unwrap_or(game.0), game.1);
    };
    // Hanging signs take the light of the way they face for text that
    // doesn't glow, the others for what is around text that does.
    let light = boards.brighter * shading(block.angle, front);
    if text.has_glowing_text {
        let dark = if text.is_black() || block.hanging {
            game.1
        } else {
            scale_color(text.text_color(), 0.4 * light)
        };
        return (game.0, dark);
    }
    let ink = written(text, block).unwrap_or_else(|| {
        let part = kind(block).map_or(0.4, |kind| kind.ink);
        scale_color(text.text_color(), part * light)
    });
    (ink, ink)
}

/// The colour text is typed in.
pub fn typed_ink(text: &SignText) -> u32 {
    let ink = INKS.as_ref().filter(|_| !text.has_glowing_text);
    ink.map_or_else(|| text.ink_color(), |inks| inks[text.color])
}

/// The pack's own ink, which only signs that stand or are on a wall and are
/// drawn the game's way have.
fn written(text: &SignText, block: SignBlock) -> Option<u32> {
    let inks = INKS.as_ref()?;
    let own = text.has_glowing_text || block.hanging || kind(block).is_some();
    (!own).then(|| inks[text.color])
}

/// Moonlight's `ColorUtils.getShading` for the way a sign's face looks. The
/// back is turned the other way about, not around, as Amendments has it.
fn shading(angle: f32, front: bool) -> f32 {
    let (x, z) = if front { -angle } else { angle }.to_radians().sin_cos();
    let light = Vec3::new(0.2, 1.0, -0.7).normalize();
    let dot = light.dot(Vec3::new(x, 0.0, z)).abs();
    (dot * 0.6 + 0.4).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boards() -> Boards {
        let file = include_str!("../../../modded/compat/amendments.json");
        let mut file: serde_json::Value = serde_json::from_str(file).unwrap();
        serde_json::from_value(file["signs"].take()).unwrap()
    }

    fn sign(wall: bool, angle: f32) -> SignBlock {
        SignBlock {
            hanging: false,
            wall,
            attached: false,
            wood: 0,
            angle,
        }
    }

    /// The boards go from 7 to 16 and from 4 to 13 pixels up, 2 thick.
    #[test]
    fn text_is_just_before_the_packs_boards() {
        let middle = |wall, angle, front| {
            let place = boards().text_place(sign(wall, angle), front);
            place.transform_point3(Vec3::ZERO)
        };
        // Facing south, then north.
        let front = middle(false, 0.0, true);
        assert!(front.z > 9.0 / 16.0 && front.z < 9.1 / 16.0);
        assert!((front.y - 11.5 / 16.0).abs() < 0.02);
        let back = middle(false, 0.0, false);
        assert!(back.z < 7.0 / 16.0 && back.z > 6.9 / 16.0);
        let wall = middle(true, 180.0, true);
        assert!(wall.z < 14.0 / 16.0 && wall.z > 13.9 / 16.0);
        assert!((wall.y - 8.5 / 16.0).abs() < 0.02);
    }

    #[test]
    fn signs_that_face_north_or_south_are_lighter() {
        assert!((shading(0.0, true) - 0.7396).abs() < 1e-3);
        assert!((shading(180.0, true) - shading(0.0, false)).abs() < 1e-6);
        assert!((shading(90.0, true) - 0.497).abs() < 1e-3);
    }

    #[test]
    fn a_packs_inks_are_read() {
        let file = include_str!("../../../modded/compat/fabrication.json");
        let mut file: serde_json::Value = serde_json::from_str(file).unwrap();
        let inks: [String; 16] = serde_json::from_value(file["sign_inks"].take()).unwrap();
        let inks = parse_inks(&inks).unwrap();
        assert_eq!((inks[11], inks[15]), (0x3C44AA, 0));
    }
}
