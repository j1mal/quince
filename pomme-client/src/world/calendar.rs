//! A mod's calendar shows the time of year through `overrides` on two
//! properties of its own: which kind of year it is where the player stands,
//! and how far it is. Their names are `calendar` in the mod's `seasons`.

use std::sync::{Mutex, PoisonError};

use serde::Deserialize;
use serde_json::{Value, json};

/// The range property of our own that tells one of the two.
pub const PROPERTY: &str = "quince:calendar";

/// The names of the two properties.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Names {
    kind: String,
    time: String,
}

/// Which pictures a calendar takes, by the mod's numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Standard = 0,
    Tropical = 1,
    /// Where there are no seasons.
    None = 2,
}

/// What a range asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hand {
    Kind,
    Time,
}

/// What calendars show now: they are kept here once, for the one player there
/// is, as item models are read wherever a stack is drawn.
static SHOWN: Mutex<(Kind, f32)> = Mutex::new((Kind::None, 0.0));

pub fn show(kind: Kind, time: f32) {
    *SHOWN.lock().unwrap_or_else(PoisonError::into_inner) = (kind, time.clamp(0.0, 1.0));
}

impl Hand {
    /// The hand that a range `node` of ours reads.
    pub fn parse(node: &Value) -> Option<Self> {
        (node["property"] == PROPERTY).then(|| match node["hand"].as_str() {
            Some("time") => Self::Time,
            _ => Self::Kind,
        })
    }

    pub fn get(self) -> f32 {
        let (kind, time) = *SHOWN.lock().unwrap_or_else(PoisonError::into_inner);
        match self {
            Self::Kind => f32::from(kind as u8),
            Self::Time => time,
        }
    }
}

/// Turns a calendar's overrides into ranges over its two properties. `read`
/// gives a model's own JSON.
pub fn add(definition: &mut Value, read: impl FnOnce(&str) -> Option<Value>) {
    if let Some(names) = super::seasons::calendar() {
        add_named(definition, names, read);
    }
}

fn add_named(definition: &mut Value, names: &Names, read: impl FnOnce(&str) -> Option<Value>) {
    let Some(plain) = definition.get("model") else {
        return;
    };
    let Some(model) = plain["model"].as_str().and_then(read) else {
        return;
    };
    let overrides: Vec<_> = (model["overrides"].as_array().into_iter().flatten())
        .filter_map(|entry| {
            let when = entry["predicate"].as_object()?;
            let least = |name: &String| when.get(name).and_then(Value::as_f64);
            Some((least(&names.kind)?, least(&names.time)?, &entry["model"]))
        })
        .collect();
    if overrides.is_empty() {
        return;
    }
    let steps = |of: fn(&(f64, f64, &Value)) -> f64| {
        let mut steps: Vec<f64> = overrides.iter().map(of).collect();
        steps.sort_by(f64::total_cmp);
        steps.dedup();
        steps
    };
    let range = |hand, entries: Vec<Value>| {
        json!({
            "type": "minecraft:range_dispatch",
            "property": PROPERTY,
            "hand": hand,
            "entries": entries,
            "fallback": plain,
        })
    };
    // `ItemOverrides.resolve`: the last that is reached, in their own order.
    let drawn = |kind: f64, time: f64| {
        let mut all = overrides.iter().rev();
        let (.., model) = all.find(|(a, b, _)| kind >= *a && time >= *b)?;
        let mut drawn = plain.clone();
        drawn["model"] = (*model).clone();
        Some(json!({"threshold": time, "model": drawn}))
    };
    let times = steps(|(_, time, _)| *time);
    let kinds = (steps(|(kind, ..)| *kind).into_iter())
        .map(|kind| {
            let months = times.iter().filter_map(|&time| drawn(kind, time)).collect();
            json!({"threshold": kind, "model": range("time", months)})
        })
        .collect();
    let range = range("kind", kinds);
    definition["model"] = range;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calendar_has_a_picture_for_each_kind_of_year() {
        let names = Names {
            kind: "s:kind".to_owned(),
            time: "s:time".to_owned(),
        };
        let mut definition = json!({"model": {"type": "minecraft:model", "model": "s:item/c"}});
        add_named(&mut definition, &names, |_| {
            Some(json!({"overrides": [
                {"predicate": {"s:kind": 0, "s:time": 0}, "model": "spring"},
                {"predicate": {"s:kind": 0, "s:time": 0.5}, "model": "autumn"},
                {"predicate": {"s:kind": 1, "s:time": 0}, "model": "dry"},
                {"predicate": {"s:kind": 1, "s:time": 0.5}, "model": "wet"},
                {"predicate": {"s:kind": 2, "s:time": 0}, "model": "none"},
            ]}))
        });
        let shown = |kind: usize, time: usize| {
            definition["model"]["entries"][kind]["model"]["entries"][time]["model"]["model"]
                .as_str()
                .unwrap()
        };
        assert_eq!([shown(0, 0), shown(0, 1)], ["spring", "autumn"]);
        assert_eq!([shown(1, 0), shown(1, 1)], ["dry", "wet"]);
        assert_eq!([shown(2, 0), shown(2, 1)], ["none", "none"]);
    }
}
