//! Item frames that a mod makes blocks of: `framed_items` in
//! `modded/compat/<mod>.json` names the block and the compound of its block
//! entity that is the frame's own tag.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_item::ItemStackData;
use simdnbt::owned::NbtCompound;

use super::block::BlockStateData;
use super::block::model::Direction;
use crate::ui::pack_tooltips;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    tag: String,
    #[serde(default)]
    glows: bool,
}

static FRAMES: LazyLock<HashMap<String, Frame>> =
    LazyLock::new(|| pack_tooltips::section("framed_items").unwrap_or_default());

/// What a frame holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Framed {
    pub stack: ItemStackData,
    /// `ItemFrame.getRotation`, in eighths of a turn.
    pub rotation: u8,
}

/// The frame a block is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hung {
    pub facing: Direction,
    pub glows: bool,
    pub invisible: bool,
}

/// What the block entity `nbt` is of holds, if it is such a frame's.
pub fn held(nbt: &NbtCompound) -> Option<Framed> {
    held_in(&FRAMES, nbt)
}

fn held_in(frames: &HashMap<String, Frame>, nbt: &NbtCompound) -> Option<Framed> {
    let frame = frames.values().find_map(|frame| nbt.compound(&frame.tag))?;
    let stack = crate::net::old_items::of_tag(frame.compound("Item")?);
    Some(Framed {
        stack: stack.as_present()?.clone(),
        rotation: frame.byte("ItemRotation").unwrap_or(0).rem_euclid(8) as u8,
    })
}

pub fn hung(block: &BlockStateData) -> Option<Hung> {
    hung_in(&FRAMES, block)
}

fn hung_in(frames: &HashMap<String, Frame>, block: &BlockStateData) -> Option<Hung> {
    let frame = frames.get(block.id())?;
    let property = |name| block.properties().get(name);
    Some(Hung {
        facing: side(property("facing")?)?,
        glows: frame.glows,
        invisible: property("invisible") == Some("true"),
    })
}

fn side(name: &str) -> Option<Direction> {
    Some(match name {
        "down" => Direction::Down,
        "up" => Direction::Up,
        "north" => Direction::North,
        "south" => Direction::South,
        "west" => Direction::West,
        "east" => Direction::East,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    #[test]
    fn a_frames_own_tag_tells_what_it_holds() {
        let mut files = crate::compat::FILES.iter();
        let (_, json) = files.find(|(id, _)| *id == "fastitemframes").unwrap();
        let mut file: serde_json::Value = serde_json::from_str(json).unwrap();
        let frames: HashMap<String, Frame> =
            serde_json::from_value(file["framed_items"].take()).unwrap();
        assert!(frames["fastitemframes:glow_item_frame"].glows);
        assert!(!frames["fastitemframes:item_frame"].glows);

        let held = |id: &str, rotation: i8| {
            let mut item = NbtCompound::new();
            item.insert("id", NbtTag::String(id.into()));
            item.insert("Count", NbtTag::Byte(1));
            let mut frame = NbtCompound::new();
            frame.insert("Item", NbtTag::Compound(item));
            frame.insert("ItemRotation", NbtTag::Byte(rotation));
            let mut nbt = NbtCompound::new();
            nbt.insert("fastitemframes:item_frame", NbtTag::Compound(frame));
            held_in(&frames, &nbt)
        };
        let grass = held("minecraft:grass", 3).unwrap();
        assert_eq!(grass.stack.kind.to_str(), "minecraft:short_grass");
        assert_eq!(grass.rotation, 3);
        assert_eq!(held("minecraft:stone", -1).unwrap().rotation, 7);
        assert_eq!(held("minecraft:air", 0), None);
        assert_eq!(held("no:such", 0), None);
        assert_eq!(held_in(&frames, &NbtCompound::new()), None);
    }
}
