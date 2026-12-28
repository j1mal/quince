//! What is pinned to a notice board (`NoticeBoardBlockTileRenderer`):
//! Supplementaries'. The page of a book, a map or a banner's pattern.
//! `notice_boards` in `modded/compat/<mod>.json` says which blocks they are.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::{DVec3, Mat4, Vec3, vec3};
use pomme_protocol::serverbound::GamePacket;
use pomme_registry::builtin::BlockEntityKind;
use serde::Deserialize;
use simdnbt::owned::NbtCompound;
use uuid::Uuid;

use super::bell::Face;
use super::block::BlockStateData;
use super::block_entity::{BlockEntities, DYE_COLOR_NAMES, SignText};
use super::maps::Maps;
use super::shown_items::{as_long, y_rot};
use crate::entity::saved_int;
use crate::ui::text::component_from_json;

pub const VIEW_DISTANCE: f64 = 64.0;
/// `LOD.isNearMed`: how far away text is still drawn.
pub const TEXT_DISTANCE: f64 = 48.0;
/// The most pages drawn at once; ours, as the server says how many.
pub const MOST_PAGES: usize = 64;
/// The most of a page that is read, in characters. A written book has less.
const LONGEST: usize = 2048;
/// Every how many ticks missing maps are asked for, and how many at once; ours.
const ASK_AGAIN: u64 = 40;
const ASK_FOR: usize = 8;
/// How far off the board things are, in blocks.
const OFF: f32 = 0.008;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Boards {
    blocks: Vec<String>,
    /// The flag's image that each pattern's item shows.
    patterns: HashMap<String, String>,
    ask: Ask,
}

/// The message that asks for the map on a board: the board's place and the
/// player follow.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    channel: String,
    message: u8,
}

static BOARDS: LazyLock<Option<Boards>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        notice_boards: Option<Boards>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return None;
    }
    let read = |json| serde_json::from_str::<File>(json).ok()?.notice_boards;
    crate::compat::FILES.iter().find_map(|(_, json)| read(json))
});

pub fn textures() -> impl Iterator<Item = &'static str> {
    let patterns = BOARDS.iter().flat_map(|boards| boards.patterns.values());
    patterns.map(String::as_str)
}

#[derive(Clone)]
pub enum Pinned {
    /// A page, as a sign's first line, which has its colours.
    Page(Box<SignText>),
    Map {
        id: i32,
        glows: bool,
    },
    Pattern {
        texture: &'static str,
        color: [u8; 3],
        glows: bool,
    },
}

/// What `nbt` pins to a block of the kind `kind`.
pub fn pinned(kind: BlockEntityKind, nbt: &NbtCompound) -> Option<Pinned> {
    let boards = BOARDS.as_ref()?;
    let is_kind = |name: &String| name.parse() == Ok(kind);
    if !boards.blocks.iter().any(is_kind) {
        return None;
    }
    read(boards, nbt)
}

fn read(boards: &'static Boards, nbt: &NbtCompound) -> Option<Pinned> {
    let item = nbt.list("Items")?.compounds()?.first()?;
    let name = item.string("id")?.to_str();
    let holder = nbt.compound("TextHolder");
    let dye = holder.and_then(|holder| {
        let name = holder.string("color")?.to_str();
        DYE_COLOR_NAMES.iter().position(|dye| **dye == *name)
    });
    let glows = holder.and_then(|holder| holder.byte("has_glowing_text"));
    let mut text = SignText {
        has_glowing_text: glows.is_some_and(|glows| glows != 0),
        ..SignText::default()
    };
    text.color = dye.unwrap_or(text.color);
    let glows = text.has_glowing_text;
    match &*name {
        "minecraft:written_book" | "minecraft:writable_book" => {
            let pages = item.compound("tag")?.list("pages")?.strings()?;
            let number = saved_int(nbt, "PageNumber").unwrap_or(0).max(0) as usize;
            let page = pages.get(number.checked_rem(pages.len())?)?.to_str();
            let page: String = page.chars().take(LONGEST).collect();
            // `TextUtil.parseText`: what isn't JSON is plain text.
            let json = serde_json::from_str(&page).unwrap_or(serde_json::Value::String(page));
            text.messages[0] = component_from_json(&json);
            Some(Pinned::Page(Box::new(text)))
        }
        "minecraft:filled_map" => Some(Pinned::Map {
            id: saved_int(item.compound("tag")?, "map")?,
            glows,
        }),
        pattern => {
            let texture = boards.patterns.get(pattern)?;
            let [_, r, g, b] = text.text_color().to_be_bytes();
            let color = [r, g, b].map(|part| part / 2);
            Some(Pinned::Pattern {
                texture,
                color,
                glows,
            })
        }
    }
}

