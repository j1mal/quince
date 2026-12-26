//! Paintings that a mod hangs as blocks, one for each piece of the picture:
//! `paintings` in `modded/compat/<mod>.json` names the block and where it says
//! which picture and which piece it is.

use std::collections::HashMap;
use std::sync::LazyLock;

use simdnbt::owned::NbtCompound;

use super::block::BlockStateData;
use crate::compat::FILES;
use crate::position::BlockPos;
use crate::renderer::pipelines::custom_geometry::CustomTexture;
use crate::renderer::util;
use crate::resources::{ResourceId, ResourceManager};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Painting {
    /// The properties that count blocks from the picture's top left corner.
    across: String,
    down: String,
    /// The picture's name in the block entity.
    variant: String,
}

/// One block of a painting.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// The picture's id in full.
    pub picture: String,
    pub across: u8,
    pub down: u8,
    /// `Direction.toYRot` of the side it faces.
    pub facing: f32,
}

static PAINTINGS: LazyLock<HashMap<String, Painting>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        paintings: HashMap<String, Painting>,
    }
    if pomme_modpack::active().is_none() && !cfg!(test) {
        return HashMap::new();
    }
    let files = FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok());
    files.flat_map(|file| file.paintings).collect()
});

pub fn is_painting(block: &str) -> bool {
    PAINTINGS.contains_key(block)
}

/// The widest and highest picture hung, in blocks.
const MAX_SIZE: u32 = 16;

/// The piece `block` is, `nbt` being its block entity's. Only the top left
/// block of a picture has one.
pub fn piece(block: &BlockStateData, nbt: &NbtCompound) -> Option<Piece> {
    let painting = PAINTINGS.get(block.id())?;
    let picture = nbt.string(&painting.variant)?.to_str();
    let picture = pomme_registry::Identifier::new(&*picture);
    let picture = format!("{}:{}", picture.namespace(), picture.path());
    piece_of(block, picture)
}

fn piece_of(block: &BlockStateData, picture: String) -> Option<Piece> {
    let painting = PAINTINGS.get(block.id())?;
    let property = |name: &str| block.properties().get(name);
    Some(Piece {
        picture,
        across: property(&painting.across)?.parse().ok()?,
        down: property(&painting.down)?.parse().ok()?,
        facing: match property("facing")? {
            "west" => 90.0,
            "north" => 180.0,
            "east" => 270.0,
            _ => 0.0,
        },
    })
}

/// The pieces of the picture whose top left one, `first`, hangs at `pos`, as
/// far as they are there.
pub fn hung<'a>(
    first: Piece,
    pos: BlockPos,
    (width, height): (u32, u32),
    block_at: impl Fn(BlockPos) -> &'a BlockStateData + 'a,
) -> impl Iterator<Item = (BlockPos, Piece)> + 'a {
    // Its right, for who looks at it.
    let (x, z) = match first.facing as i32 {
        90 => (0, 1),
        180 => (-1, 0),
        270 => (0, -1),
        _ => (1, 0),
    };
    let places = (0..height.min(MAX_SIZE) as i32)
        .flat_map(move |down| (0..width.min(MAX_SIZE) as i32).map(move |across| (across, down)));
    places.filter_map(move |(across, down)| {
        let at = BlockPos {
            x: pos.x.wrapping_add(x * across),
            y: pos.y.wrapping_sub(down),
            z: pos.z.wrapping_add(z * across),
        };
        let piece = piece_of(block_at(at), first.picture.clone())?;
        let fits = (i32::from(piece.across), i32::from(piece.down)) == (across, down)
            && piece.facing == first.facing;
        fits.then_some((at, piece))
    })
}

/// Each picture's size in blocks, taken from its image: the server only names
/// it. Empty unless some mod hangs them as blocks.
pub fn sizes(
    resources: &dyn ResourceManager,
    textures: &[(CustomTexture, Vec<ResourceId>)],
) -> HashMap<String, (u32, u32)> {
    if PAINTINGS.is_empty() {
        return HashMap::new();
    }
    let sizes = textures.iter().filter_map(|(texture, files)| {
        let CustomTexture::Painting(picture) = texture else {
            return None;
        };
        let (_, width, height) = util::load_asset_png(resources, files.first()?)?;
        Some((picture.clone(), ((width / 16).max(1), (height / 16).max(1))))
    });
    sizes.collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_paintings_block_is_known() {
        assert!(super::is_painting("fastpaintings:painting"));
        assert!(!super::is_painting("painting"));
    }
}
