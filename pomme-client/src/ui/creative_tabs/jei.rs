//! JEI's search, which ModernFix puts in place of the creative inventory's:
//! words in any order, each anywhere in a name or tooltip, `@mod`, `-not`,
//! `"as one"` and `either | or`. The export has the texts JEI looks in.

use std::collections::HashSet;

use serde::Deserialize;

#[derive(Deserialize)]
pub struct Search {
    /// What a search for a tag starts with in place of `#`.
    #[serde(default)]
    tag_prefix: String,
    /// The kinds of text, in the order [`Self::strings`] has them.
    prefixes: Vec<Prefix>,
    /// The tabs with a search bar of their own that JEI knows.
    tabs: HashSet<String>,
    /// Every text once, in lower case.
    words: Vec<String>,
    /// The stacks' places, in the order results have.
    stacks: Vec<u32>,
    /// For each of those, by kind, its texts' places in [`Self::words`].
    strings: Vec<Vec<Vec<u32>>>,
}

#[derive(Deserialize)]
struct Prefix {
    prefix: String,
    /// Whether only a word with the prefix looks there.
    needed: bool,
}

/// A word of a search, and the kind of text it looks in, if one only.
struct Word {
    text: String,
    kind: Option<usize>,
    not: bool,
}

impl Search {
    /// With the stacks' places moved to those in `known`, less the unknown.
    pub fn with_places(mut self, known: &[Option<u32>]) -> Self {
        let rows = self.stacks.into_iter().zip(self.strings);
        (self.stacks, self.strings) = rows
            .filter_map(|(old, strings)| Some((known.get(old as usize).copied()??, strings)))
            .unzip();
        self
    }

    pub fn knows(&self, tab: &str) -> bool {
        self.tabs.contains(tab)
    }

    /// The places of what `query` finds.
    pub fn find(&self, query: &str) -> Vec<u32> {
        let query = match query.strip_prefix('#') {
            Some(tag) => format!("{}{tag}", self.tag_prefix),
            None => query.to_owned(),
        };
        let mut groups = self.words_of(&query);
        groups.retain(|group| !group.is_empty());
        if groups.is_empty() {
            return self.stacks.clone();
        }
        let groups: Vec<Vec<(Word, Vec<bool>)>> = groups
            .into_iter()
            .map(|group| {
                let hits = |word: Word| {
                    let hits = self.words.iter().map(|text| text.contains(&word.text));
                    let hits = hits.collect();
                    (word, hits)
                };
                group.into_iter().map(hits).collect()
            })
            .collect();
        let fits = |strings: &[Vec<u32>]| {
            let has = |(word, hits): &(Word, Vec<bool>)| {
                let hit = |text: &u32| hits.get(*text as usize).copied().unwrap_or(false);
                let found = strings
                    .iter()
                    .zip(&self.prefixes)
                    .enumerate()
                    .filter(|(at, (_, prefix))| {
                        word.kind.map_or(!prefix.needed, |kind| kind == *at)
                    })
                    .any(|(_, (texts, _))| texts.iter().any(hit));
                found != word.not
            };
            groups.iter().any(|group| group.iter().all(has))
        };
        let rows = self.stacks.iter().zip(&self.strings);
        rows.filter(|(_, strings)| fits(strings))
            .map(|(place, _)| *place)
            .collect()
    }

