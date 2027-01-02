//! Every recipe the pack's recipe viewer (JEI) knows, as the client export
//! recorded them (`recipes.json`, docs/modded/pack-format.md).

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use pomme_item::ItemStackData;
use pomme_registry::Registry;
use pomme_registry::builtin::ItemKind;
use serde::Deserialize;

mod capped;
mod drawn;

pub use capped::learn_tags;
pub use drawn::{Drawing, Icon, Picture, textures};

static TABLE: OnceLock<RecipeTable> = OnceLock::new();
static LOADING: OnceLock<()> = OnceLock::new();

/// Items 1.20.1 names otherwise.
const RENAMED: [(&str, &str); 3] = [
    ("minecraft:grass", "minecraft:short_grass"),
    ("minecraft:scute", "minecraft:turtle_scute"),
    ("minecraft:chain", "minecraft:iron_chain"),
];

/// The table, once it's read; the first call starts that in the background.
pub fn get() -> Option<&'static RecipeTable> {
    LOADING.get_or_init(|| {
        let Some(pack) = pomme_modpack::active() else {
            return;
        };
        let load = || {
            let started = std::time::Instant::now();
            let raw = pack.optional_table::<Raw>("recipes").unwrap_or_default();
            let items = pack
                .optional_table::<BTreeMap<String, serde::de::IgnoredAny>>("items")
                .unwrap_or_default();
            let table = RecipeTable::new(raw, items.keys().map(String::as_str));
            tracing::info!(
                "{} recipes and {} items read in {:?}",
                table.places.len(),
                table.items.len(),
                started.elapsed()
            );
            let _ = TABLE.set(table);
            crate::ui::recipe_viewer::prepare();
        };
        let thread = std::thread::Builder::new().name("recipes".to_owned());
        if let Err(error) = thread.spawn(load) {
            tracing::warn!("The recipes can't be read: {error}");
        }
    });
    TABLE.get()
}

pub struct RecipeTable {
    pub categories: Vec<Category>,
    ingredients: Vec<Vec<Ingredient>>,
    /// The lists of `ingredients` the export cut short.
    capped: Vec<u32>,
    drawings: Vec<Drawing>,
    /// Each recipe's category and place in it.
    places: Vec<(u32, u32)>,
    /// The places of those with a name.
    names: HashMap<String, u32>,
    /// What the pack says of its recipe books; empty if nothing.
    book: HashMap<String, (u32, Option<u32>)>,
    /// The recipes an item comes out of and goes into, places in `places`.
    made_by: HashMap<ItemKind, Vec<u32>>,
    used_by: HashMap<ItemKind, Vec<u32>>,
    /// Every item the pack has, with its name for searching.
    pub items: Vec<Item>,
}

pub struct Item {
    pub stack: ItemStackData,
    /// `mod:path name`, in lower case.
    words: String,
}

pub struct Category {
    pub id: String,
    pub title: String,
    pub width: f32,
    pub height: f32,
    /// What makes these recipes, such as a furnace.
    pub catalysts: Vec<Ingredient>,
    /// What is on its tab, if it says.
    pub icon: Option<Icon>,
    recipes: Vec<Recipe>,
}

pub struct Recipe {
    /// What the server calls it.
    name: Option<String>,
    /// Its tab in the recipe book, and the group it shares a button with.
    pub book: Option<(u32, Option<u32>)>,
    drawing: u32,
    pub slots: Vec<Slot>,
}

pub struct Slot {
    pub x: f32,
    pub y: f32,
    pub role: Role,
    ingredients: u32,
}

