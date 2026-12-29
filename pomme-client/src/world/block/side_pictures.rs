//! Pictures on the sides of blocks whose look is in their block entity: a
//! GregTech machine's covers, and where it puts things out. Which picture is
//! what for is in `side_pictures` in `modded/compat/<mod>.json`.
// TODO: facades, which look like another block, and what a computer monitor
// shows.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::{Vec3, vec3};
use serde::Deserialize;
use simdnbt::owned::NbtCompound;

use super::model::{BakedQuad, Direction, TextureId};
use super::render_assets::Tint;

/// How far before a side its pictures are, so that they show.
const BEFORE: f32 = 0.008;
/// How thick the plate under a cover on a pipe is.
const PLATE: f32 = 1.0 / 16.0;
/// How far a plate is from the edges of its block.
const GAP: f32 = 0.01;
/// The most pictures one cover has.
const MAX_PICTURES: usize = 4;
/// Full light from the sky and from blocks.
const GLOWS: u8 = 0xFF;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Rules {
    outputs: Vec<Output>,
    covers: Option<Covers>,
}

/// What shows the side that a machine puts out at.
#[derive(Deserialize)]
pub(super) struct Output {
    /// The synced fields with the side, and whether it does so by itself.
    pub side: String,
    pub auto: String,
    picture: String,
    auto_picture: String,
}

#[derive(Deserialize)]
struct Covers {
    /// The synced field that holds them.
    field: String,
    /// The plate that one on a pipe is on.
    plate: String,
    /// By a cover's name without its tier. `out` is for those that move
    /// things out, `into` for all others that move things.
    covers: HashMap<String, Cover>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Cover {
    pictures: Vec<String>,
    /// Those that shine in the dark.
    glowing: Vec<String>,
    out: Vec<String>,
    into: Vec<String>,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        side_pictures: Option<Rules>,
    }
    // A pack without such blocks needs none of them.
    if !super::synced::any() {
        return Rules::default();
    }
    let files = crate::compat::FILES.iter();
    let mut files = files.filter_map(|(_, json)| serde_json::from_str::<File>(json).ok());
    files
        .find_map(|file| file.side_pictures)
        .unwrap_or_default()
});

/// One picture on a side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Picture {
    side: Direction,
    texture: TextureId,
    glows: bool,
    /// It is the plate under a cover, not a picture.
    plate: bool,
}

/// The images that they are, for the atlas.
pub(super) fn textures() -> impl Iterator<Item = &'static str> {
    let outputs = RULES.outputs.iter();
    let outputs = outputs.flat_map(|output| [&output.picture, &output.auto_picture]);
    let covers = RULES.covers.iter().flat_map(|covers| {
        let all = covers.covers.values();
        let all = all.flat_map(|it| [&it.pictures, &it.glowing, &it.out, &it.into]);
        std::iter::once(&covers.plate).chain(all.flatten())
    });
    outputs.chain(covers).map(String::as_str)
}

pub(super) fn outputs() -> &'static [Output] {
    &RULES.outputs
}

pub(super) fn cover_field() -> Option<&'static str> {
    Some(RULES.covers.as_ref()?.field.as_str())
}

impl Picture {
    /// Whether it is the plate of a cover on `side`.
    pub(super) fn covers(&self, side: Direction) -> bool {
        self.plate && self.side == side
    }
}

impl Output {
    /// What shows on `side` if the machine puts out there.
    pub(super) fn pictures(&self, side: Direction, auto: bool) -> impl Iterator<Item = Picture> {
        let names = [
            Some(&self.picture),
            Some(&self.auto_picture).filter(|_| auto),
        ];
        names.into_iter().flatten().map(move |name| Picture {
            side,
            texture: TextureId::intern(name),
            glows: false,
            plate: false,
        })
    }
}

