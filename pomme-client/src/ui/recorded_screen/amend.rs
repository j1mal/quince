//! What a recording can't know by itself of a screen, from `recorded_screens`
//! in the mods' data files.

use std::collections::HashMap;
use std::sync::LazyLock;

use super::{Row, RowBar};
use crate::compat::FILES;

#[derive(serde::Deserialize)]
struct File {
    #[serde(default)]
    recorded_screens: HashMap<String, Amended>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Amended {
    /// Where the block keeps the items of its ghosts, `tag.path`.
    ghosts: Option<String>,
    /// How many ghosts come before those.
    #[serde(default)]
    ghosts_from: usize,
    /// By what the recording says there.
    #[serde(default)]
    texts: HashMap<String, Live>,
    /// Bars to add, written as in a recording.
    #[serde(default)]
    bars: Vec<RowBar>,
}

/// A text that follows the menu.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Live {
    fact: String,
    /// The value goes where `{}` is.
    says: String,
    /// Its right end stays in place, not its left.
    #[serde(default)]
    right: bool,
}

/// Adds what is known of the menu type `name` to its recording.
pub(super) fn amend(name: &str, row: &mut Row) {
    static ALL: LazyLock<HashMap<String, Amended>> = LazyLock::new(|| {
        let files = FILES.iter();
        let files = files.filter_map(|(_, json)| serde_json::from_str::<File>(json).ok());
        files.flat_map(|file| file.recorded_screens).collect()
    });
    if let Some(amended) = ALL.get(name) {
        amended.apply(row);
    }
}

impl Amended {
    fn apply(&self, row: &mut Row) {
        if self.ghosts.is_some() {
            row.ghosts.clone_from(&self.ghosts);
            row.ghosts_from = self.ghosts_from;
        }
        row.bars.extend(self.bars.iter().cloned());
        for text in &mut row.texts {
            if let Some(live) = self.texts.get(&text.text) {
                text.fact = Some(live.fact.clone());
                text.says = Some(live.says.clone());
                text.right = live.right;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_can_be_read() {
        for (name, json) in FILES {
            assert!(serde_json::from_str::<File>(json).is_ok(), "{name}");
        }
    }

    #[test]
    fn a_recording_gets_what_its_mods_file_says() {
        let mut row: Row = serde_json::from_str(
            r#"{"width":10,"height":10,"images":[],
              "texts":[{"text":"0/64","x":1,"y":1,"color":0},{"text":"Crate","x":1,"y":9,"color":0}]}"#,
        )
        .unwrap();
        let amended: Amended = serde_json::from_str(
            r#"{"ghosts":"tag.a.Items","ghosts_from":1,
              "texts":{"0/64":{"fact":"number.0","says":"{}/64","right":true}},
              "bars":[{"texture":"a:b","value":0,"max":1,"full":[1,1,2,2,0,0,1,1]}]}"#,
        )
        .unwrap();
        amended.apply(&mut row);
        assert_eq!(row.ghosts.as_deref(), Some("tag.a.Items"));
        assert_eq!(row.ghosts_from, 1);
        assert_eq!(row.bars.len(), 1);
        assert_eq!(row.texts[0].said("32").as_ref(), "32/64");
        assert!(row.texts[0].right && row.texts[1].fact.is_none());
    }
}