impl Slot {
    /// Whether the two are in one place for one thing.
    pub fn is_with(&self, other: &Self) -> bool {
        self.x == other.x && self.y == other.y && self.role == other.role
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Input,
    Output,
    Catalyst,
    RenderOnly,
}

pub enum Ingredient {
    Item {
        stack: ItemStackData,
        /// Its 1.20.1 NBT as text.
        tag: Option<String>,
        /// The stack with that in it, once it was wanted.
        whole: OnceLock<Option<Box<ItemStackData>>>,
    },
    /// A fluid or a mob.
    Other(String),
}

#[derive(Default, Deserialize)]
struct Raw {
    categories: Vec<RawCategory>,
    ingredients: Vec<Vec<RawIngredient>>,
    drawings: Vec<Drawing>,
    /// The recipes a recipe book has, by name: their tab and group.
    #[serde(default)]
    book: HashMap<String, (u32, String)>,
}

/// Its place, role and ingredients.
type RawSlot = (f32, f32, Role, u32);

#[derive(Deserialize)]
struct RawCategory {
    id: String,
    title: String,
    width: f32,
    height: f32,
    catalysts: Vec<RawIngredient>,
    icon: Option<drawn::RawIcon>,
    recipes: Vec<(Option<String>, u32, Vec<RawSlot>)>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawIngredient {
    Item(String, i32),
    Tagged(String, i32, String),
    Other { name: String },
}

/// The same with a number for each group, the empty one being none.
fn grouped(book: HashMap<String, (u32, String)>) -> HashMap<String, (u32, Option<u32>)> {
    let mut numbers: HashMap<String, u32> = HashMap::new();
    let rows = book.into_iter().map(|(name, (tab, group))| {
        let next = numbers.len() as u32;
        let group = (!group.is_empty()).then(|| *numbers.entry(group).or_insert(next));
        (name, (tab, group))
    });
    rows.collect()
}

/// What 1.20.1 calls the item `name`.
pub fn old_name(name: &str) -> String {
    let old = RENAMED.iter().find(|(_, new)| *new == name);
    let name = old.map_or(name, |(old, _)| *old);
    match name.contains(':') {
        true => name.to_owned(),
        false => format!("minecraft:{name}"),
    }
}

/// The item 1.20.1 calls `name`.
pub fn item_named(name: &str) -> Option<ItemKind> {
    let renamed = RENAMED.iter().find(|(old, _)| *old == name);
    let kind: ItemKind = renamed.map_or(name, |(_, new)| new).parse().ok()?;
    (kind != ItemKind::Air).then_some(kind)
}

fn ingredient(raw: RawIngredient) -> Option<Ingredient> {
    let (name, count, tag) = match raw {
        RawIngredient::Item(name, count) => (name, count, None),
        RawIngredient::Tagged(name, count, tag) => (name, count, Some(tag)),
        RawIngredient::Other { name } => return Some(Ingredient::Other(name)),
    };
    Some(Ingredient::Item {
        stack: ItemStackData::new(item_named(&name)?, count.max(1)),
        tag: tag.filter(|tag| tag != "{Damage:0}"),
        whole: OnceLock::new(),
    })
}

/// `stack` with the NBT that `tag` is as text.
fn with_tag(stack: &ItemStackData, tag: &str) -> Option<Box<ItemStackData>> {
    let nbt = crate::ui::snbt::read(tag)?;
    // As a file has it: its kind, no name, and what is in it.
    let mut bytes = vec![10, 0, 0];
    nbt.write(&mut bytes);
    let name = old_name(stack.kind.to_str());
    let whole = crate::net::translate::tagged_stack(stack.kind, &name, &bytes)?;
    Some(Box::new(ItemStackData {
        count: stack.count,
        ..whole
    }))
}

impl Ingredient {
    /// Its item as it is drawn, and its tag if that couldn't be read.
    pub fn item(&self) -> Option<(&ItemStackData, Option<&str>)> {
        let Self::Item { stack, tag, whole } = self else {
            return None;
        };
        let Some(tag) = tag.as_deref() else {
            return Some((stack, None));
        };
        match whole.get_or_init(|| with_tag(stack, tag)) {
            Some(whole) => Some((whole, None)),
            None => Some((stack, Some(tag))),
        }
    }
}

impl Recipe {
    /// Whether it has a name, as all from the server have; those can be marked.
    pub fn named(&self) -> bool {
        self.name.is_some()
    }
}

impl RecipeTable {
    fn new<'a>(raw: Raw, items: impl Iterator<Item = &'a str>) -> Self {
        let lists = (0..).zip(&raw.ingredients);
        let capped = lists.filter(|(_, list)| list.len() == capped::CAP);
        let capped = capped.map(|(number, _)| number).collect();
        let ingredients = raw.ingredients.into_iter();
        let ingredients: Vec<Vec<Ingredient>> = ingredients
            .map(|list| list.into_iter().filter_map(ingredient).collect())
            .collect();
        let mut table = Self {
            categories: Vec::new(),
            ingredients,
            capped,
            drawings: drawn::with_sprites(raw.drawings),
            places: Vec::new(),
            names: HashMap::new(),
            book: grouped(raw.book),
            made_by: HashMap::new(),
            used_by: HashMap::new(),
            items: Vec::new(),
        };
        let mut categories = raw.categories;
        // Lists of tags say the least about an item.
        categories.sort_by_key(|category| category.id.starts_with("minecraft:tag_recipes/"));
        for category in categories {
            table.add(category);
        }
        let mut kinds: Vec<ItemKind> = items.filter_map(item_named).collect();
        kinds.sort_unstable_by_key(|kind| kind.to_u32());
        kinds.dedup();
        table.items = kinds
            .into_iter()
            .map(|kind| {
                let stack = ItemStackData::new(kind, 1);
                let name = crate::ui::common::item_display_name(&stack);
                let words = format!("{} {name}", kind.to_str()).to_lowercase();
                Item { stack, words }
            })
            .collect();
        table
    }

