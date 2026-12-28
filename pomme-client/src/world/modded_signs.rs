//! Signs of mods that follow vanilla's convention: blocks `<wood>_sign` and
//! `<wood>_wall_sign`, or `<wood>_hanging_sign` and `<wood>_wall_hanging_sign`,
//! with textures at `textures/entity/signs/<wood>.png` and
//! `textures/entity/signs/hanging/<wood>.png` in the mod's namespace. Their
//! woods are numbered after [`SIGN_WOOD_NAMES`].

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use image::RgbaImage;
use pomme_registry::builtin::BlockEntityKind;
use simdnbt::owned::NbtTag;

use crate::assets::load_resource_image;
use crate::chat_component::Component;
use crate::renderer::texture_pool;
use crate::resources::{ResourceId, ResourceManager};
use crate::world::block_entity::SIGN_WOOD_NAMES;

/// The first version to save a sign's messages as NBT components, 1.21.5;
/// earlier ones save JSON strings.
const NBT_MESSAGES_SINCE: i32 = 770;

#[derive(Default)]
struct Woods {
    names: Vec<String>,
    index: HashMap<String, usize>,
}

impl Woods {
    /// The woods of `blocks`, in their order. Asking for the wall form keeps
    /// out a block that is only named like a sign.
    fn of<'a>(blocks: impl Iterator<Item = &'a str>) -> Self {
        let blocks: Vec<&str> = blocks.collect();
        let known: HashSet<&str> = blocks.iter().copied().collect();
        let mut woods = Self::default();
        for block in blocks {
            let wood = [
                ("_wall_hanging_sign", "_hanging_sign"),
                ("_wall_sign", "_sign"),
            ]
            .into_iter()
            .find_map(|(wall, standing)| {
                let wood = block.strip_suffix(wall)?;
                known
                    .contains(format!("{wood}{standing}").as_str())
                    .then_some(wood)
            });
            if let Some(wood) = wood
                && !woods.index.contains_key(wood)
            {
                woods.index.insert(wood.to_owned(), woods.names.len());
                woods.names.push(wood.to_owned());
            }
        }
        woods
    }
}

/// The active pack's woods, `mod:wood`.
fn woods() -> &'static Woods {
    static WOODS: OnceLock<Woods> = OnceLock::new();
    static NONE: OnceLock<Woods> = OnceLock::new();
    match pomme_modpack::active() {
        Some(pack) => WOODS.get_or_init(|| Woods::of(pack.registries.modded("block"))),
        None => NONE.get_or_init(Woods::default),
    }
}

pub fn has_any() -> bool {
    !woods().names.is_empty()
}

/// The number of `wood`, a sign block's name without its suffix.
pub fn wood_index(wood: &str) -> Option<usize> {
    if wood.contains(':') {
        woods()
            .index
            .get(wood)
            .map(|index| SIGN_WOOD_NAMES.len() + index)
    } else {
        SIGN_WOOD_NAMES.iter().position(|&name| name == wood)
    }
}

/// The wood of that number, if it's a mod's.
pub fn wood_name(index: usize) -> Option<&'static str> {
    let index = index.checked_sub(SIGN_WOOD_NAMES.len())?;
    Some(woods().names.get(index)?)
}

/// The block entity of the sign block `name`; `None` for any other block.
pub fn block_kind(name: &str) -> Option<BlockEntityKind> {
    let (wood, kind) = match name.strip_suffix("_hanging_sign") {
        Some(wood) => (wood, BlockEntityKind::HangingSign),
        None => (name.strip_suffix("_sign")?, BlockEntityKind::Sign),
    };
    let wood = wood.strip_suffix("_wall").unwrap_or(wood);
    (!wood.contains(':') || wood_index(wood).is_some()).then_some(kind)
}

pub fn is_modded_sign(name: &str) -> bool {
    name.contains(':') && block_kind(name).is_some()
}

/// Vanilla's kind for a mod's own sign or enchanting table block entity type,
/// such as `mod:hanging_sign`; any other kind stays. What draws and edits a
/// sign also asks [`block_kind`], so a type only named like one stays unseen.
pub fn vanilla_kind(kind: BlockEntityKind) -> BlockEntityKind {
    let Some((_, path)) = kind
        .to_str()
        .split_once(':')
        .filter(|(namespace, _)| *namespace != "minecraft")
    else {
        return kind;
    };
    if path.ends_with("hanging_sign") {
        BlockEntityKind::HangingSign
    } else if path == "sign" || path.ends_with("_sign") {
        BlockEntityKind::Sign
    } else if path == "enchanting_table" {
        // Easy Magic puts its own type on vanilla's table.
        BlockEntityKind::EnchantingTable
    } else {
        kind
    }
}

/// One line of a sign as `protocol` saves it.
pub fn message(tag: &NbtTag, protocol: i32) -> Option<Component> {
    if let NbtTag::String(json) = tag
        && protocol < NBT_MESSAGES_SINCE
    {
        let json = json.to_str();
        // `Component.Serializer.fromJson` gives no text for a blank line.
        if json.trim().is_empty() {
            return Some(Component::text(""));
        }
        return Component::from_value(&serde_json::from_str(&json).ok()?).ok();
    }
    Component::from_nbt_tag(tag).ok()
}

/// The texture variant of `wood`: a modded one counts from the pool's end, as
/// newer vanilla assets have no textures to put before it.
pub fn texture_variant(wood: usize) -> u32 {
    match wood.checked_sub(SIGN_WOOD_NAMES.len()) {
        Some(modded) => texture_pool::from_end(woods().names.len().saturating_sub(modded + 1)),
        None => wood as u32,
    }
}

