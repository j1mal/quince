//! The patterns of a 1.20.1 banner: on the block, and on banner and shield
//! items (`BlockEntityWithoutLevelRenderer`). They are saved as short codes
//! and dye numbers, which `banner_patterns` in `modded/compat/<mod>.json`
//! gives the patterns of.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_item::ItemStackData;
use pomme_item::components::CustomData;
use pomme_registry::Identifier;
use pomme_registry::builtin::ItemKind;
use simdnbt::owned::NbtCompound;

use super::model::{BakedModel, BakedQuad, TextureId};
use crate::renderer::pipelines::entity_renderer::dye_color_tint;
use crate::world::block_entity::BannerLayer;

/// What `BannerRenderer.renderPatterns` draws at most, besides the base.
const MAX_LAYERS: usize = 16;
/// Between an item's name and its layers in a mesh key.
const SEPARATOR: char = '^';
/// `ModelBakery.SHIELD_BASE`.
const SHIELD_BASE: &str = "entity/shield/shield_base";
/// The faces of a cube; the shield's plate comes before its handle.
const PLATE_QUADS: usize = 6;

/// `BannerPattern.byHash`: each pattern's code and id.
static CODES: LazyLock<HashMap<String, Identifier>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        banner_patterns: HashMap<String, String>,
    }
    crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.banner_patterns)
        .map(|(code, id)| (code, Identifier::new(id)))
        .collect()
});

pub fn pattern(code: &str) -> Option<&'static Identifier> {
    CODES.get(code)
}

/// Every pattern a banner may have.
pub fn patterns() -> impl Iterator<Item = &'static Identifier> {
    CODES.values()
}

/// The `Patterns` of a banner's own data, in the present form.
pub fn layers(banner: &NbtCompound) -> Vec<BannerLayer> {
    let patterns = banner.list("Patterns").and_then(|list| list.compounds());
    patterns
        .unwrap_or_default()
        .iter()
        .filter_map(|layer| {
            Some(BannerLayer {
                asset_id: pattern(&layer.string("Pattern")?.to_str())?.to_string(),
                color: dye(layer, "Color"),
            })
        })
        .take(MAX_LAYERS)
        .collect()
}

/// `DyeColor.byId`.
fn dye(tag: &NbtCompound, key: &str) -> u8 {
    let id = tag.get(key).and_then(pomme_item::components::nbt_int);
    id.filter(|id| (0..16).contains(id)).unwrap_or(0) as u8
}

/// The patterns on a banner in the hand, and their dyes.
pub fn item_layers(stack: &ItemStackData) -> Vec<(String, u8)> {
    let read = || {
        let data = stack.component::<CustomData>()?.nbt.compound()?;
        Some(layers(data.compound("BlockEntityTag")?))
    };
    read()
        .unwrap_or_default()
        .into_iter()
        .map(|layer| (layer.asset_id, layer.color))
        .collect()
}

/// The mesh of a stack with patterns, if it has any and a pack is on.
pub fn item_key(stack: &ItemStackData) -> Option<String> {
    pomme_modpack::active()?;
    let shield = stack.kind == ItemKind::Shield;
    let name = stack.kind.to_str().strip_prefix("minecraft:")?;
    if !shield && !name.ends_with("_banner") {
        return None;
    }
    let data = stack.component::<CustomData>()?.nbt.compound()?;
    key_of(name, shield, data.compound("BlockEntityTag")?)
}

fn key_of(name: &str, shield: bool, banner: &NbtCompound) -> Option<String> {
    let mut layers = layers(banner);
    if shield {
        let base = BannerLayer {
            asset_id: "minecraft:base".to_owned(),
            color: dye(banner, "Base"),
        };
        layers.insert(0, base);
    }
    let layers: Vec<_> = layers
        .iter()
        .map(|layer| format!("{},{}", layer.asset_id, layer.color))
        .collect();
    (!layers.is_empty()).then(|| format!("{name}{SEPARATOR}{}", layers.join(";")))
}

/// The item the mesh `key` is of.
pub fn base(key: &str) -> &str {
    key.split_once(SEPARATOR).map_or(key, |(name, _)| name)
}

fn parts(key: &str) -> Option<(&str, impl Iterator<Item = (&str, u8)>)> {
    let (name, layers) = key.split_once(SEPARATOR)?;
    let layers = layers.split(';').filter_map(|layer| {
        let (id, color) = layer.split_once(',')?;
        Some((id, color.parse().ok()?))
    });
    Some((name, layers))
}