    fn add(&mut self, raw: RawCategory) {
        let size = 1.0..=1024.0;
        if !size.contains(&raw.width) || !size.contains(&raw.height) {
            return;
        }
        let category = self.categories.len() as u32;
        let lists_tags = raw.id.starts_with("minecraft:tag_recipes/");
        let mut recipes = Vec::with_capacity(raw.recipes.len());
        for (name, drawing, slots) in raw.recipes {
            let place = self.places.len() as u32;
            if let Some(name) = &name {
                self.names.entry(name.clone()).or_insert(place);
            }
            self.places.push((category, recipes.len() as u32));
            let mut known = Vec::with_capacity(slots.len());
            for (x, y, role, list) in slots {
                let Some(options) = self.ingredients.get(list as usize) else {
                    continue;
                };
                let mut by = match role {
                    Role::Output => Some(&mut self.made_by),
                    Role::Input | Role::Catalyst => Some(&mut self.used_by),
                    // A tag's own items are only shown there.
                    Role::RenderOnly => lists_tags.then_some(&mut self.used_by),
                };
                for option in options {
                    if let (Ingredient::Item { stack, .. }, Some(by)) = (option, &mut by) {
                        let places = by.entry(stack.kind).or_default();
                        if places.last() != Some(&place) {
                            places.push(place);
                        }
                    }
                }
                if x.is_finite() && y.is_finite() && !options.is_empty() {
                    known.push(Slot {
                        x,
                        y,
                        role,
                        ingredients: list,
                    });
                }
            }
            recipes.push(Recipe {
                book: name.as_ref().and_then(|name| self.book.get(name).copied()),
                name,
                drawing,
                slots: known,
            });
        }
        self.categories.push(Category {
            id: raw.id,
            title: raw.title,
            width: raw.width,
            height: raw.height,
            catalysts: raw.catalysts.into_iter().filter_map(ingredient).collect(),
            icon: raw.icon.map(Icon::new),
            recipes,
        });
    }

    /// The recipes that make `kind`, or that use it, by category. Using it
    /// includes everything made in it.
    pub fn about(&self, kind: ItemKind, uses: bool) -> Vec<(usize, Vec<u32>)> {
        let by = if uses { &self.used_by } else { &self.made_by };
        let mut found: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        let mut places = by.get(&kind).cloned().unwrap_or_default();
        if uses {
            places.extend(capped::rest(self).used_by(kind));
            places.sort_unstable();
            places.dedup();
        }
        for place in places {
            let (category, _) = self.places[place as usize];
            found.entry(category as usize).or_default().push(place);
        }
        if uses {
            let made_in = |category: &Category| {
                let mut catalysts = category.catalysts.iter();
                catalysts.any(|c| matches!(c, Ingredient::Item { stack, .. } if stack.kind == kind))
            };
            for (index, category) in self.categories.iter().enumerate() {
                if made_in(category) {
                    let all = self.places.partition_point(|&(c, _)| (c as usize) < index);
                    let all = all as u32..(all + category.recipes.len()) as u32;
                    found.insert(index, all.collect());
                }
            }
        }
        found.into_iter().collect()
    }

    pub fn recipe(&self, place: u32) -> Option<&Recipe> {
        let &(category, index) = self.places.get(place as usize)?;
        self.categories
            .get(category as usize)?
            .recipes
            .get(index as usize)
    }

