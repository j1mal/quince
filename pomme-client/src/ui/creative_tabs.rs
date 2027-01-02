//! The creative inventory's tabs as the pack's own client shows them, from
//! the export's `creative_tabs.json` (docs/modded/pack-format.md): Forge puts
//! ten to a page, and the search looks in whole tooltips.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use pomme_item::{ItemStack, ItemStackData};
use pomme_registry::Registry;
use pomme_registry::builtin::ItemKind;
use serde::Deserialize;
use serde_json::Value;

use super::creative_inventory::CreativeTab;
use crate::chat_component::Component;
use crate::recipe::ItemTags;

mod jei;

/// Tabs on a page, and in each of its two rows.
const PAGE: usize = 10;
const ROW: usize = PAGE / 2;
const SEARCH: &str = "minecraft:search";
/// The tab a new screen opens on (`CreativeModeTabs.getDefaultTab`).
const DEFAULT: &str = "minecraft:building_blocks";

static TABS: LazyLock<Option<PackTabs>> = LazyLock::new(|| {
    let raw = pomme_modpack::active()?.optional_table::<Raw>("creative_tabs")?;
    let tabs = PackTabs::new(raw);
    (tabs.pages > 0).then_some(tabs)
});

/// The pack's tabs, with a pack whose export has them.
pub fn get() -> Option<&'static PackTabs> {
    TABS.as_ref()
}

/// Reads them in the background, to be there when the inventory first opens.
pub fn warm() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if pomme_modpack::active().is_none() || STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let load = || {
        let started = std::time::Instant::now();
        if let Some(tabs) = get() {
            tabs.texts();
            let (all, stacks) = (tabs.tabs.len(), tabs.stacks.len());
            tracing::info!(
                "{all} creative tabs with {stacks} stacks read in {:?}",
                started.elapsed()
            );
        }
    };
    let thread = std::thread::Builder::new().name("creative tabs".to_owned());
    if let Err(error) = thread.spawn(load) {
        tracing::warn!("The creative tabs can't be read early: {error}");
    }
}

#[derive(Deserialize)]
struct Raw {
    /// Tooltip lines, each once.
    lines: Vec<Value>,
    stacks: Vec<RawStack>,
    tabs: Vec<RawTab>,
    jei: Option<jei::Search>,
}

#[derive(Deserialize)]
struct RawStack {
    item: String,
    /// Its NBT, in hexadecimal.
    tag: Option<String>,
    lines: Vec<u32>,
}

#[derive(Deserialize)]
struct RawTab {
    id: String,
    r#type: String,
    title: Value,
    icon: Option<u32>,
    #[serde(default)]
    every_page: bool,
    #[serde(default)]
    no_title: bool,
    search_bar: Option<f32>,
    label_color: Option<u32>,
    #[serde(default)]
    place: usize,
    items: Vec<u32>,
    search: Option<Vec<u32>>,
    operator_items: Option<Vec<u32>>,
    operator_search: Option<Vec<u32>>,
}

pub struct PackTabs {
    tabs: Vec<Tab>,
    stacks: Vec<Stack>,
    /// The tooltips' lines, as components.
    lines: Vec<Value>,
    /// Those as plain lower case text, for the language of this number.
    texts: Mutex<Option<(u32, Arc<Vec<String>>)>>,
    by_item: HashMap<ItemKind, Vec<u32>>,
    pages: usize,
    /// JEI's search, in a pack that has it do the creative inventory's.
    jei: Option<jei::Search>,
}

struct Stack {
    stack: ItemStack,
    namespace: String,
    path: String,
    lines: Vec<u32>,
}

pub struct Tab {
    id: String,
    tab: CreativeTab,
    title: Value,
    pub icon: Option<ItemStackData>,
    /// Its page and place there, unless it is on them all.
    at: Option<(usize, usize)>,
    pub shows_title: bool,
    /// The width of its search box.
    pub search_bar: Option<f32>,
    pub label_color: Option<u32>,
    /// Where `CreativeModeTabs.tabs` has it, the order tooltips name tabs in.
    place: usize,
    without: Contents,
    /// With an operator's rights and the option to use them.
    operator: Option<Contents>,
}