/// The texture of the pattern `id` on a `shield` or a banner.
fn texture(id: &str, shield: bool) -> String {
    let folder = if shield { "shield" } else { "banner" };
    let id = Identifier::new(id);
    let path = format!("entity/{folder}/{}", id.path());
    match id.namespace() {
        "minecraft" => path,
        namespace => format!("{namespace}:{path}"),
    }
}

/// The plain item's mesh with the layers of `key` over it: each redraws the
/// flag or the plate in a tint of its own.
pub fn variant(plain: &BakedModel, key: &str) -> Option<BakedModel> {
    let (name, layers) = parts(key)?;
    let shield = name == "shield";
    let mut model = plain.clone();
    let mut tint = 0;
    let cloth: Vec<BakedQuad> = if shield {
        for quad in &mut model.quads {
            quad.texture = TextureId::intern(SHIELD_BASE);
        }
        model.quads.iter().take(PLATE_QUADS).cloned().collect()
    } else {
        let dyed = model.quads.iter().filter(|quad| quad.tint_index.is_some());
        tint = 1;
        dyed.cloned().collect()
    };
    for (id, _) in layers {
        let texture = TextureId::intern(&texture(id, shield));
        model.quads.extend(cloth.iter().cloned().map(|mut quad| {
            quad.texture = texture;
            quad.tint_index = Some(tint);
            quad
        }));
        tint += 1;
    }
    Some(model)
}

/// The tints of the layers of `key`.
pub fn tints(key: &str) -> impl Iterator<Item = u32> {
    let layers = parts(key).map(|(_, layers)| layers);
    layers.into_iter().flatten().map(|(_, color)| {
        let [r, g, b, _] = dye_color_tint(color).map(|c| (c * 255.0).round() as u32);
        0xFF00_0000 | r << 16 | g << 8 | b
    })
}

/// Every texture the layers may take.
pub fn textures() -> &'static [String] {
    static TEXTURES: LazyLock<Vec<String>> = LazyLock::new(|| {
        let Some(pack) = pomme_modpack::active() else {
            return Vec::new();
        };
        let ids = CODES.values().filter(|id| {
            let namespace = id.namespace();
            namespace == "minecraft" || pack.has_mod(namespace)
        });
        let both = |id: &Identifier| [false, true].map(|shield| texture(&id.to_string(), shield));
        let base = [SHIELD_BASE.to_owned()];
        ids.flat_map(both).chain(base).collect()
    });
    &TEXTURES
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::{NbtList, NbtTag};

    use super::*;

    fn banner(patterns: &[(&str, i32)]) -> NbtCompound {
        let layer = |&(code, color): &(&str, i32)| {
            NbtCompound::from_values(vec![
                ("Pattern".into(), NbtTag::String(code.into())),
                ("Color".into(), NbtTag::Int(color)),
            ])
        };
        let layers = patterns.iter().map(layer).collect();
        let layers = NbtTag::List(NbtList::Compound(layers));
        NbtCompound::from_values(vec![("Patterns".into(), layers)])
    }

    #[test]
    fn codes_name_their_patterns() {
        assert_eq!(CODES.len(), 41 + 15);
        let layers = layers(&banner(&[("cre", 15), ("nope", 1), ("tfn", 99)]));
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].asset_id, "minecraft:creeper");
        assert_eq!(layers[0].color, 15);
        assert_eq!(layers[1].asset_id, "twilightforest:naga");
        assert_eq!(layers[1].color, 0);
    }

    #[test]
    fn a_key_holds_the_layers() {
        let tag = banner(&[("cre", 15), ("tfn", 1)]);
        let key = key_of("red_banner", false, &tag).unwrap();
        assert_eq!(key, "red_banner^minecraft:creeper,15;twilightforest:naga,1");
        assert_eq!(base(&key), "red_banner");
        assert_eq!(tints(&key).count(), 2);
        assert_eq!(
            texture("twilightforest:naga", false),
            "twilightforest:entity/banner/naga"
        );
        assert_eq!(key_of("red_banner", false, &NbtCompound::new()), None);
        // A shield with banner data always has its base colour.
        let key = key_of("shield", true, &NbtCompound::new()).unwrap();
        assert_eq!(key, "shield^minecraft:base,0");
        assert_eq!(tints("stone").count(), 0);
    }
}
