//! A list of stacks the server sends on a mod's channel, to take from and put
//! into, as a storage network's. Where it is on the screen and how its
//! messages go comes from the mod's file in `modded/compat`.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::LazyLock;

use pomme_item::ItemStack;
use pomme_protocol::codec::Reader;

use super::press::Message;
use crate::net::{NetworkEvent, old_items};
use crate::recipe::ItemTags;
use crate::ui::common::item_display_name;
use crate::ui::text_edit::TextFieldState;

/// The most kinds of stack a list has.
const MAX_KINDS: usize = 1 << 16;
const MAX_CHANNEL: usize = 256;
const MAX_SEARCH: usize = 30;

/// The section `item_list` of a mod's file.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kind {
    channel: String,
    /// The number of the message with the list: how many stacks, a number not
    /// used here, and each stack as a tag and how many there are.
    list: u8,
    /// What asks for the list, takes a stack from it and puts the cursor's in.
    pub ask: Vec<Message>,
    pub take: Vec<Message>,
    pub put: Vec<Message>,
    /// What the setting `sort` counts through. `reversed` has it the other way
    /// round, and with `focus` the search has the keys from the start.
    sorts: Vec<Sort>,
    pub settings: Vec<Setting>,
    /// What tells the server of the settings of a block, and of an item in
    /// hand.
    pub set: Vec<Message>,
    pub set_held: Vec<Message>,
    menus: HashMap<String, Layout>,
}

/// A button that counts through some numbers, each with its own picture.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub name: String,
    /// Where a block, and an item in hand, keep it: facts.
    block: String,
    held: String,
    pub size: [f32; 2],
    /// The image all its pictures are in, 256 pixels wide and high.
    pub texture: String,
    pub faces: Vec<Face>,
    /// What it is where nothing is kept.
    #[serde(default)]
    default: i32,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Face {
    pub at: [f32; 2],
    /// A translation key.
    pub tip: String,
}

impl Setting {
    /// What of its image the picture `face` is.
    pub fn uv(&self, face: &Face) -> [f32; 4] {
        let ([x, y], [w, h]) = (face.at, self.size);
        [x, y, x + w, y + h].map(|edge| edge / 256.0)
    }

    pub fn fact(&self, held: bool) -> &str {
        if held { &self.held } else { &self.block }
    }
}

#[derive(serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Sort {
    Amount,
    #[default]
    Name,
    Mod,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub at: [f32; 2],
    pub columns: usize,
    pub rows: usize,
    pub search: [f32; 4],
    /// Where a click puts the cursor's stack in.
    pub put: [f32; 4],
    /// Where the settings' buttons are, in their order.
    pub settings: Vec<[f32; 2]>,
    /// Its settings are those of the item in hand.
    #[serde(default)]
    pub held: bool,
    /// A button that empties the crafting grid.
    pub clear: Option<Clear>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clear {
    pub rect: [f32; 4],
    /// A translation key.
    pub tip: String,
    pub send: Vec<Message>,
}

static KINDS: LazyLock<Vec<Kind>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        item_list: Option<Kind>,
    }
    let files = crate::compat::FILES.iter();
    let read = |(name, json): &(&str, &str)| {
        let file = serde_json::from_str::<File>(json);
        file.inspect_err(|error| tracing::warn!("{name}'s item list: {error}"))
            .ok()?
            .item_list
    };
    files.filter_map(read).collect()
});

/// The list in the menu type `name`.
pub fn of_menu(name: &str) -> Option<(&'static Kind, &'static Layout)> {
    pomme_modpack::active()?;
    let fits = |layout: &Layout| (1..=64).contains(&layout.columns) && layout.rows <= 64;
    KINDS.iter().find_map(|kind| {
        let layout = kind.menus.get(name).filter(|layout| fits(layout))?;
        Some((kind, layout))
    })
}

/// The event for a `custom_payload`, if it carries such a list.
pub fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    pomme_modpack::active()?;
    let mut data = Reader::new(payload);
    let channel = data.utf(MAX_CHANNEL).ok()?;
    let number = data.u8().ok()?;
    let mut kinds = KINDS.iter();
    kinds.find(|kind| kind.channel == channel && kind.list == number)?;
    // The channel's name is short, so its length takes one byte.
    let list = payload.get(channel.len() + 2..).and_then(read_list);
    Some(match list {
        Some(list) => Ok(NetworkEvent::ItemList(list)),
        None => Err("a list of items that can't be read".to_owned()),
    })
}

