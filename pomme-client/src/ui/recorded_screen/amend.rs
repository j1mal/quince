//! What a recording can't know by itself of a screen, from `recorded_screens`
//! in the mods' data files.

use std::collections::HashMap;
use std::sync::LazyLock;

use super::{Row, RowBar};
use crate::compat::FILES;
use crate::ui::common;
use crate::ui::text::TextSpan;
use crate::world::waypoints::java_string_hash;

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
    /// Names of things, by the height they are written at: a recording has
    /// some other thing's.
    #[serde(default)]
    names: Vec<Name>,
    /// Its other looks only have its bars half way, and are left out.
    #[serde(default)]
    one_look: bool,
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

/// A name that ends at a place, written in its own way.
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Name {
    y: f32,
    fact: String,
    /// Where it ends.
    pub right: f32,
    /// It is shown up to the last of these.
    before_last: Option<char>,
    font: Option<String>,
    /// One of these by the shown name's hash.
    #[serde(default)]
    colors_by_hash: Vec<u32>,
}

impl Name {
    pub fn span(&self, name: &str, color: [f32; 4]) -> TextSpan {
        let end = self.before_last.and_then(|mark| name.rfind(mark));
        let name = &name[..end.unwrap_or(name.len())];
        let hash = java_string_hash(name).wrapping_abs();
        let color = hash
            .checked_rem(self.colors_by_hash.len() as i32)
            .and_then(|at| self.colors_by_hash.get(usize::try_from(at).ok()?))
            .map_or(color, |color| common::rgb(*color));
        let mut span = TextSpan::new(name.to_owned(), color);
        span.font.clone_from(&self.font);
        span
    }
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
        if self.one_look {
            row.looks.clear();
            row.when.clear();
        }
        row.bars.extend(self.bars.iter().cloned());
        for text in &mut row.texts {
            let name = self.names.iter().find(|name| name.y == text.y);
            if let Some(name) = name.filter(|_| text.text != row.title) {
                text.fact = Some(name.fact.clone());
                text.name = Some(name.clone());
            }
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
    fn a_warp_plate_has_its_own_name() {
        let file = FILES.iter().find(|(id, _)| *id == "waystones").unwrap();
        let file: File = serde_json::from_str(file.1).unwrap();
        let mut row: Row = serde_json::from_str(
            r#"{"width":176,"height":196,"title":"Warp Plate","images":[],
              "looks":[{}],"when":{"filled":"false"},
              "texts":[{"text":"Warp Plate","x":8,"y":6,"color":0},{"text":"Azakarcd","x":127,"y":5,"color":-1}]}"#,
        )
        .unwrap();
        file.recorded_screens["waystones:warp_plate"].apply(&mut row);
        assert!(row.looks.is_empty() && row.when.is_empty());
        assert!(row.texts[0].name.is_none());
        let name = row.texts[1].name.as_ref().unwrap();
        let white = [1.0; 4];
        let span = name.span("abc 12", white);
        // "abc" has the hash 96354, and 96354 % 15 is 9: blue.
        assert_eq!((&*span.text, span.color), ("abc", common::rgb(0x55_55FF)));
        assert_eq!(span.font.as_deref(), Some("minecraft:alt"));
        assert_eq!(name.span("", white).text, "");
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
