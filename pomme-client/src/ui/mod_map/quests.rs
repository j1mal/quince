//! Waybound's marks on the maps: where the open quests lead, and the mobs
//! nearby that they ask for.

use std::collections::{HashMap, HashSet};

use glam::{DVec3, IVec3};
use serde_json::Value;

use super::points::{Look, Point};
use crate::net::waybound::Journal;

const MAX_MARKS: usize = 256;
/// Ticks between two looks around.
const EVERY: u64 = 10;
/// Marks nearer to each other than this share one, in pixels of the minimap.
const SHARED: f64 = 24.0;
const LOOK: Look = Look {
    rgb: [1.0, 1.0, 0.33],
    letter: Some("!"),
};

/// A mob that a quest could ask for.
pub struct Mob<'a> {
    pub id: u64,
    /// Its entity type's whole id.
    pub kind: &'a str,
    pub at: DVec3,
}

#[derive(Clone)]
struct Mark {
    key: String,
    title: String,
    at: IVec3,
}

struct Place {
    dimension: String,
    mark: Mark,
}

struct Wanted {
    quest: String,
    title: String,
}

#[derive(Default)]
pub struct Quests {
    version: u64,
    looked: Option<u64>,
    places: Vec<Place>,
    /// By entity type.
    wanted: HashMap<String, Vec<Wanted>>,
    marks: Vec<Mark>,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or_default()
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// The `dimension`, `x`, `y` and `z` of `value`.
fn place(value: &Value, key: String, title: &str) -> Option<Place> {
    let number = |key| {
        let number = i32::try_from(value.get(key)?.as_i64()?).ok()?;
        (number.unsigned_abs() <= 30_000_000).then_some(number)
    };
    Some(Place {
        dimension: text(value, "dimension")?,
        mark: Mark {
            key,
            title: title.to_owned(),
            at: IVec3::new(number("x")?, number("y")?, number("z")?),
        },
    })
}

/// A quest's goal that isn't reached yet.
fn is_open(objective: &Value) -> bool {
    let whole = |value: Option<&Value>| value.and_then(Value::as_i64);
    let count = objective.get("data").and_then(|data| data.get("count"));
    whole(objective.get("progress")) < whole(count)
}

impl Quests {
    /// Whether it's time to look around.
    pub fn is_due(&self, tick: u64) -> bool {
        self.looked.is_none_or(|last| tick.abs_diff(last) >= EVERY)
    }

    /// Reads the journal again if it changed.
    fn read(&mut self, journal: &Journal) {
        if self.version == journal.version {
            return;
        }
        *self = Self {
            version: journal.version,
            ..Self::default()
        };
        for section in journal.sections().values() {
            if section.get("kind").and_then(Value::as_str) == Some("quests") {
                for quest in list(section, "values") {
                    self.read_quest(quest);
                }
            }
        }
    }

    fn read_quest(&mut self, quest: &Value) {
        let map = quest.get("map").unwrap_or(&Value::Null);
        let mode = text(map, "mode");
        let off = mode.as_deref() == Some("off");
        let Some(id) = text(quest, "id").filter(|_| !off) else {
            return;
        };
        if !flag(quest, "unlocked") || flag(quest, "complete") {
            return;
        }
        let title = text(quest, "title").unwrap_or_default();
        if mode.as_deref() == Some("fixed") {
            self.places.extend(place(map, id, &title));
            return;
        }
        for objective in list(quest, "objectives").filter(|objective| is_open(objective)) {
            let data = objective.get("data").unwrap_or(&Value::Null);
            match objective.get("type").and_then(Value::as_str) {
                Some("waybound:location") => {
                    let key = format!("{id}:{}", text(objective, "id").unwrap_or_default());
                    self.places.extend(place(data, key, &title));
                }
                Some("waybound:kill" | "waybound:interact_entity") => {
                    if let Some(kind) = text(data, "entity") {
                        self.wanted.entry(kind).or_default().push(Wanted {
                            quest: id.clone(),
                            title: title.clone(),
                        });
                    }
                }
                _ => {}
            }
        }
    }

    /// Looks for what the quests ask for in `dimension` around `eye`.
    pub fn look<'a>(
        &mut self,
        journal: &Journal,
        tick: u64,
        dimension: &str,
        eye: DVec3,
        mobs: impl Iterator<Item = Mob<'a>>,
    ) {
        self.read(journal);
        self.looked = Some(tick);
        let places = self.places.iter();
        self.marks = places
            .filter(|place| place.dimension == dimension)
            .map(|place| place.mark.clone())
            .take(MAX_MARKS)
            .collect();
        if self.wanted.is_empty() {
            return;
        }
        let mut near: Vec<(Mob, &Vec<Wanted>)> = mobs
            .filter_map(|mob| Some((self.wanted.get(mob.kind)?, mob)))
            .map(|(wanted, mob)| (mob, wanted))
            .collect();
        near.sort_by(|(a, _), (b, _)| {
            let far = |mob: &Mob| mob.at.distance_squared(eye);
            far(a).total_cmp(&far(b))
        });
        let mut told = HashSet::new();
        let marks = near.into_iter().flat_map(|(mob, wanted)| {
            wanted.iter().map(move |wanted| Mark {
                key: format!("{}:{}", wanted.quest, mob.id),
                title: wanted.title.clone(),
                at: mob.at.floor().as_ivec3(),
            })
        });
        let marks = marks.filter(|mark| told.insert(mark.key.clone()));
        self.marks.extend(marks.take(MAX_MARKS));
    }