/// Asks for the maps on boards near `eye` that the server hasn't sent, which
/// it does by itself only to who carries one. Runs once per tick.
pub fn ask_for_maps(
    (tick, player): (u64, Uuid),
    eye: DVec3,
    blocks: &BlockEntities,
    maps: &Maps,
    send: impl Fn(GamePacket),
) {
    let Some(boards) = BOARDS.as_ref().filter(|_| tick.is_multiple_of(ASK_AGAIN)) else {
        return;
    };
    let missing = blocks.near(eye, VIEW_DISTANCE).filter(|(_, entity)| {
        matches!(entity.pinned, Some(Pinned::Map { id, .. }) if maps.get(id).is_none())
    });
    for (pos, _) in missing.take(ASK_FOR) {
        let mut data = vec![boards.ask.message];
        data.extend(as_long(*pos).to_be_bytes());
        data.extend(player.as_bytes());
        send(GamePacket::CustomPayload {
            id: boards.ask.channel.clone(),
            data,
        });
    }
}

/// The middle of the paper on `block` and its axes, from the block's corner,
/// if what is on it shows.
pub fn front(block: &BlockStateData) -> Option<Mat4> {
    let is = |name| block.properties().get(name) == Some("true");
    if !is("has_book") || is("culled") {
        return None;
    }
    let turn = -y_rot(block.properties().get("facing")).to_radians();
    Some(
        Mat4::from_translation(Vec3::splat(0.5))
            * Mat4::from_rotation_y(turn)
            * Mat4::from_translation(vec3(0.0, 0.0, 0.5 + OFF)),
    )
}

/// Where the block is that a board on `block` takes its light from.
pub fn lit_from(block: &BlockStateData, [x, y, z]: [i32; 3]) -> [i32; 3] {
    match block.properties().get("facing") {
        Some("north") => [x, y, z - 1],
        Some("south") => [x, y, z + 1],
        Some("west") => [x - 1, y, z],
        _ => [x + 1, y, z],
    }
}

/// A map's texels on the board.
pub fn map_pose(front: Mat4) -> Mat4 {
    front
        * Mat4::from_scale(vec3(1.0, -1.0, -1.0) / 128.0)
        * Mat4::from_translation(vec3(-64.0, -64.0, 0.0))
}

/// The pattern's picture on the board, of a flag's image.
pub fn pattern_face(front: Mat4) -> Face {
    const HALF: f32 = 0.4375;
    let corners = [
        ([-HALF, HALF], [0.15625, 0.0625]),
        ([-HALF, -HALF], [0.15625, 0.9375]),
        ([HALF, -HALF], [0.59375, 0.9375]),
        ([HALF, HALF], [0.59375, 0.0625]),
    ];
    Face {
        corners: corners.map(|([x, y], uv)| (front.transform_point3(vec3(x, y, 0.0)), uv)),
        normal: front.transform_vector3(Vec3::Z),
    }
}

#[cfg(test)]
mod tests {
    use simdnbt::Mutf8String;
    use simdnbt::owned::{NbtList, NbtTag};

    use super::*;

    fn board(item: &str, tag: Vec<(Mutf8String, NbtTag)>, page: i32) -> Option<Pinned> {
        let item = NbtCompound::from_values(vec![
            ("id".into(), NbtTag::String(item.into())),
            (
                "tag".into(),
                NbtTag::Compound(NbtCompound::from_values(tag)),
            ),
        ]);
        let nbt = NbtCompound::from_values(vec![
            ("Items".into(), NbtTag::List(NbtList::Compound(vec![item]))),
            ("PageNumber".into(), NbtTag::Int(page)),
        ]);
        read(BOARDS.as_ref()?, &nbt)
    }

    fn spans(text: &pomme_text::Component) -> String {
        let spans = crate::ui::text::format_component_spans(text, [0.0; 4]);
        spans.into_iter().map(|span| span.text).collect()
    }

    #[test]
    fn a_book_shows_one_page() {
        let pages =
            |pages: Vec<Mutf8String>| vec![("pages".into(), NbtTag::List(NbtList::String(pages)))];
        let two = || pages(vec!["{\"text\":\"one\"}".into(), "plain two".into()]);
        let shown = |page| match board("minecraft:written_book", two(), page) {
            Some(Pinned::Page(text)) => spans(&text.messages[0]),
            _ => panic!("no page"),
        };
        assert_eq!(shown(0), "one");
        assert_eq!(shown(3), "plain two");
        assert_eq!(shown(-5), "one");
        assert!(board("minecraft:written_book", pages(Vec::new()), 0).is_none());
    }

    #[test]
    fn maps_and_patterns_are_told_apart() {
        let map = board(
            "minecraft:filled_map",
            vec![("map".into(), NbtTag::Int(7))],
            0,
        );
        assert!(matches!(map, Some(Pinned::Map { id: 7, .. })));
        let creeper = board("minecraft:creeper_banner_pattern", Vec::new(), 0);
        assert!(matches!(
            creeper,
            Some(Pinned::Pattern {
                color: [0, 0, 0],
                ..
            })
        ));
        assert!(board("minecraft:stick", Vec::new(), 0).is_none());
    }
}
