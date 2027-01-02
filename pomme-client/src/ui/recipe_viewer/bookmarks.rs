//! JEI's bookmarks: recipes and items kept in a list left of a screen, and
//! the order they give a category's recipes. Kept per server, in a file
//! beside the map's points.

use std::collections::HashSet;
use std::path::PathBuf;

use pomme_item::ItemStackData;
use pomme_registry::builtin::DataComponentKind;
use serde::{Deserialize, Serialize};

use super::jei;
use super::list_layout::{self, Place};
use crate::player::recipe_fill::{self, Bench};
use crate::recipe_table::{self, Ingredient, RecipeTable, Role};
use crate::ui::mod_screens::{Frame, GRAY, TITLE};

/// More than anyone keeps; a file is no reason to keep more.
const MOST: usize = 4096;
/// An item's tag is kept up to this size.
const MOST_TAG: usize = 1 << 14;
/// The list's own button, lower left.
const BUTTON: f32 = 20.0;
const MARGIN: f32 = 6.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mark {
    Item {
        id: String,
        /// Its 1.20.1 NBT, from the type of the root on.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tag: Vec<u8>,
    },
    Recipe {
        category: String,
        name: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    marks: Vec<Mark>,
    marked_first: bool,
    craftable_first: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            marks: Vec::new(),
            marked_first: true,
            craftable_first: true,
        }
    }
}

/// What one of them shows; one the pack doesn't have shows nothing.
struct Shown {
    mark: usize,
    stack: ItemStackData,
    /// The recipe's place in the table.
    recipe: Option<u32>,
}

pub struct Bookmarks {
    file: Option<PathBuf>,
    saved: Saved,
    /// The list is there, if it has any.
    open: bool,
    page: usize,
    shown: Option<Vec<Shown>>,
    recipes: HashSet<u32>,
}

impl Default for Bookmarks {
    fn default() -> Self {
        Self::new(None)
    }
}

impl Mark {
    fn item(stack: &ItemStackData) -> Self {
        let tag = stack.component_patch.get(DataComponentKind::CustomData);
        let tag = tag.filter(|tag| tag.len() <= MOST_TAG).unwrap_or_default();
        Self::Item {
            id: recipe_table::old_name(stack.kind.to_str()),
            tag: tag.to_vec(),
        }
    }

    fn recipe(table: &RecipeTable, place: u32) -> Option<Self> {
        Some(Self::Recipe {
            category: table.at(place)?.0.to_owned(),
            name: table.name_of(place)?.to_owned(),
        })
    }

    fn show(&self, table: &RecipeTable) -> Option<(ItemStackData, Option<u32>)> {
        match self {
            Self::Item { id, tag } => {
                let kind = recipe_table::item_named(id)?;
                let plain = || ItemStackData::new(kind, 1);
                // As a file has it: with the root's name, an empty one.
                let whole = tag.split_first().and_then(|(first, rest)| {
                    let named = [&[*first, 0, 0], rest].concat();
                    crate::net::translate::tagged_stack(kind, id, &named)
                });
                Some((whole.unwrap_or_else(plain), None))
            }
            Self::Recipe { category, name } => {
                let place = table.find(category, name)?;
                let made = output(table, place)?;
                Some((made, Some(place)))
            }
        }
    }
}

/// What the recipe at `place` makes, or else the first thing it has.
fn output(table: &RecipeTable, place: u32) -> Option<ItemStackData> {
    let recipe = table.recipe(place)?;
    let first = |output: bool| {
        let slots = recipe.slots.iter();
        let mut slots = slots.filter(move |slot| !output || slot.role == Role::Output);
        slots.find_map(|slot| table.options(slot).iter().find_map(Ingredient::item))
    };
    let (stack, _) = first(true).or_else(|| first(false))?;
    Some(stack.clone())
}