    /// The marks where `place` puts them, those less than `near` apart as one.
    fn grouped(&self, near: f64, place: impl Fn(DVec3) -> (f64, f64)) -> Vec<Point> {
        let mut marks: Vec<&Mark> = self.marks.iter().collect();
        marks.sort_by(|a, b| a.key.cmp(&b.key));
        let mut groups: Vec<((f64, f64), Point)> = Vec::new();
        for mark in marks {
            let at = place(mark.at.as_dvec3());
            let close = |((x, y), _): &&mut ((f64, f64), Point)| (x - at.0).hypot(y - at.1) < near;
            if let Some((_, point)) = groups.iter_mut().find(close) {
                point.name = "Nearby quests".to_owned();
                continue;
            }
            groups.push((
                at,
                Point {
                    at: mark.at.to_array(),
                    name: mark.title.clone(),
                    color: 0,
                    death: false,
                    hidden: false,
                    look: Some(LOOK),
                },
            ));
        }
        groups.into_iter().map(|(_, point)| point).collect()
    }

    /// For a minimap of `side` pixels with `zoom` of them to a block, where
    /// what is outside waits at the edge.
    pub fn on_minimap(&self, middle: DVec3, zoom: f64, side: f64) -> Vec<Point> {
        let edge = SHARED.max(side / 2.0 - 14.0);
        self.grouped(SHARED, |at| {
            let (x, z) = ((at.x - middle.x) * zoom, (at.z - middle.z) * zoom);
            let over = (x.hypot(z) / edge).max(1.0);
            (x / over, z / over)
        })
    }

    /// For a world map with `zoom` pixels to a block.
    pub fn on_world_map(&self, zoom: f64) -> Vec<Point> {
        let near = (20.0 / zoom).clamp(SHARED, 4096.0);
        self.grouped(near, |at| (at.x, at.z))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn quests(all: Value) -> Quests {
        let mut quests = Quests::default();
        for quest in all.as_array().unwrap() {
            quests.read_quest(quest);
        }
        quests
    }

    fn look(quests: &mut Quests, mobs: &[(u64, &str, f64)]) {
        let journal = Journal::default();
        quests.version = journal.version;
        let mobs = mobs.iter().map(|&(id, kind, x)| Mob {
            id,
            kind,
            at: DVec3::new(x, 64.0, 0.0),
        });
        quests.look(&journal, 1, "minecraft:overworld", DVec3::ZERO, mobs);
    }

    fn hunt() -> Value {
        json!({"id": "hunt", "title": "Hunt", "unlocked": true, "objectives": [
            {"id": "a", "type": "waybound:kill", "progress": 1,
             "data": {"entity": "minecraft:cow", "count": 2}},
            {"id": "b", "type": "waybound:kill", "progress": 2,
             "data": {"entity": "minecraft:pig", "count": 2}},
        ]})
    }

    #[test]
    fn open_quests_mark_their_mobs() {
        let mut all = quests(json!([hunt()]));
        look(
            &mut all,
            &[
                (1, "minecraft:cow", 90.0),
                (2, "minecraft:pig", 5.0),
                (3, "minecraft:cow", -90.0),
            ],
        );
        let points = all.on_minimap(DVec3::ZERO, 1.0, 174.0);
        assert_eq!(points.len(), 2);
        assert!(
            points
                .iter()
                .all(|point| point.look == Some(LOOK) && point.name == "Hunt")
        );
        // Seen from far off they are one.
        let points = all.on_minimap(DVec3::new(0.0, 0.0, 9000.0), 1.0, 174.0);
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].name, "Nearby quests");
        assert_eq!(all.on_world_map(0.1).len(), 1);
    }

    #[test]
    fn places_show_in_their_dimension_until_done() {
        let at = |dimension: &str| json!({"mode": "fixed", "dimension": dimension, "x": 1, "y": 2, "z": 3});
        let quest = |id: &str, map: Value, complete: bool| json!({"id": id, "title": id, "unlocked": true, "complete": complete, "map": map});
        let mut all = quests(json!([
            quest("here", at("minecraft:overworld"), false),
            quest("there", at("minecraft:the_nether"), false),
            quest("done", at("minecraft:overworld"), true),
            quest("broken", json!({"mode": "fixed", "x": 1e300}), false),
            3,
        ]));
        look(&mut all, &[]);
        let points = all.on_world_map(1.0);
        assert_eq!(points.len(), 1);
        assert_eq!((points[0].name.as_str(), points[0].at), ("here", [1, 2, 3]));
    }

    #[test]
    fn hidden_and_locked_quests_mark_nothing() {
        let mut off = hunt();
        off["map"] = json!({"mode": "off"});
        let mut locked = hunt();
        locked["unlocked"] = json!(false);
        let mut all = quests(json!([off, locked]));
        look(&mut all, &[(1, "minecraft:cow", 0.0)]);
        assert!(all.on_world_map(1.0).is_empty());
    }
}
