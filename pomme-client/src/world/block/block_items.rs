//! Items of blocks that no file gives a model: some mods (BCLib's) make those
//! while the game runs, as their block. So do we.

use std::collections::{BTreeMap, HashSet};

use pomme_registry::builtin::ItemKind;
use serde::Deserialize;
use serde_json::{Value, json};

use super::json_bundle::JsonBundle;
use crate::resources::ResourceId;

#[derive(Deserialize)]
struct Blockstate {
    #[serde(default)]
    variants: BTreeMap<String, Value>,
    #[serde(default)]
    multipart: Vec<Value>,
}

/// The model of the first state.
// TODO: a wall's or fence's item has a model of its own; this is its post.
fn model_of(blockstate: &str) -> Option<String> {
    let mut blockstate: Blockstate = serde_json::from_str(blockstate).ok()?;
    let mut first = match blockstate.variants.into_values().next() {
        Some(variant) => variant,
        None => blockstate.multipart.first_mut()?.get_mut("apply")?.take(),
    };
    if let Value::Array(choices) = &mut first {
        first = choices.first_mut()?.take();
    }
    Some(first.get("model")?.as_str()?.to_owned())
}

/// The definitions of a pack's items that are in none of its files.
pub(super) fn missing(bundle: Option<&JsonBundle>) -> Vec<(ResourceId, String)> {
    let Some(bundle) = bundle.filter(|_| pomme_modpack::active().is_some()) else {
        return Vec::new();
    };
    let known: HashSet<&str> = bundle.item_names().iter().map(String::as_str).collect();
    let blocks = bundle.blockstates().iter();
    let modded = blocks.filter(|(name, _)| !known.contains(name.as_str()));
    modded
        .filter_map(|(name, blockstate)| {
            let (namespace, path) = name.split_once(':')?;
            name.parse::<ItemKind>().ok()?;
            let id = ResourceId::from_parts(namespace, &format!("items/{path}.json")).ok()?;
            let model =
                json!({"model": {"type": "minecraft:model", "model": model_of(blockstate)?}});
            Some((id, model.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_looks_like_the_first_state() {
        let model = |blockstate: &str| model_of(blockstate);
        let log = r#"{"variants": {"axis=y": {"model": "a:y"}, "axis=x": [{"model": "a:x", "x": 90}, {"model": "a:z"}]}}"#;
        assert_eq!(model(log).as_deref(), Some("a:x"));
        let wall = r#"{"multipart": [{"when": {"up": "true"}, "apply": {"model": "a:post"}}]}"#;
        assert_eq!(model(wall).as_deref(), Some("a:post"));
        for broken in [
            "{}",
            "[]",
            r#"{"variants": {"": []}}"#,
            r#"{"multipart": [1]}"#,
        ] {
            assert_eq!(model(broken), None, "{broken}");
        }
    }
}