fn read_list(data: &[u8]) -> Option<Vec<(ItemStack, i32)>> {
    let count = i32::from_be_bytes(data.get(..4)?.try_into().ok()?);
    let count = usize::try_from(count).ok().filter(|&n| n <= MAX_KINDS)?;
    let mut data = Cursor::new(data.get(8..)?);
    let mut list = Vec::new();
    for _ in 0..count {
        let stack = old_items::read_one(&mut data)?;
        let at = data.position() as usize;
        let many = data.get_ref().get(at..at + 4)?.try_into().ok()?;
        data.set_position(at as u64 + 4);
        let many = i32::from_be_bytes(many);
        // One this game has no item for can't be shown.
        if !stack.is_empty() && many > 0 {
            list.push((stack, many));
        }
    }
    Some(list)
}

pub struct State {
    all: Vec<(ItemStack, i32)>,
    /// Those the search finds, in order: places in `all`.
    shown: Vec<usize>,
    /// What `shown` was made for.
    made_for: Option<(Sort, bool, String)>,
    pub search: TextFieldState,
    pub typing: bool,
    pub row: usize,
    pub asked: bool,
    /// The settings, by name.
    pub settings: HashMap<String, i32>,
    /// The facts they were last read from.
    told: Vec<String>,
    /// Facts a press here changed, to be kept with the block: the server
    /// tells nobody.
    pub changed: Vec<(String, i32)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            all: Vec::new(),
            shown: Vec::new(),
            made_for: None,
            search: TextFieldState::new(MAX_SEARCH),
            typing: false,
            row: 0,
            asked: false,
            settings: HashMap::new(),
            told: Vec::new(),
            changed: Vec::new(),
        }
    }
}

/// What a search looks through besides names.
pub struct Words<'a> {
    pub tags: &'a ItemTags,
    pub tooltip: &'a dyn Fn(&ItemStack) -> String,
}

impl State {
    pub fn hear(&mut self, list: Vec<(ItemStack, i32)>) {
        self.all = list;
        self.made_for = None;
    }

    /// Takes the settings from `value`, which looks a fact up, when it says
    /// something new.
    pub fn hear_settings(&mut self, kind: &Kind, held: bool, value: impl Fn(&str) -> String) {
        let told: Vec<String> = kind.settings.iter().map(|s| value(s.fact(held))).collect();
        if self.told != told {
            for (setting, value) in kind.settings.iter().zip(&told) {
                let last = i32::try_from(setting.faces.len()).unwrap_or(1) - 1;
                let value = value
                    .parse()
                    .unwrap_or(setting.default)
                    .clamp(0, last.max(0));
                self.settings.insert(setting.name.clone(), value);
            }
            self.told = told;
        }
    }

    pub fn setting(&self, name: &str) -> usize {
        let value = self.settings.get(name).copied().unwrap_or(0);
        usize::try_from(value).unwrap_or(0)
    }

    /// The button of `setting` was pressed.
    pub fn turn(&mut self, setting: &Setting, held: bool) {
        let next = (self.setting(&setting.name) + 1) % setting.faces.len().max(1);
        let next = i32::try_from(next).unwrap_or(0);
        self.settings.insert(setting.name.clone(), next);
        if !held {
            self.changed.push((setting.block.clone(), next));
        }
    }

    /// Brings what is shown up to date.
    pub fn arrange(&mut self, kind: &Kind, layout: &Layout, words: &Words) {
        let sort = kind.sorts.get(self.setting("sort"));
        let sort = sort.copied().unwrap_or_default();
        let reversed = self.setting("reversed") != 0;
        let now = (sort, reversed, self.search.value().to_lowercase());
        if self.made_for.as_ref() != Some(&now) {
            self.shown = arranged(&self.all, sort, reversed, &now.2, words);
            self.made_for = Some(now);
        }
        let rows = self.shown.len().div_ceil(layout.columns);
        self.row = self.row.min(rows.saturating_sub(layout.rows));
    }

    /// The stacks in the window, from its first place on.
    pub fn window(&self, layout: &Layout) -> impl Iterator<Item = &(ItemStack, i32)> {
        let from = self.row * layout.columns;
        let shown = self.shown.iter().skip(from);
        let shown = shown.take(layout.columns * layout.rows);
        shown.filter_map(|&at| self.all.get(at))
    }
}