    /// The same with its category, for a name that more than one has.
    pub fn find(&self, category: &str, name: &str) -> Option<u32> {
        let named = self.named(name)?;
        if self.at(named)?.0 == category {
            return Some(named);
        }
        let at = self
            .categories
            .iter()
            .position(|known| known.id == category)?;
        let mut recipes = self.categories[at].recipes.iter();
        let index = recipes.position(|recipe| recipe.name.as_deref() == Some(name))?;
        let first = self
            .places
            .partition_point(|&(known, _)| (known as usize) < at);
        Some((first + index) as u32)
    }

    pub fn category_at(&self, place: u32) -> Option<usize> {
        Some(self.places.get(place as usize)?.0 as usize)
    }

    pub fn category_of(&self, place: u32) -> Option<&Category> {
        self.categories.get(self.category_at(place)?)
    }

    /// The place of the recipe the server calls `name`.
    pub fn named(&self, name: &str) -> Option<u32> {
        self.names.get(name).copied()
    }

    pub fn name_of(&self, place: u32) -> Option<&str> {
        self.recipe(place)?.name.as_deref()
    }

    /// Those a recipe book can have. Without the pack's word on it, all but
    /// JEI's own.
    pub fn for_books(&self) -> impl Iterator<Item = u32> + '_ {
        let all =
            (0..self.places.len() as u32).filter_map(|place| Some((place, self.recipe(place)?)));
        let listed = all.filter(|(_, recipe)| match (&recipe.name, self.book.is_empty()) {
            (Some(name), true) => !name.contains(":jei."),
            (Some(_), false) => recipe.book.is_some(),
            (None, _) => false,
        });
        listed.map(|(place, _)| place)
    }

    /// The recipe at `place`, with its category's id.
    pub fn at(&self, place: u32) -> Option<(&str, &Recipe)> {
        let &(category, _) = self.places.get(place as usize)?;
        let category = self.categories.get(category as usize)?;
        Some((&category.id, self.recipe(place)?))
    }

    pub fn options(&self, slot: &Slot) -> &[Ingredient] {
        let options = self.ingredients.get(slot.ingredients as usize);
        options.map_or(&[], Vec::as_slice)
    }

    /// What is drawn around a recipe's ingredients.
    pub fn drawing(&self, recipe: &Recipe) -> Option<&Drawing> {
        self.drawings.get(recipe.drawing as usize)
    }

    /// The items matching every word of `query`; `@mod` is one from a mod.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let query = query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let fits = |item: &Item| {
            words.iter().all(|word| match word.strip_prefix('@') {
                Some(namespace) => item.words.starts_with(namespace),
                None => item.words.contains(word),
            })
        };
        let items = self.items.iter().enumerate();
        items
            .filter(|(_, item)| fits(item))
            .map(|(i, _)| i)
            .collect()
    }
}

/// What a crafting recipe wants in each place of its grid, row by row, three
/// to a row; an empty list for nothing.
pub fn crafting_grid(table: &RecipeTable, recipe: &Recipe) -> [Vec<ItemKind>; 9] {
    let rest = capped::rest(table);
    let mut grid: [Vec<ItemKind>; 9] = Default::default();
    for slot in recipe.slots.iter().filter(|slot| slot.role == Role::Input) {
        let (column, row) = ((slot.x / 18.0) as usize, (slot.y / 18.0) as usize);
        if column < 3 && row < 3 {
            let options = table.options(slot).iter();
            grid[row * 3 + column] = options
                .filter_map(|option| match option {
                    Ingredient::Item { stack, .. } => Some(stack.kind),
                    Ingredient::Other(_) => None,
                })
                .chain(rest.more(slot.ingredients).iter().copied())
                .collect();
        }
    }
    grid
}