impl Bookmarks {
    pub fn new(folder: Option<PathBuf>) -> Self {
        let file = folder.map(|folder| folder.join("bookmarks.json"));
        let read = file.as_ref().and_then(|file| std::fs::read(file).ok());
        let mut saved: Saved = read
            .and_then(|bytes| {
                serde_json::from_slice(&bytes)
                    .inspect_err(|error| tracing::warn!("Unreadable bookmarks: {error}"))
                    .ok()
            })
            .unwrap_or_default();
        saved.marks.truncate(MOST);
        Self {
            file,
            saved,
            open: true,
            page: 0,
            shown: None,
            recipes: HashSet::new(),
        }
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        let done = serde_json::to_vec_pretty(&self.saved)
            .map_err(std::io::Error::from)
            .and_then(|bytes| {
                if let Some(folder) = file.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                crate::util::write_atomic(file, &bytes)
            });
        if let Err(error) = done {
            tracing::warn!("Failed to save the bookmarks: {error}");
        }
    }

    fn changed(&mut self) {
        self.shown = None;
        self.open = !self.saved.marks.is_empty();
        self.save();
    }

    fn see(&mut self, table: &RecipeTable) {
        if self.shown.is_some() {
            return;
        }
        let marks = self.saved.marks.iter().enumerate();
        let shown: Vec<Shown> = marks
            .filter_map(|(mark, kept)| {
                let (stack, recipe) = kept.show(table)?;
                Some(Shown {
                    mark,
                    stack,
                    recipe,
                })
            })
            .collect();
        self.recipes = shown.iter().filter_map(|shown| shown.recipe).collect();
        self.shown = Some(shown);
    }

    fn add(&mut self, mark: Mark) {
        if self.saved.marks.len() < MOST && !self.saved.marks.contains(&mark) {
            self.saved.marks.push(mark);
            self.changed();
        }
    }

    pub fn add_item(&mut self, stack: &ItemStackData) {
        self.add(Mark::item(stack));
    }

    pub fn has(&self, recipe: u32) -> bool {
        self.recipes.contains(&recipe)
    }

    /// Keeps the recipe, or no longer.
    pub fn turn(&mut self, table: &RecipeTable, recipe: u32) {
        let Some(mark) = Mark::recipe(table, recipe) else {
            return;
        };
        match self.saved.marks.iter().position(|kept| *kept == mark) {
            Some(at) => {
                self.saved.marks.remove(at);
                self.changed();
            }
            None => self.add(mark),
        }
    }

    /// Puts a category's `recipes` in the order they are shown: the kept ones
    /// first, then those the open grid can be filled with, then by how much of
    /// them is there.
    pub fn sort(&mut self, table: &RecipeTable, recipes: &mut [u32], bench: Option<&Bench>) {
        self.see(table);
        recipes.sort_unstable();
        let bench = bench.filter(|_| self.saved.craftable_first);
        recipes.sort_by_cached_key(|&place| {
            if self.saved.marked_first && self.has(place) {
                return (0, 0);
            }
            let Some((bench, recipe)) = bench.zip(table.recipe(place)) else {
                return (1, 0);
            };
            let grid = recipe_table::crafting_grid(table, recipe);
            match recipe_fill::missing(bench, &grid) {
                Some(0) => (1, 0),
                Some(missing) => {
                    let wanted = grid.iter().filter(|cell| !cell.is_empty()).count();
                    (2, -((100 * (wanted - missing) / wanted.max(1)) as i32))
                }
                None => (2, 0),
            }
        });
    }

    /// JEI's two buttons for that order, lower left of its `window`; true when
    /// it changed.
    pub fn order_buttons(&mut self, frame: &mut Frame, window: [f32; 4]) -> bool {
        let [x, y, w, h] = super::window::options(window);
        jei::frame(frame, &jei::OPTIONS, [x, y, w, h]);
        let rows = [
            (&mut self.saved.marked_first, "bookmarks_first", "bookmarks"),
            (
                &mut self.saved.craftable_first,
                "craftable_first",
                "craftable",
            ),
        ];
        let mut changed = false;
        for (row, (on, icon, name)) in rows.into_iter().enumerate() {
            let rect = [x + 6.0, y + 6.0 + 16.0 * row as f32, 16.0, 16.0];
            if jei::toggle(frame, rect, icon, 16.0, *on) {
                *on = !*on;
                changed = true;
            }
            if frame.hovers(rect) {
                let state = if *on { "enabled" } else { "disabled" };
                let key = format!("jei.tooltip.recipe.sort.{name}.first.{state}");
                frame.tooltip(&[(&says(&key), TITLE)]);
            }
        }
        if changed {
            self.save();
        }
        changed
    }

