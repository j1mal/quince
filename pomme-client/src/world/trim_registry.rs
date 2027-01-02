//! What a 1.20.1 server's registries say of armour trims: a stack only names
//! its material and pattern, and its picture, colour and icon go by these.
//!
//! Stacks are read and icons chosen far from the connection, so this is kept
//! here once, for the one server there is.

use std::collections::HashMap;
use std::sync::{LazyLock, PoisonError, RwLock};

use pomme_item::ItemStackData;
use pomme_item::components::{CustomData, Trim};
use pomme_registry::{Holder, Identifier};
use simdnbt::owned::NbtCompound;

use crate::net::registry_holder::RegistryHolder;

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Which palette colours it.
    pub asset_name: String,
    /// `trim_type` in item models.
    pub index: f32,
    /// Of its name, as `#rrggbb` or a colour's name.
    pub color: Option<String>,
}

#[derive(Default)]
struct Known {
    materials: HashMap<Identifier, Material>,
    /// The picture of each pattern.
    patterns: HashMap<Identifier, Identifier>,
}

static KNOWN: LazyLock<RwLock<Known>> = LazyLock::new(Default::default);

/// Takes in a server's registries.
pub fn hear(registries: &RegistryHolder) {
    let entries = |name: &str| {
        let registry = registries.get(&name.into());
        registry.into_iter().flat_map(|registry| &registry.map)
    };
    let known = Known {
        materials: entries("minecraft:trim_material")
            .filter_map(|(id, entry)| Some((id.clone(), material(entry)?)))
            .collect(),
        patterns: entries("minecraft:trim_pattern")
            .filter_map(|(id, entry)| {
                let asset = entry.string("asset_id")?.to_str();
                Some((id.clone(), Identifier::new(asset)))
            })
            .collect(),
    };
    *KNOWN.write().unwrap_or_else(PoisonError::into_inner) = known;
}

/// `None` for one in the form newer versions have, without an index.
fn material(entry: &NbtCompound) -> Option<Material> {
    Some(Material {
        asset_name: entry.string("asset_name")?.to_str().into_owned(),
        index: entry.float("item_model_index")?,
        color: color(entry),
    })
}

/// The description's colour; the description may be JSON in a string.
fn color(entry: &NbtCompound) -> Option<String> {
    if let Some(description) = entry.compound("description") {
        return Some(description.string("color")?.to_str().into_owned());
    }
    let json = entry.string("description")?.to_str();
    let description: serde_json::Value = serde_json::from_str(&json).ok()?;
    Some(description["color"].as_str()?.to_owned())
}

pub fn of_material(id: &Identifier) -> Option<Material> {
    let known = KNOWN.read().unwrap_or_else(PoisonError::into_inner);
    known.materials.get(id).cloned()
}

pub fn picture_of(pattern: &Identifier) -> Option<Identifier> {
    let known = KNOWN.read().unwrap_or_else(PoisonError::into_inner);
    known.patterns.get(pattern).cloned()
}

/// `ItemModelGenerators.GENERATED_TRIM_MODELS`: the `trim_type` of the game's
/// own materials.
const OWN: [(&str, f32); 10] = [
    ("quartz", 0.1),
    ("iron", 0.2),
    ("netherite", 0.3),
    ("redstone", 0.4),
    ("copper", 0.5),
    ("gold", 0.6),
    ("emerald", 0.7),
    ("diamond", 0.8),
    ("lapis", 0.9),
    ("amethyst", 1.0),
];

/// The material whose picture the game's own armour has for another: a mod's
/// takes the one of the next lower number.
pub fn nearest_own(asset_name: &str) -> Option<&'static str> {
    let known = KNOWN.read().unwrap_or_else(PoisonError::into_inner);
    let material = (known.materials.values()).find(|known| known.asset_name == asset_name)?;
    nearest(material.index)
}

fn nearest(index: f32) -> Option<&'static str> {
    let reached = OWN.iter().rev().find(|(_, least)| index >= *least);
    reached.map(|(name, _)| *name)
}

/// The `trim_type` of `stack` in item models; below all there are without a
/// trim.
pub fn trim_type(stack: &ItemStackData) -> f32 {
    let Some(trim) = stack.component::<Trim>() else {
        return f32::NEG_INFINITY;
    };
    let data = stack.component::<CustomData>();
    let tag = data.as_ref().and_then(|data| data.nbt.compound());
    let named = tag.and_then(|tag| {
        let material = tag.compound("Trim")?.string("material")?.to_str();
        Some(of_material(&Identifier::new(material))?.index)
    });
    named.unwrap_or_else(|| match &trim.material {
        Holder::Direct(material) => OWN
            .iter()
            .find(|(name, _)| *name == material.palette_id.path())
            .map_or(0.0, |(_, index)| *index),
        // TODO: a material that names a registry entry.
        Holder::Reference(_) => 0.0,
    })
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    #[test]
    fn a_mods_material_takes_the_next_lower_of_the_games() {
        assert_eq!(nearest(0.808412), Some("diamond"));
        assert_eq!(nearest(1.008412), Some("amethyst"));
        assert_eq!(nearest(0.008412), None);
        assert_eq!(nearest(0.3), Some("netherite"));
    }

    #[test]
    fn a_material_is_read_as_the_server_sends_it() {
        let entry = |color| {
            NbtCompound::from_values(vec![
                ("asset_name".into(), NbtTag::String("a-b".into())),
                ("item_model_index".into(), NbtTag::Float(0.808412)),
                ("description".into(), color),
            ])
        };
        let json = r##"{"color":"#A3EDF7","translate":"trim_material.a.b"}"##;
        let read = material(&entry(NbtTag::String(json.into()))).unwrap();
        assert_eq!(read.asset_name, "a-b");
        assert_eq!(read.index, 0.808412);
        assert_eq!(read.color.as_deref(), Some("#A3EDF7"));
        let broken = material(&entry(NbtTag::Int(3))).unwrap();
        assert_eq!(broken.color, None);
        assert_eq!(material(&NbtCompound::new()), None);
    }
}