fn arranged(
    all: &[(ItemStack, i32)],
    sort: Sort,
    reversed: bool,
    query: &str,
    words: &Words,
) -> Vec<usize> {
    let kind = |at: usize| all[at].0.as_present().map(|data| data.kind);
    let owner = |at: usize| {
        let name = kind(at).map(|kind| kind.to_string()).unwrap_or_default();
        let owner = name.split_once(':').map(|(owner, _)| owner.to_owned());
        owner.unwrap_or_else(|| "minecraft".to_owned())
    };
    let names: Vec<String> = all
        .iter()
        .map(|(stack, _)| {
            let name = stack.as_present().map(item_display_name);
            name.unwrap_or_default().to_lowercase()
        })
        .collect();
    let finds = |&at: &usize| match query.split_at_checked(1) {
        None => true,
        Some(("@", rest)) => owner(at).contains(rest),
        Some(("#", rest)) => (words.tooltip)(&all[at].0).to_lowercase().contains(rest),
        Some(("$", rest)) => {
            kind(at).is_some_and(|kind| words.tags.names_of(kind).any(|name| name.contains(rest)))
        }
        _ => names[at].contains(query),
    };
    let mut shown: Vec<usize> = (0..all.len()).filter(finds).collect();
    shown.sort_by(|&a, &b| {
        let order = match sort {
            Sort::Amount => all[b].1.cmp(&all[a].1),
            Sort::Name => names[a].cmp(&names[b]),
            Sort::Mod => owner(a).cmp(&owner(b)),
        };
        if reversed { order.reverse() } else { order }
    });
    shown
}

/// `12K` for so many.
pub fn short_count(count: i32) -> String {
    let count = f64::from(count);
    let (unit, size) = match count {
        _ if count < 1e3 => return format!("{count}"),
        _ if count < 1e6 => ("K", 1e3),
        _ if count < 1e9 => ("M", 1e6),
        _ => ("B", 1e9),
    };
    format!("{}{unit}", (count / size).round())
}

#[cfg(test)]
mod tests {
    use pomme_registry::builtin::ItemKind;

    use super::*;

    #[test]
    fn a_list_is_read_searched_and_sorted() {
        let mut data = vec![0, 0, 0, 2, 0, 0, 0, 0];
        for (kind, count) in [(ItemKind::Stone, 1500), (ItemKind::Apple, 3)] {
            // The mod writes the low byte of the whole count: here less than 0.
            old_items::write_tag(&ItemStack::new(kind, 128), &mut data);
            data.extend(i32::to_be_bytes(count));
        }
        let list = read_list(&data).unwrap();
        assert_eq!(list[0], (ItemStack::new(ItemKind::Stone, 1), 1500));
        assert!(read_list(&data[..data.len() - 1]).is_none());
        assert!(read_list(&[0x7F, 0, 0, 0, 0, 0, 0, 0]).is_none());

        let tags = ItemTags::from_entries([("c:fruit".to_owned(), vec![list_id(&list[1].0)])]);
        let words = Words {
            tags: &tags,
            tooltip: &|_| String::new(),
        };
        let find = |sort, reversed, query| arranged(&list, sort, reversed, query, &words);
        assert_eq!(find(Sort::Amount, false, ""), [0, 1]);
        assert_eq!(find(Sort::Amount, true, ""), [1, 0]);
        assert_eq!(find(Sort::Name, false, "$fruit"), [1]);
        assert_eq!(find(Sort::Name, false, "@nothing"), [0; 0]);
        assert_eq!(find(Sort::Mod, false, "@mine"), [0, 1]);
    }

    fn list_id(stack: &ItemStack) -> u32 {
        use pomme_registry::Registry;
        stack.as_present().unwrap().kind.to_u32()
    }

    #[test]
    fn settings_count_through_their_pictures() {
        let (kind, layout) = KINDS
            .iter()
            .find_map(|kind| Some((kind, kind.menus.get("storagenetwork:request")?)))
            .unwrap();
        for layout in kind.menus.values() {
            assert_eq!(layout.settings.len(), kind.settings.len());
        }
        let mut state = State::default();
        let block = |sort: &str| {
            let sort = sort.to_owned();
            move |fact: &str| match fact {
                "tag.storagenetworksort" => sort.clone(),
                _ => String::new(),
            }
        };
        state.hear_settings(kind, layout.held, block("2"));
        assert_eq!(state.setting("sort"), 2);
        let sort = kind.settings.iter().find(|s| s.name == "sort").unwrap();
        state.turn(sort, false);
        // What was heard before doesn't undo it.
        state.hear_settings(kind, false, block("2"));
        assert_eq!(state.setting("sort"), 0);
        assert_eq!(state.changed, [("tag.storagenetworksort".to_owned(), 0)]);
        state.hear_settings(kind, false, block("99"));
        assert_eq!(state.setting("sort"), 2);
    }

    #[test]
    fn big_counts_are_shortened() {
        assert_eq!(
            [999, 1000, 1500, 64_000_000].map(short_count),
            ["999", "1K", "2K", "64M"]
        );
    }
}