    /// The list left of a window that starts at `edge`, clear of what is
    /// `taken`; whether it has the pointer, and the recipe that was clicked.
    pub fn build(
        &mut self,
        frame: &mut Frame,
        table: &RecipeTable,
        edge: f32,
        taken: &[[f32; 4]],
    ) -> (bool, Option<u32>) {
        self.see(table);
        let place = list_layout::place_left(frame.w, frame.h, edge, taken);
        let mut over = self.list_button(frame, edge, place.is_some());
        let shown = self.shown.as_deref().unwrap_or_default();
        let (Some(Place { grid, cells }), true) = (place, self.open && !shown.is_empty()) else {
            return (over, None);
        };
        let pages = shown.len().div_ceil(cells.len().max(1)).max(1);
        self.page = self.page.min(pages - 1);
        let [x, y, w, h] = grid.floats();
        let [_, top, _, high] = grid.pages().floats();
        let inside = frame.hovers([x, top, w, y + h - top]);
        over |= inside;
        if inside && frame.pointer.scroll != 0.0 {
            let back = frame.pointer.scroll > 0.0;
            self.page = (self.page + if back { pages - 1 } else { 1 }) % pages;
        }
        self.page = super::page_buttons(frame, [x, top, w, high], (self.page, pages));

        let (mut clicked, mut gone) = (None, None);
        let first = self.page * cells.len();
        for (shown, [x, y, w, h]) in shown.iter().skip(first).zip(cells) {
            let Some(place) = shown.recipe else {
                frame.item(x + 1.0, y + 1.0, &shown.stack);
                if frame.pointer.marks && frame.hovers([x, y, w, h]) {
                    gone = Some(shown.mark);
                }
                continue;
            };
            let pointer = frame.pointer;
            // A click leads to this recipe, not to all that make the item.
            let wanted = pointer.clicked || pointer.recipes;
            if wanted && frame.hovers([x + 1.0, y + 1.0, 16.0, 16.0]) {
                frame.pointer.recipes = false;
                frame.pointer.clicked = false;
                frame.pressed = true;
                clicked = Some(place);
            }
            frame.item(x + 1.0, y + 1.0, &shown.stack);
            if let Some(category) = table.category_of(place) {
                jei::small_icon(frame, [x + 9.0, y + 9.0], category);
            }
            if frame.hovers([x, y, w, h]) {
                if let Some(by) = made_by(table, place) {
                    frame.add_tooltip([by.as_str()].into_iter(), GRAY);
                }
                if pointer.marks {
                    gone = Some(shown.mark);
                }
            }
        }
        if let Some(mark) = gone {
            self.saved.marks.remove(mark);
            self.changed();
        }
        if over {
            frame.take_mark();
        }
        (over, clicked)
    }

    /// The button that shows and hides the list; whether it has the pointer.
    fn list_button(&mut self, frame: &mut Frame, edge: f32, fits: bool) -> bool {
        // JEI has room for its two buttons or for none.
        if edge - 2.0 * MARGIN < 42.0 {
            return false;
        }
        let rect = [MARGIN, frame.h.ceil() - MARGIN - BUTTON, BUTTON, BUTTON];
        let icon = match self.open {
            true => "bookmark_button_enabled",
            false => "bookmark_button_disabled",
        };
        let pressed = jei::toggle(frame, rect, icon, 16.0, self.open);
        if pressed && fits && !self.saved.marks.is_empty() {
            self.open = !self.open;
        }
        let over = frame.hovers(rect);
        if over {
            let title = match self.open {
                true => says("jei.tooltip.bookmarks.disable"),
                false => says("jei.tooltip.bookmarks.enable"),
            };
            let (hint, color) = match fits {
                true => (says("jei.tooltip.bookmarks.usage.key"), GRAY),
                false => (
                    says("jei.tooltip.bookmarks.not.enough.space"),
                    [1.0, 0.667, 0.0, 1.0],
                ),
            };
            let hint = hint.replace("%s", "A");
            frame.tooltip(&[(&title, TITLE), (&hint, color)]);
        }
        over
    }
}

