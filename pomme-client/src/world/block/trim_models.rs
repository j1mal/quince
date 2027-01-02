//! 1.20.1 item models show a trim through `overrides` on `trim_type`, the
//! number of its material (`world::trim_registry`); an item definition ranges
//! over it.

use serde_json::{Value, json};

/// The range property of our own that reads a stack's `trim_type`.
pub const PROPERTY: &str = "quince:trim_type";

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
    let mut steps: Vec<f64> = overrides.iter().map(|(threshold, _)| *threshold).collect();
    steps.sort_by(f64::total_cmp);
    steps.dedup();
    // `ItemOverrides.resolve`: the last that is reached, in their own order.
    let entries: Vec<_> = (steps.iter())
        .filter_map(|step| {
            let (_, model) = overrides.iter().rev().find(|(least, _)| step >= least)?;
            let mut drawn = plain.clone();
            drawn["model"] = json!(model);
            Some(json!({"threshold": step, "model": drawn}))
        })
        .collect();
    let range = json!({
        "type": "minecraft:range_dispatch",
        "property": PROPERTY,
        "entries": entries,
        "fallback": plain,
    });
    definition["model"] = range;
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
    fn overrides_become_steps() {
        let plain = json!({"type": "minecraft:model", "model": "a:item/hat"});
        let mut definition = json!({"model": plain});
        add(&mut definition, |name| {
            assert_eq!(name, "a:item/hat");
            Some(json!({"overrides": [
                {"predicate": {"minecraft:trim_type": 0.6}, "model": "a:item/hat_gold"},
                {"predicate": {"trim_type": 0.2}, "model": "a:item/hat_iron"},
                {"predicate": {"trim_type": 0.808}, "model": "a:item/hat_own"},
                {"predicate": {"pull": 0.6}, "model": "a:item/no"},
            ]}))
        });
        let range = &definition["model"];
        assert_eq!(range["fallback"], plain);
        let entries = range["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0]["threshold"], 0.2);
        // A later entry that is reached too wins over the closer one.
        assert_eq!(entries[1]["model"]["model"], "a:item/hat_iron");
        assert_eq!(entries[2]["model"]["model"], "a:item/hat_own");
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