/// Places in [`PackTabs::stacks`].
struct Contents {
    items: Vec<u32>,
    /// What a search in the tab goes through.
    search: Vec<u32>,
    /// The same, for the tooltips that name the tab.
    holds: HashSet<u32>,
}

impl Contents {
    fn new(items: Vec<u32>, search: Option<Vec<u32>>, known: &[Option<u32>]) -> Self {
        let place = |old: u32| known.get(old as usize).copied().flatten();
        let items: Vec<u32> = items.into_iter().filter_map(place).collect();
        let search = match search {
            Some(search) => search.into_iter().filter_map(place).collect::<Vec<_>>(),
            None => items.clone(),
        };
        let holds = search.iter().copied().collect();
        Self {
            items,
            search,
            holds,
        }
    }
}

impl Tab {
    fn contents(&self, operator: bool) -> &Contents {
        match &self.operator {
            Some(contents) if operator => contents,
            _ => &self.without,
        }
    }

    pub fn title(&self) -> String {
        plain(&self.title)
    }

    /// The tab's row, whether the top one, and its column there from 1.
    pub fn position(&self) -> Option<(bool, u8)> {
        let (_, slot) = self.at?;
        Some((slot < ROW, (slot % ROW) as u8 + 1))
    }

    /// `CreativeModeTab.shouldDisplay`: one of a category needs items.
    fn shown(&self, operator: bool) -> bool {
        match self.tab {
            CreativeTab::Pack(_) | CreativeTab::OpBlocks => {
                !self.contents(operator).items.is_empty()
            }
            // TODO: saved hotbars, which Pomme doesn't have.
            CreativeTab::Hotbar => false,
            _ => true,
        }
    }
}

/// A component as the text a search looks in.
fn plain(line: &Value) -> String {
    let Ok(component) = Component::from_value(line) else {
        return String::new();
    };
    let lines = super::chat::component_tooltip_lines(&component);
    let lines: Vec<String> = lines
        .iter()
        .map(|line| line.spans.iter().map(|span| span.text.as_str()).collect())
        .collect();
    lines.join("\n")
}

/// One of an item the export names, with its NBT as a file in hexadecimal.
pub fn read_stack(name: &str, tag: Option<&str>) -> Option<ItemStackData> {
    if name.is_empty() {
        return None;
    }
    let name = pomme_registry::Identifier::new(name).to_string();
    let item = crate::recipe_table::item_named(&name)?;
    match tag {
        Some(tag) => {
            let tag = crate::entity::recorded::bytes(tag)?;
            crate::net::translate::tagged_stack(item, &name, &tag)
        }
        None => Some(ItemStackData::new(item, 1)),
    }
}