/// Who added the recipe, if not who made the item.
fn made_by(table: &RecipeTable, place: u32) -> Option<String> {
    let by = table.name_of(place)?.split(':').next()?;
    let stack = output(table, place)?;
    let item = recipe_table::old_name(stack.kind.to_str());
    if item.split(':').next() == Some(by) {
        return None;
    }
    let name = crate::ui::pack_tooltips::mod_name(by);
    Some(says("jei.tooltip.recipe.by").replace("%s", &name))
}

pub(super) fn says(key: &str) -> String {
    crate::lang::translate(key).unwrap_or(key).to_owned()
}

#[cfg(test)]
mod tests {
    use pomme_item::ItemStack;
    use pomme_registry::builtin::ItemKind;

    use super::*;

    fn table() -> RecipeTable {
        recipe_table::for_tests(
            r#"{"categories":[{"id":"c","title":"C","width":9,"height":9,"catalysts":[],"recipes":[
                ["a:coal",0,[[0,0,"input",0],[18,0,"input",1],[90,0,"output",0]]],
                ["a:stick",0,[[0,0,"input",1],[90,0,"output",1]]],
                ["a:both",0,[[0,0,"input",0],[18,0,"input",0],[36,0,"input",1],
                    [90,0,"output",0]]]]}],
            "ingredients":[[["minecraft:coal",1]],[["minecraft:stick",1]]],"drawings":[]}"#,
        )
    }

    #[test]
    fn kept_recipes_come_first_then_the_most_complete() {
        let table = table();
        let mut marks = Bookmarks::default();
        let slots = [
            vec![ItemStack::Empty; 10],
            vec![ItemStack::new(ItemKind::Coal, 2)],
        ]
        .concat();
        let bench = Bench {
            slots: &slots,
            inventory: 10..11,
            columns: 3,
        };
        let mut recipes = vec![0, 1, 2];
        // Half, nothing and two thirds of them are there.
        marks.sort(&table, &mut recipes, Some(&bench));
        assert_eq!(recipes, [2, 0, 1]);
        marks.sort(&table, &mut recipes, None);
        assert_eq!(recipes, [0, 1, 2]);
        marks.turn(&table, 1);
        marks.sort(&table, &mut recipes, Some(&bench));
        assert_eq!(recipes, [1, 2, 0]);
        marks.saved.marked_first = false;
        marks.saved.craftable_first = false;
        marks.sort(&table, &mut recipes, Some(&bench));
        assert_eq!(recipes, [0, 1, 2]);
        marks.turn(&table, 1);
        marks.see(&table);
        assert!(!marks.has(1) && marks.saved.marks.is_empty());
    }

    #[test]
    fn they_are_read_again() {
        let folder = tempfile::tempdir().unwrap();
        let root = Some(folder.path().join("here"));
        let table = table();
        let mut marks = Bookmarks::new(root.clone());
        marks.turn(&table, 0);
        marks.add_item(&ItemStackData::new(ItemKind::Stick, 5));
        marks.add_item(&ItemStackData::new(ItemKind::Stick, 1));
        let mut again = Bookmarks::new(root.clone());
        assert_eq!(again.saved.marks, marks.saved.marks);
        again.see(&table);
        let shown = again.shown.as_ref().unwrap();
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0].recipe, Some(0));
        assert_eq!(shown[1].stack.kind, ItemKind::Stick);
        std::fs::write(root.clone().unwrap().join("bookmarks.json"), "{oops").unwrap();
        assert!(Bookmarks::new(root).saved.marks.is_empty());
    }

    #[test]
    fn one_the_pack_no_longer_has_is_kept_out_of_sight() {
        let mut marks = Bookmarks::default();
        marks.add(Mark::Recipe {
            category: "gone".into(),
            name: "a:coal".into(),
        });
        marks.see(&table());
        assert!(marks.shown.as_ref().unwrap().is_empty());
        assert_eq!(marks.saved.marks.len(), 1);
    }
}
