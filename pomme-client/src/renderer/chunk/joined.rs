//! Blocks a mod shapes in code from where they stand: ones that show a
//! fourth of a picture four blocks wide (`giant_blocks`), and ones with a
//! glowing outline that joins their neighbours' (`outlined_blocks`), both in
//! `modded/compat/<mod>.json`.

use std::collections::HashMap;
use std::sync::LazyLock;

use super::block_lighter::LightLevels;
use super::connected::{Blocks, Spot, step, upright};
use crate::compat::FILES;
use crate::world::block::model::{BakedQuad, Direction, TextureId, determine_tint};
use crate::world::block::render_assets::Tint;

/// Blocks along the side of a giant one.
const GIANT: i32 = 4;

/// One texture for all six faces, or one for the ends and one for the sides.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Giant {
    texture: String,
    ends: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Outlined {
    /// Join each other.
    blocks: Vec<String>,
    /// The first whose property is true, or the last.
    base: Vec<Base>,
    /// The outline where nothing joins.
    outline: String,
    /// Four pictures: nothing, the upright and the lying edges, the corner.
    joined: String,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Base {
    when: Option<String>,
    texture: String,
}

#[derive(Default, serde::Deserialize)]
struct File {
    #[serde(default)]
    giant_blocks: HashMap<String, Giant>,
    #[serde(default)]
    outlined_blocks: Vec<Outlined>,
}

impl File {
    fn textures(&self) -> impl Iterator<Item = &str> {
        let giants = self.giant_blocks.values();
        let giants = giants.flat_map(|giant| [Some(&giant.texture), giant.ends.as_ref()]);
        let outlined = self.outlined_blocks.iter().flat_map(|outlined| {
            let bases = outlined.base.iter().map(|base| Some(&base.texture));
            bases.chain([Some(&outlined.outline), Some(&outlined.joined)])
        });
        giants.chain(outlined).flatten().map(String::as_str)
    }

    fn outlined(&self, block: &str) -> Option<&Outlined> {
        let has = |outlined: &&Outlined| outlined.blocks.iter().any(|own| own == block);
        self.outlined_blocks.iter().find(has)
    }
}

static JOINED: LazyLock<File> = LazyLock::new(|| {
    let mut all = File::default();
    if pomme_modpack::active().is_none() && !cfg!(test) {
        return all;
    }
    let files = FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok());
    for file in files {
        all.giant_blocks.extend(file.giant_blocks);
        all.outlined_blocks.extend(file.outlined_blocks);
    }
    all
});

pub(crate) fn is_joined(block: &str) -> bool {
    JOINED.giant_blocks.contains_key(block) || JOINED.outlined(block).is_some()
}

pub(super) fn textures() -> impl Iterator<Item = &'static str> {
    JOINED.textures()
}

/// The quads of the block at `spot`, none for one that isn't such a block.
pub(super) fn quads(blocks: &impl Blocks, spot: Spot<'_>) -> Option<Vec<BakedQuad>> {
    let block = spot.block.id();
    if let Some(giant) = JOINED.giant_blocks.get(block) {
        // Never a face between two parts of one, even if the other is gone.
        let part_of = |pos: [i32; 3]| pos.map(|at| at.div_euclid(GIANT));
        let outer = |face: &Direction| part_of(step(spot.pos, *face)) != part_of(spot.pos);
        let faces = Direction::VALUES.into_iter().filter(outer);
        return Some(faces.map(|face| giant_face(giant, &spot, face)).collect());
    }
    let outlined = JOINED.outlined(block)?;
    let mut quads = Vec::with_capacity(6 * 8);
    for face in Direction::VALUES {
        outlined_face(outlined, blocks, &spot, face, &mut quads);
    }
    Some(quads)
}

fn giant_face(giant: &Giant, spot: &Spot<'_>, face: Direction) -> BakedQuad {
    let [x, y, z] = spot.pos;
    let last = GIANT - 1;
    let (across, down) = match face {
        // The mod has both ends' rows one off.
        Direction::Up => (x, z.wrapping_sub(1)),
        Direction::Down => (x, 2 - z.rem_euclid(GIANT)),
        Direction::North => (last - x.rem_euclid(GIANT), last - y.rem_euclid(GIANT)),
        Direction::South => (x, last - y.rem_euclid(GIANT)),
        Direction::West => (z, last - y.rem_euclid(GIANT)),
        Direction::East => (last - z.rem_euclid(GIANT), last - y.rem_euclid(GIANT)),
    };
    let at = [across, down].map(|at| at.rem_euclid(GIANT) as f32);
    let texture = match &giant.ends {
        Some(ends) if face.axis() == 1 => ends,
        _ => &giant.texture,
    };
    let mut quad = part(TextureId::intern(texture), face, [0.0, 1.0, 0.0, 1.0]);
    for uv in &mut quad.uvs {
        *uv = std::array::from_fn(|i| (at[i] + uv[i]) / GIANT as f32);
    }
    quad.tint_index = Some(0);
    quad.tint = determine_tint(spot.block.id(), 0, Some(texture));
    quad
}

