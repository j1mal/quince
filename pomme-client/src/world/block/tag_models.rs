//! Items and blocks whose model a mod picks by a name in the item's tag or
//! the block entity: `tag_models` in `modded/compat/<mod>.json` says where
//! the name is and what the models are called.
//!
//! The item definition gets a case for each model. The block is drawn from
//! the same meshes every frame, as chunks don't know block entities.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::Vec3;
use pomme_item::ItemStackData;
use pomme_item::components::{CustomData, Nbt};
use pomme_registry::Identifier;
use pomme_registry::builtin::ItemKind;
use serde_json::{Value, json};
use simdnbt::owned::{NbtCompound, NbtTag};

use super::item_model::ItemContext;
use super::model::{BakedModel, BakedQuad};
use super::render_assets::BlockRenderAssets;
use crate::renderer::chunk::atlas::{AtlasRegion, AtlasUVMap};
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::entity_model::pack_normal;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};

/// The item model property that reads the name.
pub const PROPERTY: &str = "quince:tag";
/// Where a block item keeps what its block entity takes.
const BLOCK_ENTITY: &str = "BlockEntityTag";

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TagModels {
    /// The way to the name in the item's tag, and on into one that is JSON.
    tag: Vec<String>,
    /// The models, `%s` being the name without its namespace.
    models: String,
    /// The name of a list there that isn't empty.
    filled: Option<String>,
    /// The name of a stack without one.
    none: Option<String>,
}

/// The longest JSON read from a tag.
const MAX_JSON: usize = 1 << 16;

static ALL: LazyLock<HashMap<String, TagModels>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        tag_models: HashMap<String, TagModels>,
    }
    if pomme_modpack::active().is_none() && !cfg!(test) {
        return HashMap::new();
    }
    crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.tag_models)
        .collect()
});

/// Gives the definition of `item` a case for each of the `models` there are.
pub fn add(definition: &mut Value, item: &str, models: impl Iterator<Item = String>) {
    let Some(rule) = ALL.get(item) else { return };
    let Some((before, after)) = rule.models.split_once("%s") else {
        return;
    };
    let cases: Vec<_> = models
        .filter_map(|model| {
            let name = model.strip_prefix(before)?.strip_suffix(after)?;
            Some(json!({"when": name, "model": {"type": "minecraft:model", "model": model}}))
        })
        .collect();
    if let Some(plain) = definition.get("model").filter(|_| !cases.is_empty()) {
        let select = json!({
            "type": "minecraft:select",
            "property": PROPERTY,
            "tag": rule.tag,
            "cases": cases,
            "fallback": plain,
        });
        definition["model"] = select;
    }
}

/// The name at `path` in the stack's tag, without its namespace.
pub fn name(stack: &ItemStackData, path: &[String]) -> Option<String> {
    let rule = ALL.get(stack.kind.to_str());
    let filled = rule.and_then(|rule| rule.filled.as_deref());
    let none = || rule.and_then(|rule| rule.none.clone());
    read(stack, path, filled).or_else(none)
}

fn read(stack: &ItemStackData, path: &[String], filled: Option<&str>) -> Option<String> {
    let data = stack.component::<CustomData>()?;
    let (last, before) = path.split_last()?;
    let tag = data.nbt.compound()?;
    let mut tag: &NbtCompound = &tag;
    for (i, name) in before.iter().enumerate() {
        if let Some(json) = tag.string(name) {
            return in_json(&json.to_str(), &path[i + 1..], filled);
        }
        tag = tag.compound(name)?;
    }
    if let Some(number) = tag.int(last) {
        return Some(number.to_string());
    }
    let name = tag.string(last)?.to_str();
    Some(Identifier::new(name).path().to_owned())
}

fn in_json(json: &str, path: &[String], filled: Option<&str>) -> Option<String> {
    if json.len() > MAX_JSON {
        return None;
    }
    let json: Value = serde_json::from_str(json).ok()?;
    match path.iter().try_fold(&json, |at, name| at.get(name))? {
        Value::String(name) => Some(name.to_lowercase()),
        Value::Array(list) if !list.is_empty() => filled.map(str::to_owned),
        _ => None,
    }
}

/// Whether [`push`] draws `block`.
pub fn is_drawn(block: &str) -> bool {
    let rule = ALL.get(block);
    rule.is_some_and(|rule| rule.tag.first().is_some_and(|tag| tag == BLOCK_ENTITY))
}

/// Takes such a block's mesh out of the chunks.
// TODO: the cracks of breaking one, which follow this mesh.
pub fn hide(model: &mut BakedModel, block: &str) {
    if is_drawn(block) {
        model.quads.clear();
    }
}