/// `path` in the wood's namespace, then in vanilla's, where a wood type
/// registered without a namespace has it.
fn texture_ids(wood: &str, path: impl Fn(&str) -> String) -> Vec<ResourceId> {
    let Some((namespace, name)) = wood.split_once(':') else {
        return Vec::new();
    };
    [namespace, "minecraft"]
        .into_iter()
        .filter_map(|namespace| ResourceId::from_parts(namespace, &path(name)).ok())
        .collect()
}

fn entity_texture_ids(wood: &str, folder: &str) -> Vec<ResourceId> {
    texture_ids(wood, |name| {
        format!("textures/entity/signs/{folder}{name}.png")
    })
}

/// The modded woods' textures for signs of `kind`, none for any other kind.
pub fn textures(kind: BlockEntityKind) -> Vec<Vec<ResourceId>> {
    let folder = match kind {
        BlockEntityKind::Sign => "",
        BlockEntityKind::HangingSign => "hanging/",
        _ => return Vec::new(),
    };
    woods()
        .names
        .iter()
        .map(|wood| entity_texture_ids(wood, folder))
        .collect()
}

fn load(resources: &dyn ResourceManager, ids: &[ResourceId]) -> Option<RgbaImage> {
    ids.iter()
        .find_map(|id| load_resource_image(resources, id).ok())
        .map(|image| image.to_rgba8())
}

/// The front of a standing sign cut from its 64x32 entity texture, in the
/// layout of `textures/gui/signs/`: a 24x12 board over a 2x14 stick. Before
/// 26.2 the edit screen draws the model, which looks the same.
fn front_of(texture: &RgbaImage) -> RgbaImage {
    let scale = (texture.width() / 64).max(1);
    let mut front = RgbaImage::new(24 * scale, 26 * scale);
    let mut copy = |from: [u32; 2], size: [u32; 2], to: [u32; 2]| {
        for y in 0..size[1] * scale {
            for x in 0..size[0] * scale {
                let from = (from[0] * scale + x, from[1] * scale + y);
                if let Some(&pixel) = texture.get_pixel_checked(from.0, from.1) {
                    front.put_pixel(to[0] * scale + x, to[1] * scale + y, pixel);
                }
            }
        }
    };
    copy([2, 2], [24, 12], [0, 0]);
    copy([2, 16], [2, 14], [11, 12]);
    front
}

/// Each modded wood's number with its edit screen backgrounds, standing then
/// hanging.
pub fn gui_images(
    resources: &dyn ResourceManager,
) -> impl Iterator<Item = (usize, [Option<RgbaImage>; 2])> {
    (SIGN_WOOD_NAMES.len()..)
        .zip(&woods().names)
        .map(move |(index, wood)| {
            let gui = |folder: &str| {
                load(
                    resources,
                    &texture_ids(wood, |name| format!("textures/gui/{folder}/{name}.png")),
                )
            };
            let standing = gui("signs").or_else(|| {
                load(resources, &entity_texture_ids(wood, "")).map(|image| front_of(&image))
            });
            (index, [standing, gui("hanging_signs")])
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_component::ComponentText;

    #[test]
    fn a_wood_has_a_wall_and_a_free_standing_sign() {
        let woods = Woods::of(
            [
                "mod:fir_sign",
                "mod:fir_wall_sign",
                "mod:fir_hanging_sign",
                "mod:fir_wall_hanging_sign",
                "mod:stop_sign",
                "mod:neon_wall_sign",
                "other:fir_hanging_sign",
                "other:fir_wall_hanging_sign",
            ]
            .into_iter(),
        );
        assert_eq!(woods.names, ["mod:fir", "other:fir"]);
        assert_eq!(woods.index["other:fir"], 1);
    }

    #[test]
    fn vanilla_blocks_keep_their_kinds() {
        assert_eq!(block_kind("oak_sign"), Some(BlockEntityKind::Sign));
        assert_eq!(block_kind("oak_wall_sign"), Some(BlockEntityKind::Sign));
        assert_eq!(
            block_kind("oak_wall_hanging_sign"),
            Some(BlockEntityKind::HangingSign)
        );
        assert_eq!(block_kind("oak_planks"), None);
        assert_eq!(block_kind("mod:stop_sign"), None);
        assert_eq!(vanilla_kind(BlockEntityKind::Chest), BlockEntityKind::Chest);
    }

    #[test]
    fn messages_are_json_until_1_21_5() {
        let tag = NbtTag::String(r#"{"text":"Hi","color":"gold"}"#.into());
        assert_eq!(message(&tag, 763).unwrap().plain_text(), "Hi");
        assert_eq!(message(&tag, 769).unwrap().plain_text(), "Hi");
        assert!(message(&tag, 770).unwrap().plain_text().starts_with('{'));
        let blank = NbtTag::String("".into());
        assert_eq!(message(&blank, 763).unwrap().plain_text(), "");
        assert!(message(&NbtTag::String("{".into()), 763).is_none());
    }

    #[test]
    fn a_signs_front_is_its_board_over_its_stick() {
        let mut texture = RgbaImage::new(64, 32);
        texture.put_pixel(2, 2, image::Rgba([1; 4]));
        texture.put_pixel(25, 13, image::Rgba([2; 4]));
        texture.put_pixel(2, 16, image::Rgba([3; 4]));
        let front = front_of(&texture);
        assert_eq!(front.dimensions(), (24, 26));
        assert_eq!(front.get_pixel(0, 0).0, [1; 4]);
        assert_eq!(front.get_pixel(23, 11).0, [2; 4]);
        assert_eq!(front.get_pixel(11, 12).0, [3; 4]);
        assert_eq!(front.get_pixel(10, 12).0, [0; 4]);
        // Too small a texture is read as far as it goes.
        front_of(&RgbaImage::new(1, 1));
    }
}