/// The pictures of the covers in `field`, as LDLib sends it: a compound for
/// each side, with the cover's name and its own fields. `pipe` says whether
/// they need a plate.
pub(super) fn covers(field: &NbtCompound, pipe: bool) -> Vec<Picture> {
    covers_by(RULES.covers.as_ref(), field, pipe)
}

fn covers_by(rules: Option<&Covers>, field: &NbtCompound, pipe: bool) -> Vec<Picture> {
    let entries = field.list("l").and_then(|list| list.compounds());
    let mut pictures = Vec::new();
    let (Some(rules), Some(entries)) = (rules, entries) else {
        return pictures;
    };
    for entry in entries.iter().take(Direction::VALUES.len()) {
        let Some(cover) = entry.compound("d") else {
            continue;
        };
        let read = || {
            let own = cover.compound("uid")?;
            let side = usize::try_from(own.int("side")?).ok()?;
            let name = own.string("id")?.to_str();
            Some((*Direction::VALUES.get(side)?, name.into_owned()))
        };
        let Some((side, name)) = read() else {
            continue;
        };
        let plain = name.split('.').next().unwrap_or(&name);
        let Some(rule) = rules.covers.get(plain) else {
            continue;
        };
        let moves = match moves_out(cover) {
            Some(false) => &rule.into,
            _ => &rule.out,
        };
        let picture = |name: &String, glows, plate| Picture {
            side,
            texture: TextureId::intern(name),
            glows,
            plate,
        };
        if pipe {
            pictures.push(picture(&rules.plate, false, true));
        }
        let plain = rule.pictures.iter().map(|name| (name, false));
        let glowing = rule.glowing.iter().map(|name| (name, true));
        let moves = moves.iter().map(|name| (name, name.ends_with("_emissive")));
        let all = plain.chain(moves).chain(glowing).take(MAX_PICTURES);
        pictures.extend(all.map(|(name, glows)| picture(name, glows, false)));
    }
    pictures
}

/// Whether a cover that moves things moves them out of its block: the first of
/// its fields that is a direction to move in.
fn moves_out(cover: &NbtCompound) -> Option<bool> {
    let own = cover.compound("payload")?.compound("d")?;
    own.list("l")?
        .compounds()?
        .iter()
        .find_map(|entry| match &*entry.string("d")?.to_str() {
            "OUT" => Some(true),
            "IN" | "BOTH" | "NONE" => Some(false),
            _ => None,
        })
}

impl Picture {
    pub(super) fn quads(&self) -> Vec<BakedQuad> {
        if !self.plate {
            let quad = self.quad(self.side, Vec3::splat(-BEFORE), Vec3::splat(1.0 + BEFORE));
            return vec![quad];
        }
        let (mut low, mut high) = (Vec3::splat(GAP), Vec3::splat(1.0 - GAP));
        let axis = self.side.axis();
        match self.side.step().element_sum() > 0.0 {
            true => low[axis] = 1.0 - GAP - PLATE,
            false => high[axis] = GAP + PLATE,
        }
        let sides = Direction::VALUES.into_iter();
        sides.map(|side| self.quad(side, low, high)).collect()
    }