impl PackTabs {
    fn new(raw: Raw) -> Self {
        let mut stacks = Vec::with_capacity(raw.stacks.len());
        let mut by_item: HashMap<ItemKind, Vec<u32>> = HashMap::new();
        // Each exported stack's place in `stacks`.
        let mut known = Vec::with_capacity(raw.stacks.len());
        let total = raw.stacks.len();
        for stack in raw.stacks {
            let Some(data) = read_stack(&stack.item, stack.tag.as_deref()) else {
                known.push(None);
                continue;
            };
            let place = stacks.len() as u32;
            known.push(Some(place));
            by_item.entry(data.kind).or_default().push(place);
            let (namespace, path) = match stack.item.split_once(':') {
                Some((namespace, path)) => (namespace.to_owned(), path.to_owned()),
                None => ("minecraft".to_owned(), stack.item),
            };
            stacks.push(Stack {
                stack: ItemStack::Present(data),
                namespace,
                path,
                lines: stack.lines,
            });
        }
        if stacks.len() < total {
            let unknown = total - stacks.len();
            tracing::warn!("{unknown} stacks of the creative tabs are of no known item");
        }
        let mut paged = 0;
        let mut tabs = Vec::with_capacity(raw.tabs.len());
        for raw in raw.tabs {
            let Ok(index) = u16::try_from(tabs.len()) else {
                break;
            };
            let tab = match raw.r#type.as_str() {
                "search" => CreativeTab::Search,
                "inventory" => CreativeTab::SurvivalInventory,
                "hotbar" => CreativeTab::Hotbar,
                _ if raw.id == "minecraft:op_blocks" => CreativeTab::OpBlocks,
                _ => CreativeTab::Pack(index),
            };
            let at = (!raw.every_page).then(|| {
                paged += 1;
                ((paged - 1) / PAGE, (paged - 1) % PAGE)
            });
            let icon = raw
                .icon
                .and_then(|icon| known.get(icon as usize).copied().flatten())
                .and_then(|icon| stacks.get(icon as usize))
                .and_then(|icon| icon.stack.as_present().cloned());
            let operator = raw
                .operator_items
                .map(|items| Contents::new(items, raw.operator_search, &known));
            tabs.push(Tab {
                id: raw.id,
                tab,
                title: raw.title,
                icon,
                at,
                shows_title: !raw.no_title,
                search_bar: raw.search_bar,
                label_color: raw.label_color,
                place: raw.place,
                without: Contents::new(raw.items, raw.search, &known),
                operator,
            });
        }
        Self {
            tabs,
            stacks,
            lines: raw.lines,
            texts: Mutex::new(None),
            by_item,
            pages: paged.div_ceil(PAGE),
            jei: raw.jei.map(|jei| jei.with_places(&known)),
        }
    }

    /// What JEI's own list shows for `query`, in its order, in a pack whose
    /// export has that.
    pub fn listed(&self, query: &str) -> Option<Vec<&ItemStackData>> {
        let found = self.jei.as_ref()?.find(&query.to_lowercase());
        let stack = |place: u32| self.stack(place)?.as_present();
        Some(found.into_iter().filter_map(stack).collect())
    }

    pub fn pages(&self) -> usize {
        self.pages
    }

    pub fn tab(&self, tab: CreativeTab) -> Option<&Tab> {
        self.tabs.iter().find(|known| known.tab == tab)
    }

    pub fn default_tab(&self) -> CreativeTab {
        self.tabs
            .iter()
            .find(|tab| tab.id == DEFAULT)
            .or(self.tabs.first())
            .map_or(CreativeTab::Search, |tab| tab.tab)
    }

    /// The first page with `tab`.
    pub fn page_of(&self, tab: CreativeTab) -> usize {
        self.tab(tab)
            .and_then(|tab| tab.at)
            .map_or(0, |(page, _)| page)
    }

    /// The tabs on show on `page`.
    pub fn shown(
        &self,
        page: usize,
        operator: bool,
    ) -> impl Iterator<Item = CreativeTab> + use<'_> {
        self.tabs
            .iter()
            .filter(move |tab| tab.at.is_none_or(|(at, _)| at == page) && tab.shown(operator))
            .map(|tab| tab.tab)
    }

    #[cfg(feature = "test-harness")]
    pub fn by_id(&self, id: &str) -> Option<CreativeTab> {
        let id = pomme_registry::Identifier::new(id).to_string();
        self.tabs.iter().find(|tab| tab.id == id).map(|tab| tab.tab)
    }

    #[cfg(feature = "test-harness")]
    pub fn id(&self, tab: CreativeTab) -> Option<&str> {
        self.tab(tab).map(|tab| tab.id.as_str())
    }

    /// All `tab` holds.
    pub fn items(&self, tab: CreativeTab, operator: bool) -> &[u32] {
        self.tab(tab)
            .map_or(&[], |tab| &tab.contents(operator).items)
    }

    pub fn stack(&self, place: u32) -> Option<&ItemStack> {
        self.stacks.get(place as usize).map(|stack| &stack.stack)
    }

    /// Where the search tab has `data`, or else the first of its item.
    pub fn search_place(&self, data: &ItemStackData) -> Option<usize> {
        let places = self.by_item.get(&data.kind)?;
        let same = |place: &&u32| {
            let stack = self.stack(**place).and_then(ItemStack::as_present);
            stack.is_some_and(|stack| stack.is_same_item_and_components(data))
        };
        let tab = self.tabs.iter().find(|tab| tab.id == SEARCH)?;
        let items = &tab.contents(false).items;
        let of = |place: &u32| items.iter().position(|item| item == place);
        let exact = places.iter().find(same).and_then(of);
        exact.or_else(|| places.iter().filter_map(of).min())
    }

    /// The titles of the tabs holding `data`, for its tooltip.
    pub fn titles_holding(&self, data: &ItemStackData, operator: bool) -> Vec<String> {
        let same = |place: &&u32| {
            let stack = self.stack(**place).and_then(ItemStack::as_present);
            stack.is_some_and(|stack| stack.is_same_item_and_components(data))
        };
        let Some(place) = self
            .by_item
            .get(&data.kind)
            .and_then(|places| places.iter().find(same))
        else {
            return Vec::new();
        };
        let mut holding: Vec<&Tab> = self
            .tabs
            .iter()
            .filter(|tab| tab.search_bar.is_none() && tab.shown(operator))
            .filter(|tab| tab.contents(operator).holds.contains(place))
            .collect();
        holding.sort_by_key(|tab| tab.place);
        holding.into_iter().map(Tab::title).collect()
    }

    fn texts(&self) -> Arc<Vec<String>> {
        let language = crate::lang::generation();
        let mut texts = self.texts.lock().unwrap_or_else(PoisonError::into_inner);
        match &*texts {
            Some((of, texts)) if *of == language => texts.clone(),
            _ => {
                let text = |line| plain(line).trim().to_lowercase();
                let new = Arc::new(self.lines.iter().map(text).collect::<Vec<_>>());
                *texts = Some((language, new.clone()));
                new
            }
        }
    }

    /// `refreshSearchResults`: what of `tab` fits `query`, in its order.
    fn find(&self, tab: CreativeTab, operator: bool, query: &str, tags: &ItemTags) -> Vec<u32> {
        let Some(contents) = self.tab(tab).map(|tab| tab.contents(operator)) else {
            return Vec::new();
        };
        if query.is_empty() {
            return contents.items.clone();
        }
        let mut found = contents.search.clone();
        if let Some(jei) = &self.jei {
            let everywhere = tab == CreativeTab::Search;
            if everywhere || self.tab(tab).is_some_and(|tab| jei.knows(&tab.id)) {
                let mut found = jei.find(query);
                found.retain(|place| everywhere || contents.holds.contains(place));
                return found;
            }
            // Its tree for a tab JEI doesn't have only looks in the text.
            let text = query.strip_prefix('#').unwrap_or(query);
            let lines = self.lines_with(text);
            found.retain(|place| self.has_line(*place, &lines));
            return found;
        }
        if let Some(tag) = query.strip_prefix('#') {
            // The namespace and the path may come from two of its tags.
            let (namespace, path) = parts(tag);
            let holders = |fits: &dyn Fn(&str, &str) -> bool| -> HashSet<u32> {
                tags.iter()
                    .filter(|(name, _)| name.split_once(':').is_some_and(|(n, p)| fits(n, p)))
                    .flat_map(|(_, items)| items.iter().copied())
                    .collect()
            };
            let by_path = holders(&|_, own| own.contains(path));
            let by_name = namespace.map(|namespace| holders(&|own, _| own.contains(namespace)));
            found.retain(|place| {
                let item = self.stack(*place).map_or(0, |stack| stack.kind().to_u32());
                by_path.contains(&item) && by_name.as_ref().is_none_or(|by| by.contains(&item))
            });
            return found;
        }
        let (namespace, text) = parts(query);
        let lines = self.lines_with(text);
        found.retain(|place| {
            let Some(stack) = self.stacks.get(*place as usize) else {
                return false;
            };
            let in_text = || self.has_line(*place, &lines);
            match namespace {
                Some(namespace) => {
                    stack.namespace.contains(namespace) && (stack.path.contains(text) || in_text())
                }
                None => in_text(),
            }
        });
        found
    }

    /// Which of the tooltips' lines have `text`.
    fn lines_with(&self, text: &str) -> Vec<bool> {
        let texts = self.texts();
        texts.iter().map(|line| line.contains(text)).collect()
    }

    fn has_line(&self, place: u32, lines: &[bool]) -> bool {
        let line = |line: &u32| lines.get(*line as usize).copied().unwrap_or(false);
        let stack = self.stacks.get(place as usize);
        stack.is_some_and(|stack| stack.lines.iter().any(line))
    }
}

