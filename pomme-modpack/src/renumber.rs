//! Fitting an export to a server that numbers the same content differently.
//! Forge hands out ids per world, so two servers running one pack disagree.
//!
//! The server's ids are kept beside the export and applied when it's next
//! loaded. An entry the server lacks just drops out; one the export lacks
//! can't be drawn, so ids naming one aren't used.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::{Error, Pack, Registries};

const FILE: &str = "server-ids.json";
/// Well past any real registry; bounds what a server can make us allocate.
const MAX_ID: u32 = 1 << 20;

/// A registry's names by id, from `(name, id)` pairs. `None` when an id is
/// used twice or out of range.
pub fn names_by_id<'a>(
    entries: impl IntoIterator<Item = (&'a str, u32)>,
) -> Option<Vec<Option<String>>> {
    let mut names: Vec<Option<String>> = Vec::new();
    for (name, id) in entries {
        if id >= MAX_ID {
            return None;
        }
        let index = id as usize;
        if names.len() <= index {
            names.resize(index + 1, None);
        }
        if names[index].replace(name.to_owned()).is_some() {
            return None;
        }
    }
    Some(names)
}

impl Pack {
    /// Keeps `ids` for the next [`Pack::load`] of this export.
    pub fn save_server_ids(&self, ids: &HashMap<String, Vec<Option<String>>>) -> Result<(), Error> {
        let path = self.root.join(FILE);
        let json = serde_json::to_vec(&serde_json::json!({ "registries": ids }));
        json.map_err(std::io::Error::from)
            .and_then(|json| std::fs::write(&path, json))
            .map_err(|source| Error::Io { path, source })
    }

    /// Applies kept ids. An unreadable file is ignored, as joining writes it
    /// again.
    pub(crate) fn apply_server_ids(&mut self) {
        let Ok(json) = std::fs::read(self.root.join(FILE)) else {
            return;
        };
        let Ok(server) = serde_json::from_slice::<Registries>(&json) else {
            return;
        };
        for (registry, names) in server.registries {
            let Some(ours) = self.registries.registries.get_mut(&registry) else {
                continue;
            };
            let known: HashSet<&String> = ours.iter().flatten().collect();
            if *ours == names || !names.iter().flatten().all(|name| known.contains(name)) {
                continue;
            }
            self.renumbered |= registry == "block";
            *ours = names;
        }
    }

    /// Puts a per-block table (`blocks` or `state`) in the server's order.
    pub(crate) fn renumber(&self, table: &mut Value) -> Option<()> {
        let blocks = self.root_blocks()?;
        let mut first_id = 0;
        let mut starts: HashMap<&str, u64> = HashMap::new();
        for name in self.registries.names("block").iter().flatten() {
            let block = blocks.get(name.as_str())?;
            starts.insert(name, first_id);
            first_id += states(block);
        }
        let mut entries: HashMap<String, Value> = table
            .get_mut("blocks")?
            .as_array_mut()?
            .drain(..)
            .filter_map(|entry| Some((entry.get("name")?.as_str()?.to_owned(), entry)))
            .collect();
        let mut ordered = Vec::with_capacity(entries.len());
        for name in self.registries.names("block").iter().flatten() {
            let mut entry = entries.remove(name)?;
            if let Some(old) = entry.get("first_id").and_then(Value::as_u64) {
                let default = entry.get("default_id")?.as_u64()?.checked_sub(old)?;
                let start = starts[name.as_str()];
                entry["first_id"] = start.into();
                entry["default_id"] = (start + default).into();
            }
            ordered.push(entry);
        }
        table["blocks"] = ordered.into();
        table["state_count"] = first_id.into();
        Some(())
    }

    fn root_blocks(&self) -> Option<HashMap<String, Value>> {
        let json = std::fs::read(self.root.join("blocks.json")).ok()?;
        let Value::Object(mut file) = serde_json::from_slice(&json).ok()? else {
            return None;
        };
        let Value::Array(blocks) = file.remove("blocks")? else {
            return None;
        };
        blocks
            .into_iter()
            .map(|block| Some((block.get("name")?.as_str()?.to_owned(), block)))
            .collect()
    }
}

