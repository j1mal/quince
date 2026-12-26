//! 1.20.1 item models show a trim through `overrides` on `trim_type`; an item
//! definition selects on the trim's material.

use serde_json::{Value, json};

/// `ItemModelGenerators.GENERATED_TRIM_MODELS`: each material's
/// `trim_type`.
// TODO: a mod's own material, whose `item_model_index` the server sends;
// those show the plain icon.
const MATERIALS: [(&str, f64); 10] = [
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

/// Adds the trims that the model `definition` draws has overrides for.
/// `read` gives a model's own JSON.
pub fn add(definition: &mut Value, read: impl FnOnce(&str) -> Option<Value>) {
    let Some(plain) = definition.get("model") else {
        return;
    };
    let kind = plain["type"].as_str().unwrap_or_default();
    let (true, Some(name)) = (kind.ends_with("model"), plain["model"].as_str()) else {
        return;
    };
    let Some(model) = read(name) else { return };
    let overrides: Vec<_> = model["overrides"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(trim_override)
        .collect();
    if overrides.is_empty() {
        return;
    }
    // `ItemOverrides.resolve`: the last whose threshold is reached.
    let cases: Vec<_> = MATERIALS
        .iter()
        .filter_map(|(material, value)| {
            let reached = |(threshold, _): &&(f64, &str)| *value >= threshold - 1e-4;
            let (_, model) = overrides.iter().rev().find(reached)?;
            let mut drawn = plain.clone();
            drawn["model"] = json!(model);
            Some(json!({"when": format!("minecraft:{material}"), "model": drawn}))
        })
        .collect();
    if !cases.is_empty() {
        let select = json!({
            "type": "minecraft:select",
            "property": "minecraft:trim_material",
            "cases": cases,
            "fallback": plain,
        });
        definition["model"] = select;
    }
}

/// An override on the trim alone.
fn trim_override(entry: &Value) -> Option<(f64, &str)> {
    let predicate = entry["predicate"].as_object()?;
    let (property, threshold) = predicate.iter().next()?;
    let alone = predicate.len() == 1 && property.trim_start_matches("minecraft:") == "trim_type";
    alone
        .then(|| threshold.as_f64().zip(entry["model"].as_str()))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_become_cases() {
        let plain = json!({"type": "minecraft:model", "model": "a:item/hat"});
        let mut definition = json!({"model": plain});
        add(&mut definition, |name| {
            assert_eq!(name, "a:item/hat");
            Some(json!({"overrides": [
                {"predicate": {"trim_type": 0.2}, "model": "a:item/hat_iron"},
                {"predicate": {"minecraft:trim_type": 0.6}, "model": "a:item/hat_gold"},
                {"predicate": {"pull": 0.6}, "model": "a:item/no"},
            ]}))
        });
        let select = &definition["model"];
        assert_eq!(select["fallback"], plain);
        let cases = select["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 9);
        assert_eq!(cases[0]["when"], "minecraft:iron");
        assert_eq!(cases[3]["model"]["model"], "a:item/hat_iron");
        assert_eq!(cases[4]["model"]["model"], "a:item/hat_gold");
    }

    #[test]
    fn other_definitions_stay() {
        let mut definition = json!({"model": {"type": "minecraft:model", "model": "a:item/b"}});
        let before = definition.clone();
        add(&mut definition, |_| Some(json!({"overrides": 3})));
        add(&mut definition, |_| None);
        assert_eq!(definition, before);
    }
}