/// Which picture a quarter of the outline shows, from whether the side above
/// or below it joins, the one beside it, and the block past the corner. The
/// left and top of its half of the joined picture; none for the lone outline.
fn quarter(upright: bool, beside: bool, corner: bool) -> Option<[f32; 2]> {
    match (upright, beside) {
        (true, true) if corner => Some([0.0, 0.0]),
        (true, true) => Some([0.5, 0.5]),
        (true, false) => Some([0.5, 0.0]),
        (false, true) => Some([0.0, 0.5]),
        (false, false) => None,
    }
}

fn outlined_face(
    outlined: &Outlined,
    blocks: &impl Blocks,
    spot: &Spot<'_>,
    face: Direction,
    out: &mut Vec<BakedQuad>,
) {
    let set = |name: &str| spot.block.properties().get(name) == Some("true");
    let base = outlined.base.iter();
    let Some(base) = base
        .clone()
        .find(|base| base.when.as_deref().is_some_and(set))
        .or(outlined.base.last())
    else {
        return;
    };
    let base = TextureId::intern(&base.texture);
    let [outline, joined] =
        [&outlined.outline, &outlined.joined].map(|texture| TextureId::intern(texture));
    let tint = determine_tint(spot.block.id(), 0, None);
    // One that shows the same side.
    let joins = |at: [i32; 3]| {
        let id = blocks.block(at).id();
        let hidden = blocks.block(step(at, face)).occludes_neighbor_faces();
        !hidden && outlined.blocks.iter().any(|own| own == id)
    };
    let [left, bottom, right, top] = upright(face);
    for (beside, across) in [(left, [0.0, 0.5]), (right, [0.5, 1.0])] {
        for (over, up) in [(bottom, [0.0, 0.5]), (top, [0.5, 1.0])] {
            let place = [across[0], across[1], up[0], up[1]];
            out.push(part(base, face, place));
            let above = step(spot.pos, over);
            let shown = quarter(
                joins(above),
                joins(step(spot.pos, beside)),
                joins(step(above, beside)),
            );
            let mut quad = part(shown.map_or(outline, |_| joined), face, place);
            if let Some(from) = shown {
                for uv in &mut quad.uvs {
                    *uv = std::array::from_fn(|i| from[i] + uv[i] / 2.0);
                }
            }
            quad.tint = tint;
            quad.tint_index = Some(0);
            quad.emission = LightLevels::FULL_BRIGHT.0;
            out.push(quad);
        }
    }
}

/// A part of the block's face, as wide as its picture: left, right, bottom
/// and top.
fn part(texture: TextureId, face: Direction, [left, right, bottom, top]: [f32; 4]) -> BakedQuad {
    let frame = upright(face);
    let along = |toward: Direction, at: f32| {
        if toward.offset()[toward.axis()] > 0 {
            at
        } else {
            1.0 - at
        }
    };
    let corners = [(left, top), (left, bottom), (right, bottom), (right, top)];
    BakedQuad {
        positions: corners.map(|(u, v)| {
            let mut at = [0.0; 3];
            at[face.axis()] = along(face, 1.0);
            at[frame[2].axis()] = along(frame[2], u);
            at[frame[3].axis()] = along(frame[3], v);
            at
        }),
        uvs: corners.map(|(u, v)| [u, 1.0 - v]),
        texture,
        cullface: Some(face),
        tint: Tint::None,
        tint_index: None,
        shade_light: 1.0,
        shade_face: Some(face),
        emission: 0,
        ambient_occlusion: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_blocks_are_known() {
        assert!(is_joined("twilightforest:giant_log"));
        assert!(is_joined("twilightforest:pink_castle_door"));
        assert!(!is_joined("minecraft:stone"));
        assert!(textures().any(|texture| texture == "twilightforest:block/castle_door_rune_ctm"));
    }

    #[test]
    fn an_outline_ends_where_nothing_joins() {
        assert_eq!(quarter(false, false, true), None);
        assert_eq!(quarter(true, true, true), Some([0.0, 0.0]));
        assert_eq!(quarter(true, true, false), Some([0.5, 0.5]));
        assert_eq!(quarter(true, false, false), Some([0.5, 0.0]));
        assert_eq!(quarter(false, true, true), Some([0.0, 0.5]));
    }

    /// Four across and four down show the whole picture, left to right.
    #[test]
    fn a_giant_face_shows_its_picture_once() {
        use crate::world::block::BlockStateTable;
        let table = BlockStateTable::native();
        let state = table.first_state_of("stone").unwrap();
        let giant = Giant {
            texture: "block/stone".into(),
            ends: None,
        };
        for face in Direction::VALUES {
            let mut seen = std::collections::BTreeSet::new();
            for i in 0..16 {
                let (a, b) = (i % 4 - 8, i / 4 - 8);
                let mut pos = [0; 3];
                pos[(face.axis() + 1) % 3] = a;
                pos[(face.axis() + 2) % 3] = b;
                let spot = Spot {
                    pos,
                    state,
                    block: table.block_state_data(state),
                };
                let [u, v] = giant_face(&giant, &spot, face).uvs[0];
                seen.insert(((u * 4.0) as i32, (v * 4.0) as i32));
            }
            assert_eq!(seen.len(), 16, "{face:?}");
        }
    }
}