/// How many states a `blocks.json` entry's properties give it.
fn states(block: &Value) -> u64 {
    let props = block.get("props").and_then(Value::as_array);
    props
        .into_iter()
        .flatten()
        .filter_map(|prop| prop.get(1)?.as_array())
        .map(|values| values.len() as u64)
        .product()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (file, json) in [
            (
                "pack.json",
                r#"{"format":1,"minecraft":"1.20.1","protocol":763,"loader":"forge","loader_version":""}"#,
            ),
            (
                "registries.json",
                r#"{"registries":{"block":["air","a:lamp","b:gear"],"item":["air","a:lamp"]}}"#,
            ),
            (
                "blocks.json",
                r#"{"version":"1.20.1","state_count":6,"blocks":[{"name":"air","first_id":0,"default_id":0},
                {"name":"a:lamp","first_id":1,"default_id":2,"props":[["lit",["true","false"]],["up",["true","false"]]]},
                {"name":"b:gear","first_id":5,"default_id":5}]}"#,
            ),
            (
                "state.json",
                r#"{"version":"1.20.1","state_count":6,"blocks":[{"name":"air"},{"name":"a:lamp","o":1},{"name":"b:gear"}]}"#,
            ),
        ] {
            std::fs::write(dir.path().join(file), json).unwrap();
        }
        dir
    }

    fn with_blocks(dir: &std::path::Path, blocks: &[(&str, u32)]) -> Pack {
        let names = names_by_id(blocks.iter().copied()).unwrap();
        let ids = HashMap::from([("block".to_owned(), names)]);
        Pack::load(dir).unwrap().save_server_ids(&ids).unwrap();
        Pack::load(dir).unwrap()
    }

    fn table(pack: &Pack, name: &str) -> Value {
        serde_json::from_slice(&pack.table(name).unwrap()).unwrap()
    }

    #[test]
    fn tables_follow_the_servers_ids() {
        let dir = export();
        let pack = with_blocks(dir.path(), &[("a:lamp", 3), ("air", 0), ("b:gear", 1)]);
        assert_eq!(pack.registries.id_of("block", "a:lamp"), Some(3));
        assert_eq!(pack.registries.id_of("item", "a:lamp"), Some(1));
        let blocks = table(&pack, "blocks");
        assert_eq!(blocks["blocks"][1]["name"], "b:gear");
        assert_eq!(blocks["blocks"][1]["first_id"], 1);
        assert_eq!(blocks["blocks"][2]["first_id"], 2);
        assert_eq!(blocks["blocks"][2]["default_id"], 3);
        assert_eq!(table(&pack, "state")["blocks"][2]["o"], 1);
    }

    #[test]
    fn blocks_the_server_lacks_take_no_ids() {
        let dir = export();
        let pack = with_blocks(dir.path(), &[("air", 0), ("b:gear", 1)]);
        assert_eq!(table(&pack, "blocks")["state_count"], 2);
        assert_eq!(table(&pack, "state")["state_count"], 2);
        assert_eq!(table(&pack, "state")["blocks"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn ids_naming_unknown_content_are_ignored() {
        let dir = export();
        let pack = with_blocks(dir.path(), &[("air", 0), ("c:new", 1)]);
        assert_eq!(pack.registries.id_of("block", "a:lamp"), Some(1));
        assert_eq!(table(&pack, "blocks")["state_count"], 6);
    }

    #[test]
    fn clashing_or_huge_ids_are_refused() {
        assert_eq!(names_by_id([("a", 1), ("b", 1)]), None);
        assert_eq!(names_by_id([("a", u32::MAX)]), None);
        assert_eq!(
            names_by_id([("a", 1)]),
            Some(vec![None, Some("a".to_owned())])
        );
    }
}
