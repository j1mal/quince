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
    /// The facts that say how it is sorted, whether the other way round, and
    /// whether the search has the keys from the start.
    sort: Vec<String>,
    sorts: Vec<Sort>,
    reversed: Vec<String>,
    focus: Vec<String>,
    menus: HashMap<String, Layout>,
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
        let stack = old_items::read_tag(&mut data)?;
        let at = data.position() as usize;
        let many = data.get_ref().get(at..at + 4)?.try_into().ok()?;
        data.set_position(at as u64 + 4);
        let many = i32::from_be_bytes(many);
        // One this game has no item for can't be shown.
        if let ItemStack::Present(mut one) = stack
            && many > 0
        {
            one.count = 1;
            list.push((ItemStack::Present(one), many));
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

    /// Whether the look whose facts `fact` looks up has the keys go to the
    /// search as it opens.
    pub fn focused(kind: &Kind, fact: &dyn Fn(&str) -> Option<String>) -> bool {
        let value = kind.focus.iter().find_map(|name| fact(name));
        value.is_some_and(|value| value != "0" && !value.is_empty())
    }

    /// Brings what is shown up to date.
    pub fn arrange(
        &mut self,
        kind: &Kind,
        layout: &Layout,
        fact: &dyn Fn(&str) -> Option<String>,
        words: &Words,
    ) {
        let value = |names: &[String]| {
            let value = names.iter().find_map(|name| fact(name));
            value.and_then(|value| value.parse::<usize>().ok())
        };
        let sort = value(&kind.sort).and_then(|at| kind.sorts.get(at));
        let sort = sort.copied().unwrap_or_default();
        let reversed = value(&kind.reversed).unwrap_or(0) != 0;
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
            old_items::write_tag(&ItemStack::new(kind, 64), &mut data);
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
    fn big_counts_are_shortened() {
        assert_eq!(
            [999, 1000, 1500, 64_000_000].map(short_count),
            ["999", "1K", "2K", "64M"]
        );
    }
}