/// Draws the block with the block entity `nbt` at `origin`.
pub fn push(
    quads: &mut Vec<CustomQuad>,
    assets: &BlockRenderAssets,
    atlas: &AtlasUVMap,
    (block, nbt): (&str, &NbtCompound),
    origin: Vec3,
    light: LightLevels,
) {
    let Ok(kind) = block.parse::<ItemKind>() else {
        return;
    };
    let tag = NbtCompound::from_values(vec![(BLOCK_ENTITY.into(), NbtTag::Compound(nbt.clone()))]);
    let nbt = Nbt::new(&NbtTag::Compound(tag));
    let stack = ItemStackData::new(kind, 1).with(&CustomData { nbt });
    let Some(model) = assets
        .stack_model_key(&stack, &ItemContext::default())
        .and_then(|key| Some(assets.get_item_model(&key)?.into_owned()))
    else {
        return;
    };
    let light = light.lane();
    quads.extend(model.quads.iter().map(|quad| CustomQuad {
        texture: CustomTexture::BlockAtlas,
        render: CustomRender::Cutout,
        corners: corners(atlas.region(quad.texture), quad, origin, light),
    }));
}

fn corners(region: AtlasRegion, quad: &BakedQuad, origin: Vec3, light: f32) -> [CustomVertex; 4] {
    let shade = shade(quad);
    [0, 1, 2, 3].map(|i| CustomVertex {
        position: (origin + Vec3::from(quad.positions[i])).into(),
        uv: [
            region.u_min + (region.u_max - region.u_min) * quad.uvs[i][0],
            region.v_min + (region.v_max - region.v_min) * quad.uvs[i][1],
        ],
        color: [shade, shade, shade, 255],
        // The shade is in the colour.
        normal: pack_normal(Vec3::Y),
        light,
    })
}

/// `ClientLevel.getShade`.
fn shade(quad: &BakedQuad) -> u8 {
    use super::model::Direction;
    match quad.shade_face {
        Some(Direction::Down) => 127,
        Some(Direction::North | Direction::South) => 204,
        Some(Direction::East | Direction::West) => 153,
        _ => 255,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EGG: &str = "dragonmounts:dragon_egg";

    #[test]
    fn each_model_becomes_a_case() {
        let plain = json!({"type": "minecraft:model", "model": "dragonmounts:item/dragon_egg"});
        let mut definition = json!({"model": plain});
        let models = [
            "dragonmounts:block/dragon_eggs/ice_dragon_egg",
            "dragonmounts:block/dragon_eggs/ice",
            "minecraft:block/dragon_egg",
        ];
        add(&mut definition, EGG, models.into_iter().map(str::to_owned));
        let select = &definition["model"];
        assert_eq!(select["fallback"], plain);
        assert_eq!(select["cases"].as_array().unwrap().len(), 1);
        assert_eq!(select["cases"][0]["when"], "ice");

        let mut other = json!({"model": 1});
        add(
            &mut other,
            "minecraft:stone",
            models.into_iter().map(str::to_owned),
        );
        assert_eq!(other, json!({"model": 1}));
    }

    #[test]
    fn the_name_is_read_from_the_tag() {
        let breed = NbtCompound::from_values(vec![(
            "Breed".into(),
            NbtTag::String("dragonmounts:ice".into()),
        )]);
        let tag = NbtCompound::from_values(vec![(BLOCK_ENTITY.into(), NbtTag::Compound(breed))]);
        let nbt = Nbt::new(&NbtTag::Compound(tag));
        let stack = ItemStackData::new(ItemKind::DragonEgg, 1).with(&CustomData { nbt });
        assert_eq!(name(&stack, &ALL[EGG].tag).as_deref(), Some("ice"));
        assert_eq!(name(&stack, &["nope".to_owned()]), None);
        let tag = NbtCompound::from_values(vec![("Configuration".into(), NbtTag::Int(7))]);
        let nbt = Nbt::new(&NbtTag::Compound(tag));
        let stack = ItemStackData::new(ItemKind::Paper, 1).with(&CustomData { nbt });
        assert_eq!(
            name(&stack, &["Configuration".to_owned()]).as_deref(),
            Some("7")
        );
        assert!(is_drawn(EGG) && !is_drawn("minecraft:dragon_egg"));
    }

    #[test]
    fn the_name_may_be_in_json() {
        let path = ["rarity".to_owned()];
        let read = |json| in_json(json, &path, Some("known"));
        assert_eq!(read(r#"{"rarity":"RARE"}"#).as_deref(), Some("rare"));
        assert_eq!(read(r#"{"rarity":["a"]}"#).as_deref(), Some("known"));
        assert_eq!(read(r#"{"rarity":[]}"#), None);
        assert_eq!(read("{"), None);
    }
}
