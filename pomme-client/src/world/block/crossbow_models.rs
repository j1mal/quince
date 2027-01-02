//! 1.20.1 crossbow models show loading and what is loaded through `overrides`
//! on `pulling`, `pull`, `charged` and `firework`, which mods also register
//! under names of their own; an item definition selects on the charge.

use serde_json::{Value, json};

/// What a crossbow's overrides ask for.
#[derive(Clone, Copy, Default)]
struct Shown {
    pulling: bool,
    pull: f64,
    charged: bool,
    firework: bool,
}

/// Gives the `definition` of a crossbow its loading and loaded models. `read`
/// gives a model's own JSON.
pub fn add(definition: &mut Value, read: impl FnOnce(&str) -> Option<Value>) {
    let Some(own) = definition.get("model") else {
        return;
    };
    // The export already has a condition where an item changes in use.
    let plain = match own["type"].as_str().map(short) {
        Some("condition") if own["property"].as_str().map(short) == Some("using_item") => {
            &own["on_false"]
        }
        _ => own,
    };
    let (Some("model"), Some(name)) = (plain["type"].as_str().map(short), plain["model"].as_str())
    else {
        return;
    };
    let Some(model) = read(name) else { return };
    let overrides: Vec<_> = (model["overrides"].as_array().into_iter().flatten())
        .filter_map(|entry| Some((entry["predicate"].as_object()?, entry["model"].as_str()?)))
        .collect();
    let has = |wanted: &str| {
        let mut names = overrides.iter().flat_map(|(when, _)| when.keys());
        names.any(|name| bare(name) == wanted)
    };
    if !has("pulling") || !has("charged") {
        return;
    }
    // `ItemOverrides.resolve`: the last that matches.
    let drawn = |shown: Shown| {
        let found = (overrides.iter().rev())
            .find(|(when, _)| when.iter().all(|(name, least)| shown.reaches(name, least)));
        let mut drawn = plain.clone();
        if let Some((_, model)) = found {
            drawn["model"] = json!(model);
        }
        drawn
    };
    let pulled = |pull| {
        drawn(Shown {
            pulling: true,
            pull,
            ..Shown::default()
        })
    };
    let mut steps: Vec<f64> = (overrides.iter().flat_map(|(when, _)| when.iter()))
        .filter(|(name, _)| bare(name) == "pull")
        .filter_map(|(_, least)| least.as_f64())
        .collect();
    steps.sort_by(f64::total_cmp);
    steps.dedup();
    let entries: Vec<_> = (steps.iter())
        .map(|&step| json!({"threshold": step, "model": pulled(step)}))
        .collect();
    let loaded = |firework| {
        drawn(Shown {
            charged: true,
            firework,
            ..Shown::default()
        })
    };
    definition["model"] = json!({
        "type": "minecraft:select",
        "property": "minecraft:charge_type",
        "cases": [
            {"when": "arrow", "model": loaded(false)},
            {"when": "rocket", "model": loaded(true)},
        ],
        "fallback": {
            "type": "minecraft:condition",
            "property": "minecraft:using_item",
            "on_true": {
                "type": "minecraft:range_dispatch",
                "property": "minecraft:crossbow/pull",
                "entries": entries,
                "fallback": pulled(0.0),
            },
            "on_false": plain,
        },
    });
}

impl Shown {
    /// Whether an override's property is at `least` so much. Those not known
    /// here are 0.
    fn reaches(self, property: &str, least: &Value) -> bool {
        let value = match bare(property) {
            "pulling" => f64::from(self.pulling),
            "pull" => self.pull,
            "charged" => f64::from(self.charged),
            "firework" => f64::from(self.firework),
            _ => 0.0,
        };
        least.as_f64().is_some_and(|least| value >= least)
    }
}

fn bare(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mods_crossbow_shows_its_loading_and_its_load() {
        let model = json!({"overrides": [
            {"predicate": {"m:pulling": 1}, "model": "m:item/pull_0"},
            {"predicate": {"m:pulling": 1, "m:pull": 0.58}, "model": "m:item/pull_1"},
            {"predicate": {"m:charged": 1}, "model": "m:item/arrow"},
            {"predicate": {"m:charged": 1, "m:firework": 1}, "model": "m:item/rocket"},
            {"predicate": {"m:charged": 1, "other:flare": 1}, "model": "m:item/flare"},
        ]});
        let plain = json!({"type": "minecraft:model", "model": "m:item/bow"});
        let in_use = json!({"type": "minecraft:condition", "property": "minecraft:using_item",
            "on_true": plain, "on_false": plain});
        for own in [&plain, &in_use] {
            let mut definition = json!({ "model": own });
            add(&mut definition, |name| {
                (name == "m:item/bow").then(|| model.clone())
            });
            let made = &definition["model"];
            assert_eq!(made["cases"][0]["model"]["model"], "m:item/arrow");
            assert_eq!(made["cases"][1]["model"]["model"], "m:item/rocket");
            let fallback = &made["fallback"];
            assert_eq!(fallback["on_false"], plain);
            let pulling = &fallback["on_true"];
            assert_eq!(pulling["fallback"]["model"], "m:item/pull_0");
            assert_eq!(pulling["entries"][0]["threshold"], 0.58);
            assert_eq!(pulling["entries"][0]["model"]["model"], "m:item/pull_1");
        }
    }

    #[test]
    fn other_items_stay_as_they_are() {
        let before = json!({"model": {"type": "minecraft:model", "model": "a:item/bow"}});
        let mut definition = before.clone();
        let model = json!({"overrides": [
            {"predicate": {"pulling": 1}, "model": "a:item/bow_0"}]});
        add(&mut definition, |_| Some(model));
        assert_eq!(definition, before);
    }
}