    /// The picture on a side of the box from `low` to `high`, as the game puts
    /// one on a block's side.
    fn quad(&self, side: Direction, low: Vec3, high: Vec3) -> BakedQuad {
        let (l, h) = (low, high);
        let corners = match side {
            Direction::Down => [
                (l.x, l.y, h.z),
                (l.x, l.y, l.z),
                (h.x, l.y, l.z),
                (h.x, l.y, h.z),
            ],
            Direction::Up => [
                (l.x, h.y, l.z),
                (l.x, h.y, h.z),
                (h.x, h.y, h.z),
                (h.x, h.y, l.z),
            ],
            Direction::North => [
                (h.x, h.y, l.z),
                (h.x, l.y, l.z),
                (l.x, l.y, l.z),
                (l.x, h.y, l.z),
            ],
            Direction::South => [
                (l.x, h.y, h.z),
                (l.x, l.y, h.z),
                (h.x, l.y, h.z),
                (h.x, h.y, h.z),
            ],
            Direction::West => [
                (l.x, h.y, l.z),
                (l.x, l.y, l.z),
                (l.x, l.y, h.z),
                (l.x, h.y, h.z),
            ],
            Direction::East => [
                (h.x, h.y, h.z),
                (h.x, l.y, h.z),
                (h.x, l.y, l.z),
                (h.x, h.y, l.z),
            ],
        };
        let corners = corners.map(|(x, y, z)| vec3(x, y, z));
        // By the place in the block, so a plate's edge shows a strip.
        let uvs = corners.map(|at| {
            let at = at.clamp(Vec3::ZERO, Vec3::ONE);
            match side {
                Direction::Down => [at.x, 1.0 - at.z],
                Direction::Up => [at.x, at.z],
                Direction::North => [1.0 - at.x, 1.0 - at.y],
                Direction::South => [at.x, 1.0 - at.y],
                Direction::West => [at.z, 1.0 - at.y],
                Direction::East => [1.0 - at.z, 1.0 - at.y],
            }
        });
        BakedQuad {
            positions: corners.map(Into::into),
            uvs,
            texture: self.texture,
            cullface: None,
            tint: Tint::None,
            tint_index: None,
            shade_light: 1.0,
            shade_face: Some(side).filter(|_| !self.glows),
            emission: if self.glows { GLOWS } else { 0 },
            ambient_occlusion: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::snbt;

    fn rules() -> Covers {
        let json = r#"{"field": "covers", "plate": "a:plate", "covers": {
            "a:pump": {"out": ["a:pump"], "into": ["a:pump_in", "a:pump_emissive"]},
            "a:lamp": {"pictures": ["a:lamp"], "glowing": ["a:light"]}}}"#;
        serde_json::from_str(json).unwrap()
    }

    fn shown(field: &str, pipe: bool) -> Vec<(Direction, &'static str, bool)> {
        let field = snbt::read(field).unwrap();
        let all = covers_by(Some(&rules()), &field, pipe).into_iter();
        all.map(|it| (it.side, it.texture.name(), it.glows))
            .collect()
    }

    #[test]
    fn covers_show_by_name_and_direction() {
        let pump = |io: &str| {
            format!(
                "{{l:[{{}},{{d:{{uid:{{side:1,id:'a:pump.lv'}},payload:{{d:{{l:[{{d:'X'}},{{d:'{io}'}}]}}}}}}}}]}}"
            )
        };
        assert_eq!(
            shown(&pump("OUT"), false),
            [(Direction::Up, "a:pump", false)]
        );
        assert_eq!(
            shown(&pump("IN"), true),
            [
                (Direction::Up, "a:plate", false),
                (Direction::Up, "a:pump_in", false),
                (Direction::Up, "a:pump_emissive", true)
            ]
        );
        let lamp = "{l:[{d:{uid:{side:2,id:'a:lamp'}}},{d:{uid:{side:9,id:'a:lamp'}}},{d:{uid:{side:3,id:'a:other'}}}]}";
        assert_eq!(
            shown(lamp, false),
            [
                (Direction::North, "a:lamp", false),
                (Direction::North, "a:light", true)
            ]
        );
    }

    #[test]
    fn a_picture_looks_out_of_its_side() {
        for side in Direction::VALUES {
            for plate in [false, true] {
                let texture = TextureId::intern("a:test");
                let picture = Picture {
                    side,
                    texture,
                    glows: false,
                    plate,
                };
                for quad in picture.quads() {
                    let [a, b, c, _] = quad.positions.map(Vec3::from);
                    let out = (b - a).cross(c - b).normalize();
                    assert_eq!(out, quad.shade_face.unwrap().step().as_vec3());
                }
            }
        }
    }
}