    /// The query's words, in groups of which one has to fit (JEI's
    /// `SearchTokenizer`).
    fn words_of(&self, query: &str) -> Vec<Vec<Word>> {
        let mut groups = vec![Vec::new()];
        let mut text = String::new();
        let (mut quoted, mut escaped, mut not) = (false, false, false);
        let mut end = |text: &mut String, not: &mut bool, groups: &mut Vec<Vec<Word>>| {
            let word = self.word(std::mem::take(text).trim(), std::mem::take(not));
            if let (Some(word), Some(group)) = (word, groups.last_mut()) {
                group.push(word);
            }
        };
        for c in query.chars() {
            match c {
                _ if escaped => {
                    text.push(c);
                    escaped = false;
                }
                '\\' => escaped = true,
                '"' if quoted => {
                    end(&mut text, &mut not, &mut groups);
                    quoted = false;
                }
                // One in the middle of a word only ends it.
                '"' if !text.is_empty() && !is_prefix(&text) => {
                    end(&mut text, &mut not, &mut groups);
                }
                '"' => quoted = true,
                _ if quoted => text.push(c),
                _ if c.is_whitespace() => end(&mut text, &mut not, &mut groups),
                '|' => {
                    end(&mut text, &mut not, &mut groups);
                    groups.push(Vec::new());
                }
                '-' if text.is_empty() => not = true,
                _ => text.push(c),
            }
        }
        end(&mut text, &mut not, &mut groups);
        groups
    }

    fn word(&self, text: &str, not: bool) -> Option<Word> {
        let first = text.chars().next()?;
        let is_first = |prefix: &Prefix| prefix.prefix.chars().eq([first]);
        let kind = self.prefixes.iter().position(is_first);
        let text = match kind {
            Some(_) => &text[first.len_utf8()..],
            None => text,
        };
        (!text.is_empty()).then(|| Word {
            text: text.to_owned(),
            kind,
            not,
        })
    }
}

fn is_prefix(text: &str) -> bool {
    let mut chars = text.chars();
    let first = chars.next().filter(|_| chars.next().is_none());
    first.is_some_and(|c| !c.is_alphanumeric() && c != '-' && c != '|')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search() -> Search {
        let search: Search = serde_json::from_str(
            r##"{
                "tag_prefix": "$",
                "prefixes": [{"prefix": "", "needed": false}, {"prefix": "@", "needed": true},
                             {"prefix": "#", "needed": true}, {"prefix": "$", "needed": false}],
                "tabs": ["a:one"],
                "words": ["steeleaf sword", "black steel sword", "oak planks", "twilight forest",
                          "cataclysm", "minecraft", "minecraft:planks", "grows on planks"],
                "stacks": [3, 0, 2, 1],
                "strings": [[[0], [3], [], [7]], [[1], [4], [], []], [[2], [5], [6], []], [[0], [3], [], []]]
            }"##,
        )
        .unwrap();
        search.with_places(&[Some(10), None, Some(12), Some(13)])
    }

    #[test]
    fn words_match_in_any_order_and_results_keep_jeis() {
        let search = search();
        assert_eq!(search.find("sword steel"), [13, 10]);
        assert_eq!(search.find("steel sword -black"), [13]);
        assert_eq!(search.find("\"steel sword\""), [10]);
        assert_eq!(search.find("black | oak"), [10, 12]);
        assert_eq!(search.find("  "), [13, 10, 12]);
        assert_eq!(search.find("-sword"), [12]);
    }

    #[test]
    fn a_prefix_picks_where_to_look() {
        let search = search();
        assert_eq!(search.find("cataclysm"), [0u32; 0]);
        assert_eq!(search.find("@cataclysm"), [10]);
        assert_eq!(search.find("@twilight steel"), [13]);
        assert_eq!(search.find("planks"), [13, 12]);
        // The creative inventory's own # ends up in the tooltips.
        assert_eq!(search.find("#planks"), [13]);
        assert_eq!(search.find("oak #planks"), [12]);
        // A lone prefix is no word.
        assert_eq!(search.find("oak @"), [12]);
    }

    #[test]
    fn odd_quotes_and_escapes_are_read_as_jei_does() {
        let search = search();
        assert_eq!(search.find("black\"steel"), [10]);
        assert_eq!(search.find("@\"twilight forest\""), [13]);
        assert_eq!(search.find("\\@cataclysm"), [10]);
        assert_eq!(search.find("\"steel sword"), [10]);
    }
}