#[cfg(test)]
pub fn for_tests(raw: &str) -> RecipeTable {
    RecipeTable::new(serde_json::from_str(raw).unwrap(), std::iter::empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> RecipeTable {
        let raw = r#"{"categories":[
            {"id":"minecraft:tag_recipes/item","title":"Tags","width":10,"height":10,"catalysts":[],
             "recipes":[[null,0,[[0,0,"input",0]]]]},
            {"id":"minecraft:crafting","title":"Crafting","width":116,"height":54,
             "catalysts":[["minecraft:crafting_table",1]],
             "recipes":[["torch",0,[[95,19,"output",1],[19,1,"input",0],[19,19,"input",2]]],
                        ["bad",9,[[1,1,"input",99]]]]}],
            "ingredients":[[["minecraft:coal",1],["minecraft:charcoal",1,"{a:1}"]],
                           [["minecraft:torch",4]],[["minecraft:stick",1],["gone:item",1]],
                           [{"type":"fluid_stack","id":"water","name":"Water"}]],
            "drawings":[{"images":[],"texts":[{"text":"hi","x":1,"y":2,"color":0}]}]}"#;
        let raw = serde_json::from_str(raw).unwrap();
        RecipeTable::new(raw, ["stone", "minecraft:scute", "torch"].into_iter())
    }

    #[test]
    fn recipes_are_found_by_what_they_make_and_use() {
        let table = table();
        let titles = |found: Vec<(usize, Vec<u32>)>| -> Vec<(String, usize)> {
            let title =
                |(c, all): (usize, Vec<u32>)| (table.categories[c].title.clone(), all.len());
            found.into_iter().map(title).collect()
        };
        let one = |name: &str, n| (name.to_owned(), n);
        assert_eq!(
            titles(table.about(ItemKind::Torch, false)),
            [one("Crafting", 1)]
        );
        assert_eq!(
            titles(table.about(ItemKind::Charcoal, true)),
            [one("Crafting", 1), one("Tags", 1)]
        );
        assert_eq!(
            titles(table.about(ItemKind::CraftingTable, true)),
            [one("Crafting", 2)]
        );
        assert!(table.about(ItemKind::Dirt, false).is_empty());
    }

    #[test]
    fn what_is_only_shown_is_used_by_a_tag_alone() {
        let raw = r#"{"categories":[
            {"id":"minecraft:blasting","title":"Blasting","width":9,"height":9,"catalysts":[],
             "recipes":[["a",0,[[1,37,"render_only",0]]]]},
            {"id":"minecraft:tag_recipes/item","title":"Tags","width":9,"height":9,"catalysts":[],
             "recipes":[[null,0,[[0,0,"render_only",0]]]]}],
            "ingredients":[[["minecraft:coal",1]]],"drawings":[]}"#;
        let table = for_tests(raw);
        let found = table.about(ItemKind::Coal, true);
        assert_eq!(found.len(), 1);
        assert_eq!(table.categories[found[0].0].title, "Tags");
        // It shows in both.
        let all: Vec<&Recipe> = (0..2).filter_map(|place| table.recipe(place)).collect();
        assert!(all.iter().all(|recipe| recipe.slots.len() == 1));
        assert!(all[0].named() && !all[1].named());
    }

    #[test]
    fn a_tag_that_cant_be_read_is_told() {
        let option = ingredient(RawIngredient::Tagged(
            "minecraft:coal".into(),
            3,
            "{a:".into(),
        ));
        let option = option.unwrap();
        let (stack, tag) = option.item().unwrap();
        assert_eq!((stack.count, tag), (3, Some("{a:")));
    }

    #[test]
    fn a_worn_tool_keeps_its_damage() {
        let worn = RawIngredient::Tagged("minecraft:wooden_sword".into(), 1, "{Damage:44}".into());
        let option = ingredient(worn).unwrap();
        let (stack, tag) = option.item().unwrap();
        let own = stack.component::<pomme_item::components::CustomData>();
        let own = own.and_then(|data| data.nbt.compound()).unwrap();
        assert_eq!((own.int("Damage"), tag), (Some(44), None));
    }

    #[test]
    fn the_grid_keeps_places_and_leaves_unknown_items_out() {
        let table = table();
        let (_, places) = &table.about(ItemKind::Torch, false)[0];
        let grid = crafting_grid(&table, table.recipe(places[0]).unwrap());
        assert_eq!(grid[1], [ItemKind::Coal, ItemKind::Charcoal]);
        assert_eq!(grid[4], [ItemKind::Stick]);
        assert_eq!(grid.iter().filter(|cell| !cell.is_empty()).count(), 2);
    }

    #[test]
    fn items_are_searched_by_words_and_mod() {
        let table = table();
        assert_eq!(table.items.len(), 3);
        assert_eq!(table.search("").len(), 3);
        assert_eq!(table.search("TOR").len(), 1);
        assert_eq!(table.search("@create").len(), 0);
        assert_eq!(table.search("@minecraft scute").len(), 1);
    }
}