/// A search's namespace, if it names one, and the rest.
fn parts(query: &str) -> (Option<&str>, &str) {
    match query.split_once(':') {
        Some((namespace, path)) => (Some(namespace.trim()), path.trim()),
        None => (None, query),
    }
}

/// The results of the search last typed.
#[derive(Default)]
pub struct Found {
    asked: Option<(CreativeTab, bool, String)>,
    pub items: Vec<u32>,
    /// The tags a search for them fits, with their items.
    tags: Vec<(String, HashSet<u32>)>,
}

impl Found {
    /// Searches anew if anything changed since.
    pub fn refresh(&mut self, tab: CreativeTab, operator: bool, query: &str, tags: &ItemTags) {
        let Some(pack) = get() else {
            return;
        };
        if let Some((of, by, text)) = &self.asked
            && (*of, *by, text.as_str()) == (tab, operator, query)
        {
            return;
        }
        self.asked = Some((tab, operator, query.to_owned()));
        let query = query.to_lowercase();
        self.items = pack.find(tab, operator, &query, tags);
        self.tags = match query.strip_prefix('#') {
            Some(tag) => fitting(tag, tags),
            None => Vec::new(),
        };
    }

    /// The tooltip's lines for the tags of `item` that were searched for.
    // The game goes through them in a hash set's order; ours is the alphabet's.
    pub fn tags_of(&self, item: ItemKind) -> impl Iterator<Item = String> + use<'_> {
        let item = item.to_u32();
        self.tags
            .iter()
            .filter(move |(_, items)| items.contains(&item))
            .map(|(name, _)| format!("#{name}"))
    }
}

/// `updateVisibleTags`.
fn fitting(query: &str, tags: &ItemTags) -> Vec<(String, HashSet<u32>)> {
    let (namespace, path) = parts(query);
    let mut fitting: Vec<(String, HashSet<u32>)> = tags
        .iter()
        .filter(|(name, _)| {
            name.split_once(':').is_some_and(|(own, own_path)| {
                own_path.contains(path) && namespace.is_none_or(|n| own.contains(n))
            })
        })
        .map(|(name, items)| (name.to_owned(), items.clone()))
        .collect();
    fitting.sort_by(|a, b| a.0.cmp(&b.0));
    fitting
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs() -> PackTabs {
        let raw = r##"{
            "lines": [
                {"text": "Stone"}, {"text": "Oak Planks"}, {"text": "Hard as Stone"},
                {"text": "Command Block"}, {"text": "Bad"}
            ],
            "stacks": [
                {"item": "stone", "lines": [0]},
                {"item": "oak_planks", "lines": [1, 2]},
                {"item": "command_block", "lines": [3]},
                {"item": "gone:thing", "lines": [4]}
            ],
            "tabs": [
                {"id": "a:one", "type": "category", "title": {"text": "One"}, "icon": 0, "place": 5,
                 "items": [1, 3, 0]},
                {"id": "a:empty", "type": "category", "title": {"text": "Empty"}, "items": []},
                {"id": "a:two", "type": "category", "title": {"text": "Two"}, "place": 2, "items": [0],
                 "search_bar": 89, "search": [0, 1]},
                {"id": "a:three", "type": "category", "title": {"text": "Three"}, "place": 2, "items": [0]},
                {"id": "minecraft:search", "type": "search", "title": {"text": "Search"},
                 "every_page": true, "search_bar": 89, "items": [1, 0], "operator_items": [1, 0, 2]},
                {"id": "minecraft:op_blocks", "type": "category", "title": {"text": "Op"},
                 "every_page": true, "items": [], "operator_items": [2]}
            ]
        }"##;
        PackTabs::new(serde_json::from_str(raw).unwrap())
    }

    fn found(tabs: &PackTabs, operator: bool, query: &str) -> Vec<ItemKind> {
        let tags = ItemTags::from_entries([
            (
                "minecraft:planks".into(),
                vec![ItemKind::OakPlanks.to_u32()],
            ),
            ("forge:stone".into(), vec![ItemKind::Stone.to_u32()]),
        ]);
        tabs.find(CreativeTab::Search, operator, query, &tags)
            .into_iter()
            .map(|place| tabs.stack(place).unwrap().kind())
            .collect()
    }

    #[test]
    fn a_page_shows_its_tabs_that_hold_something_and_the_ones_on_every_page() {
        let tabs = tabs();
        assert_eq!(tabs.pages(), 1);
        let shown = |operator| tabs.shown(0, operator).collect::<Vec<_>>();
        let [one, two, three] = [0, 2, 3].map(CreativeTab::Pack);
        let (search, operator) = (CreativeTab::Search, CreativeTab::OpBlocks);
        assert!(shown(false) == [one, two, three, search]);
        assert!(shown(true) == [one, two, three, search, operator]);
        // The empty tab keeps its place.
        assert_eq!(tabs.tab(two).unwrap().position(), Some((true, 3)));
        assert_eq!(tabs.tab(CreativeTab::Search).unwrap().position(), None);
    }

    #[test]
    fn a_stack_of_no_known_item_is_left_out() {
        let tabs = tabs();
        assert_eq!(tabs.items(CreativeTab::Pack(0), false), [1, 0]);
    }

    #[test]
    fn a_search_looks_in_the_tooltips_and_by_mod_in_the_names_too() {
        let tabs = tabs();
        let both = [ItemKind::OakPlanks, ItemKind::Stone];
        assert_eq!(found(&tabs, false, "stone"), both);
        assert_eq!(found(&tabs, false, "oak_planks"), []);
        assert_eq!(found(&tabs, false, "craft: oak_pl"), [ItemKind::OakPlanks]);
        assert_eq!(found(&tabs, false, "chipped:"), []);
        assert_eq!(found(&tabs, false, "block"), []);
        assert_eq!(found(&tabs, true, "block"), [ItemKind::CommandBlock]);
    }

    #[test]
    fn a_tabs_own_search_goes_through_what_it_hides_too() {
        let tabs = tabs();
        let two = CreativeTab::Pack(2);
        let found = |query| tabs.find(two, false, query, &ItemTags::default());
        assert_eq!(found(""), [0]);
        assert_eq!(found("stone"), [0, 1]);
    }

    #[test]
    fn a_search_for_a_tag_finds_what_has_it() {
        let tabs = tabs();
        assert_eq!(found(&tabs, false, "#plan"), [ItemKind::OakPlanks]);
        assert_eq!(found(&tabs, false, "#forge:"), [ItemKind::Stone]);
        assert_eq!(found(&tabs, false, "#forge:planks"), []);
    }

    #[test]
    fn a_tooltip_names_the_tabs_in_the_registrys_order() {
        let tabs = tabs();
        let stone = ItemStackData::new(ItemKind::Stone, 7);
        assert_eq!(tabs.titles_holding(&stone, false), ["Three", "One"]);
        let block = ItemStackData::new(ItemKind::CommandBlock, 1);
        assert_eq!(tabs.titles_holding(&block, false), [""; 0]);
        assert_eq!(tabs.titles_holding(&block, true), ["Op"]);
    }
}
