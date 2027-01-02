//! The recipe viewer: what makes an item and what it is used for, from the
//! pack's own recordings of JEI, and the searchable list of items beside an
//! inventory.

mod bookmarks;
mod jei;
mod list_layout;
mod mobs;
mod window;

use std::sync::LazyLock;
use std::time::Instant;

use pomme_item::ItemStackData;
use pomme_registry::builtin::ItemKind;

pub use self::bookmarks::Bookmarks;
pub use self::jei::textures;
use self::list_layout::Place;
pub use self::mobs::{Mob, prepare};
use self::window::Window;
use super::mod_screens::{Action, Frame, GRAY, TITLE};
use super::text_edit::{SystemClipboard, TextFieldState, TextInputEvent};
use crate::player::recipe_fill::{self, Bench};
use crate::recipe_table::{self, Ingredient, Recipe, RecipeTable, Role, Slot};
use crate::renderer::pipelines::menu_overlay::MenuElement;
/// The most recent pages Backspace goes back through.
const MAX_BACK: usize = 64;

struct Page {
    /// What it is about.
    kind: ItemKind,
    uses: bool,
    /// The categories with a recipe about it, and those recipes.
    found: Vec<(usize, Vec<u32>)>,
    tab: usize,
    /// The one whose recipes are in their order.
    sorted: Option<usize>,
    /// Which of the categories' tabs are shown.
    tab_page: usize,
    first: usize,
    /// The rows a grid in a recipe is scrolled by.
    scrolled: usize,
}

/// `hidden_item_list` of a mod's file: the list beside an inventory only shows
/// for a search, unless a button there says otherwise. Translation keys.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Hidden {
    hint: String,
    show: String,
    hide: String,
}

static HIDDEN: LazyLock<Option<Hidden>> =
    LazyLock::new(|| super::pack_tooltips::section("hidden_item_list"));

/// How that mod writes and backs its buttons.
const FAINT: [f32; 4] = [0.784, 0.784, 0.784, 0.502];
const FAINT_BACK: [f32; 4] = [0.0, 0.0, 0.0, 0.196];
/// `EditBox`'s border while nobody types.
const SEARCH_BORDER: [f32; 4] = [0.627, 0.627, 0.627, 1.0];
/// Over the button of a recipe that is kept.
const MARKED: [f32; 4] = [0.0, 1.0, 0.0, 0.067];
/// Behind the page number over the list.
const PAGES_BACK: [f32; 4] = [0.0, 0.0, 0.0, 0.188];

pub struct RecipeViewer {
    /// Those of the recipes that show, for the renderer.
    pub mobs: Vec<Mob>,
    known_mobs: mobs::Mobs,
    pub marks: Bookmarks,
    /// The list shows without a search too, where a mod hides it.
    list_shown: bool,
    pages: Vec<Page>,
    /// For the turn of a slot's alternatives.
    opened: Instant,
    search: TextFieldState,
    typing: bool,
    /// What the search found, for the text it was run on.
    found: Option<(String, Vec<&'static ItemStackData>)>,
    list_page: usize,
    /// Where the list goes, for the screen and what was beside the window.
    placed: Option<(Around, Option<Place>)>,
}

type Around = ([f32; 3], Vec<[f32; 4]>);

impl Default for RecipeViewer {
    fn default() -> Self {
        Self {
            mobs: Vec::new(),
            known_mobs: mobs::Mobs::default(),
            marks: Bookmarks::default(),
            list_shown: false,
            pages: Vec::new(),
            opened: Instant::now(),
            search: TextFieldState::new(64),
            typing: false,
            found: None,
            list_page: 0,
            placed: None,
        }
    }
}

impl RecipeViewer {
    pub fn is_open(&self) -> bool {
        !self.pages.is_empty()
    }

    pub fn typing(&self) -> bool {
        self.typing
    }

    pub fn stop_typing(&mut self) {
        self.typing = false;
    }

    pub fn close(&mut self) {
        self.pages.clear();
    }

    /// Back to the page before this one, or out.
    pub fn back(&mut self) {
        self.pages.pop();
    }

    /// Shows how to make `kind`, or what it is used for, if anything is known.
    pub fn show(&mut self, kind: ItemKind, uses: bool) {
        let Some(table) = recipe_table::get() else {
            return;
        };
        self.turn_to(kind, uses, table.about(kind, uses));
    }

    /// Shows the one recipe at `place`.
    fn show_one(&mut self, table: &RecipeTable, place: u32) {
        let kind = table.recipe(place).and_then(|recipe| {
            let mut slots = recipe.slots.iter();
            let made = slots.find(|slot| slot.role == Role::Output)?;
            let (stack, _) = table.options(made).first()?.item()?;
            Some(stack.kind)
        });
        if let Some(category) = table.category_at(place) {
            let found = vec![(category, vec![place])];
            self.turn_to(kind.unwrap_or(ItemKind::Air), false, found);
        }
    }

    fn turn_to(&mut self, kind: ItemKind, uses: bool, found: Vec<(usize, Vec<u32>)>) {
        if found.is_empty() {
            return;
        }
        if self.pages.len() >= MAX_BACK {
            self.pages.remove(0);
        }
        self.typing = false;
        self.opened = Instant::now();
        self.pages.push(Page {
            kind,
            uses,
            found,
            tab: 0,
            sorted: None,
            tab_page: 0,
            first: 0,
            scrolled: 0,
        });
    }

    pub fn build(&mut self, frame: &mut Frame, bench: Option<&Bench>, actions: &mut Vec<Action>) {
        let Some(table) = recipe_table::get() else {
            return;
        };
        self.mobs.clear();
        let millis = self.opened.elapsed().as_millis() as u64;
        let Some(page) = self.pages.last_mut() else {
            return;
        };
        let (tab, sorted) = (page.tab, page.sorted);
        let Some((category, recipes)) = page.found.get_mut(tab) else {
            return;
        };
        let category = &table.categories[*category];
        let crafting = category.id == "minecraft:crafting";
        if sorted != Some(tab) {
            let bench = bench.filter(|_| crafting);
            self.marks.sort(table, recipes, bench);
            page.sorted = Some(tab);
        }
        let Some((_, recipes)) = page.found.get(tab) else {
            return;
        };
        let size = [category.width, category.height];
        let named = recipes
            .first()
            .and_then(|&at| table.recipe(at))
            .is_some_and(Recipe::named);
        let window = Window::new([frame.w, frame.h], size, named || crafting);
        jei::frame(frame, &jei::WINDOW, window.area);

        let per_page = window.per_page();
        let pages = recipes.len().div_ceil(per_page);
        let first = page.first / per_page;
        let over = frame.hovers(window.area);
        let mut wheel = if over { frame.pointer.scroll } else { 0.0 };
        let shown = recipes.iter().skip(first * per_page).take(per_page);
        for (place, &at) in shown.enumerate() {
            let Some(grid) = table.recipe(at).and_then(|recipe| Grid::of(table, recipe)) else {
                continue;
            };
            if wheel != 0.0 && grid.hidden_rows() > 0 && frame.hovers(window.recipe(place)) {
                let at = page.scrolled.min(grid.hidden_rows());
                page.scrolled = match wheel > 0.0 {
                    true => at.saturating_sub(1),
                    false => (at + 1).min(grid.hidden_rows()),
                };
                wheel = 0.0;
            }
        }
        let line = format!("{}/{pages}", first + 1);
        let tab = jei::turn(
            frame,
            &window,
            0,
            &category.title,
            (page.tab, page.found.len()),
        );
        let first = jei::turn(frame, &window, 1, &line, (first, pages));
        let first = match wheel {
            0.0 => first,
            wheel if wheel > 0.0 => (first + pages - 1) % pages,
            _ => (first + 1) % pages,
        };

        for (place, &at) in recipes
            .iter()
            .skip(first * per_page)
            .take(per_page)
            .enumerate()
        {
            let Some(recipe) = table.recipe(at) else {
                continue;
            };
            let area = window.recipe(place);
            draw_recipe(frame, table, area, recipe, page, millis);
            let corner = [area[0] + window::BOX, area[1] + window::BOX];
            let mob = self.known_mobs.of(table, at, corner, frame.pointer.at);
            self.mobs.extend(mob);
            let bench = bench.filter(|_| crafting);
            if recipe.named() {
                let button = Window::beside(area, usize::from(bench.is_some()));
                let marked = self.marks.has(at);
                let mut turned = jei::toggle(frame, button, "recipe_bookmark", 9.0, marked);
                if marked {
                    frame.rect(button, MARKED);
                }
                if frame.hovers(button) {
                    let does = if marked { "remove" } else { "add" };
                    let key = format!("jei.tooltip.bookmarks.recipe.{does}");
                    frame.tooltip(&[(&bookmarks::says(&key), TITLE)]);
                }
                if frame.pointer.marks && frame.hovers(area) {
                    // What a recipe makes stands for the recipe.
                    let (left, top) = (area[0] + window::BOX, area[1] + window::BOX);
                    let made = recipe.slots.iter().any(|slot| {
                        let place = [left + slot.x, top + slot.y, 16.0, 16.0];
                        slot.role == Role::Output && frame.hovers(place)
                    });
                    match frame.take_mark() {
                        Some(stack) if !made => self.marks.add_item(&stack),
                        _ => turned = true,
                    }
                }
                if turned {
                    self.marks.turn(table, at);
                }
            }
            let Some(bench) = bench else {
                continue;
            };
            let grid = recipe_table::crafting_grid(table, recipe);
            let ready = recipe_fill::clicks(bench, &grid).is_some();
            let button = Window::beside(area, 0);
            if jei::button(frame, button, "recipe_transfer", 7.0, ready) {
                actions.push(Action::Fill(Box::new(grid)));
            }
            if frame.hovers(button) {
                let line = if ready {
                    "Put the ingredients in the grid"
                } else {
                    "The ingredients aren't in your inventory, or don't fit this grid"
                };
                frame.tooltip(&[(line, TITLE)]);
            }
        }

        if !self.mobs.is_empty() {
            frame.elements.push(MenuElement::PictureInPicture);
        }
        if self.marks.order_buttons(frame, window.area) {
            page.sorted = None;
            page.first = 0;
        }
        let mut beside = window::options(window.area)[0];
        if !category.catalysts.is_empty() {
            let (area, rows) = window.catalysts(category.catalysts.len());
            jei::frame(frame, &jei::CATALYSTS, area);
            let [x, y, w, h] = area;
            beside = beside.min(x);
            let inside = [x + 5.0, y + 5.0, w - 10.0, h - 10.0];
            jei::frame(frame, &jei::CATALYST_SLOTS, inside);
            for (place, catalyst) in category.catalysts.iter().enumerate() {
                let (column, row) = ((place / rows) as f32, (place % rows) as f32);
                let at = (x + 6.0 + column * 16.0, y + 6.0 + row * 16.0);
                ingredient(frame, at, catalyst, None);
            }
        }
        let tab = jei::tabs(frame, &window, table, page, millis).unwrap_or(tab);
        if page.first != first * per_page {
            page.first = first * per_page;
            page.scrolled = 0;
        }
        if tab != page.tab {
            page.tab = tab;
            page.tab_page = tab / window.tabs_per_page();
            page.first = 0;
            page.scrolled = 0;
            self.opened = Instant::now();
        }
        let typed = frame.typed;
        self.build_items(frame, window.area[2], &[], typed);
        self.build_marks(frame, table, beside, &[]);
    }

    /// The lists beside a screen whose panel is `panel_w` wide, clear of what
    /// is `taken` by it; true when one has the pointer.
    pub fn build_list(
        &mut self,
        frame: &mut Frame,
        panel_w: f32,
        taken: &[[f32; 4]],
        typed: &[TextInputEvent],
    ) -> bool {
        let Some(table) = recipe_table::get() else {
            return false;
        };
        let items = self.build_items(frame, panel_w, taken, typed);
        self.build_marks(frame, table, (frame.w - panel_w) / 2.0, taken) | items
    }

    /// The bookmarks left of `edge`, and what the key for them was pressed on.
    fn build_marks(
        &mut self,
        frame: &mut Frame,
        table: &RecipeTable,
        edge: f32,
        taken: &[[f32; 4]],
    ) -> bool {
        if let Some(stack) = frame.take_mark() {
            self.marks.add_item(&stack);
        }
        let (over, clicked) = self.marks.build(frame, table, edge, taken);
        if let Some(place) = clicked {
            self.show_one(table, place);
        }
        over
    }

    /// The searchable list of items right of the panel.
    fn build_items(
        &mut self,
        frame: &mut Frame,
        panel_w: f32,
        taken: &[[f32; 4]],
        typed: &[TextInputEvent],
    ) -> bool {
        let Some(table) = recipe_table::get() else {
            return false;
        };
        let left = (frame.w + panel_w) / 2.0;
        let key = ([frame.w, frame.h, left], taken.to_vec());
        if self.placed.as_ref().is_none_or(|(old, _)| *old != key) {
            let place = list_layout::place(frame.w, frame.h, left, taken);
            self.placed = Some((key, place));
        }
        let place = self.placed.as_ref().and_then(|(_, place)| place.clone());
        let Some(Place { grid, cells }) = place else {
            self.typing = false;
            return false;
        };
        let [x, _, w, _] = grid.floats();
        let search = list_layout::search(frame.h, grid).floats();
        let width_of = frame.spans_width;
        let width = |text: &str| {
            let span = super::text::TextSpan::new(text.to_owned(), TITLE);
            width_of(&[span], super::common::FONT_SIZE)
        };
        if self.typing {
            for event in typed {
                self.search
                    .handle(event, &mut SystemClipboard, w - 8.0, &width);
            }
        }
        let query = self.search.value();
        if self.found.as_ref().is_none_or(|(text, _)| text != query) {
            let listed = super::creative_tabs::get().and_then(|tabs| tabs.listed(query));
            let found = listed.unwrap_or_else(|| {
                let found = table.search(query).into_iter();
                found.map(|item| &table.items[item].stack).collect()
            });
            self.found = Some((query.to_owned(), found));
            self.list_page = 0;
        }
        let area = [x, 0.0, frame.w - x, frame.h];
        if let Some(hidden) = HIDDEN.as_ref()
            && self.hides(frame, hidden, [x, w])
        {
            self.search_field(frame, search);
            return frame.hovers(search);
        }

        let found = self.found.as_ref().map_or(&[][..], |(_, found)| found);
        let fits = cells.len();
        let pages = found.len().div_ceil(fits).max(1);
        let over = frame.hovers(area) && !taken.iter().any(|&area| frame.hovers(area));
        if over && frame.pointer.scroll != 0.0 {
            let step = if frame.pointer.scroll > 0.0 {
                pages - 1
            } else {
                1
            };
            self.list_page = (self.list_page + step) % pages;
        }
        let [_, top, _, high] = grid.pages().floats();
        let at = (self.list_page.min(pages - 1), pages);
        let page = page_buttons(frame, [x, top, w, high], at);
        self.list_page = page;

        for (stack, [x, y, ..]) in found.iter().skip(page * fits).zip(cells) {
            frame.item(x + 1.0, y + 1.0, stack);
        }
        self.search_field(frame, search);
        over
    }

    /// The buttons of the mod that hides the list, `w` wide from `x`; whether
    /// it does now.
    fn hides(&mut self, frame: &mut Frame, hidden: &Hidden, [x, w]: [f32; 2]) -> bool {
        let empty = self.search.value().is_empty();
        if !empty && !self.list_shown {
            return false;
        }
        let says = |key: &'_ str| crate::lang::translate(key).unwrap_or(key).to_owned();
        let width_of = frame.spans_width;
        let width = |text: &str| {
            let span = super::text::TextSpan::new(text.to_owned(), TITLE);
            width_of(&[span], super::common::FONT_SIZE)
        };
        let button_w = (w / 2.0).trunc().min(100.0);
        let left = x + (w / 2.0).trunc() - (w / 4.0).trunc().min(50.0);
        let show_y = (frame.h / 2.0).trunc() + 20.0;
        let (key, rect) = if self.list_shown {
            // Beside the list, clear of its page buttons.
            (&hidden.hide, [x - button_w - 5.0, 8.0, button_w, 15.0])
        } else {
            let hint = says(&hidden.hint);
            let hint_w = width(&hint);
            let at = x + (w - hint_w) / 2.0;
            let at = at.min(frame.w - hint_w - 2.0).max(2.0);
            frame.text(at, show_y - 20.0, hint_w + 2.0, &hint, FAINT);
            (&hidden.show, [left, show_y, button_w, 15.0])
        };
        let label = says(key);
        frame.rect(rect, FAINT_BACK);
        let at = rect[0] + (rect[2] - width(&label)) / 2.0;
        frame.text(at, rect[1] + 4.0, 200.0, &label, FAINT);
        let was_shown = self.list_shown;
        if frame.clicks(rect) {
            self.list_shown = !was_shown;
        }
        !was_shown
    }

    fn search_field(&mut self, frame: &mut Frame, search: [f32; 4]) {
        let [x, _, w, _] = search;
        let border = if self.typing { TITLE } else { SEARCH_BORDER };
        frame.panel(search, [0.0, 0.0, 0.0, 1.0], border);
        let text = self.search.value();
        // JEI's own says nothing while it is empty.
        let caret = if self.typing { "_" } else { "" };
        let text = format!("{text}{caret}");
        frame.text(x + 4.0, search[1] + 6.0, w - 8.0, &text, TITLE);
        if frame.pointer.clicked || frame.pressed {
            self.typing = false;
        }
        if frame.clicks(search) {
            self.typing = true;
        }
        if frame.pointer.right_clicked && frame.hovers(search) {
            self.search.clear();
            self.typing = true;
        }
    }
}

/// The row over a list with its page and the buttons back and on; the page to
/// show.
fn page_buttons(frame: &mut Frame, area: [f32; 4], (at, pages): (usize, usize)) -> usize {
    let [x, top, w, high] = area;
    let side = high.min((w / 2.0).trunc());
    frame.rect([x + side, top, w - 2.0 * side, high], PAGES_BACK);
    let buttons = [[x, top, side, high], [x + w - side, top, side, high]];
    let at = jei::around(frame, buttons, (at, pages), 9.0);
    let label = format!("{}/{pages}", at + 1);
    let span = super::text::TextSpan::new(label.clone(), TITLE);
    let long = (frame.spans_width)(&[span], super::common::FONT_SIZE);
    let label_x = x + ((w - long) / 2.0).round();
    frame.text(label_x, top + 6.0, w, &label, TITLE);
    at
}

/// Items in a grid that scrolls: JEI records them all in one place, and the
/// grid's boxes among the pictures.
struct Grid {
    /// The first of them among the recipe's slots, and how many they are.
    first: usize,
    count: usize,
    boxes: Vec<[f32; 2]>,
    columns: usize,
}

impl Grid {
    fn of(table: &RecipeTable, recipe: &Recipe) -> Option<Self> {
        let boxes = || Some(jei::boxes(&table.drawing(recipe)?.images));
        Self::new(&recipe.slots, boxes)
    }

    fn new(slots: &[Slot], boxes: impl FnOnce() -> Option<Vec<[f32; 2]>>) -> Option<Self> {
        let first = slots
            .windows(2)
            .position(|pair| pair[0].is_with(&pair[1]))?;
        let heap = &slots[first];
        let with = slots[first..].iter();
        let count = with.take_while(|slot| heap.is_with(slot)).count();
        // The boxes of the other slots aren't the grid's.
        let mut boxes = boxes()?;
        let own = |slot: &Slot, [x, y]: [f32; 2]| slot.x == x && slot.y == y;
        boxes.retain(|&at| {
            !slots
                .iter()
                .any(|slot| !heap.is_with(slot) && own(slot, at))
        });
        // Items that share one box take turns in it.
        if boxes.len() < 2 {
            return None;
        }
        let top = boxes[0][1];
        let columns = boxes.iter().filter(|[_, y]| *y == top).count();
        Some(Self {
            first,
            count,
            boxes,
            columns,
        })
    }

    fn hidden_rows(&self) -> usize {
        let hidden = self.count.saturating_sub(self.boxes.len());
        hidden.div_ceil(self.columns)
    }
}

/// One recipe in its box.
fn draw_recipe(
    frame: &mut Frame,
    table: &RecipeTable,
    area: [f32; 4],
    recipe: &Recipe,
    page: &Page,
    millis: u64,
) {
    let (left, top) = (area[0] + window::BOX, area[1] + window::BOX);
    let turn = (millis / 1000) as usize;
    let drawing = table.drawing(recipe);
    let (images, texts) = drawing.map_or((&[][..], &[][..]), |d| (&d.images, &d.texts));
    // The first recordings had none, not even a slot's box.
    let plain = images.is_empty();
    if plain {
        jei::frame(frame, &jei::RECIPE, area);
    }
    let grid = Grid::of(table, recipe);
    let hidden = grid.as_ref().map_or(0, Grid::hidden_rows);
    let rows = page.scrolled.min(hidden);
    let scrolled = rows as f32 / hidden.max(1) as f32;
    jei::pictures(frame, (left, top), images, false, millis, scrolled);
    let mut at = 0;
    while let Some(slot) = recipe.slots.get(at) {
        // Slots in one place take turns, as in the lists some mods scroll.
        let run = recipe.slots[at..]
            .iter()
            .take_while(|other| slot.is_with(other))
            .count();
        if let Some(grid) = grid.as_ref().filter(|grid| grid.first == at) {
            let rest = &recipe.slots[at + rows * grid.columns..at + run];
            for (slot, [x, y]) in rest.iter().zip(&grid.boxes) {
                let options = table.options(slot);
                if let Some(option) = options.get(turn % options.len().max(1)) {
                    ingredient(frame, (left + x, top + y), option, None);
                }
            }
            at += run;
            continue;
        }
        let slot = &recipe.slots[at + turn % run];
        at += run;
        let place = (left + slot.x, top + slot.y);
        if plain {
            jei::frame(
                frame,
                &jei::SLOT,
                [place.0 - 1.0, place.1 - 1.0, 18.0, 18.0],
            );
        }
        let options = table.options(slot);
        // The one the page is about, where it may be.
        let about = match slot.role {
            Role::Output => !page.uses,
            Role::Input | Role::Catalyst => page.uses,
            Role::RenderOnly => false,
        };
        let mut options_of = options.iter();
        let asked = options_of.find(|option| {
            about && matches!(option, Ingredient::Item { stack, .. } if stack.kind == page.kind)
        });
        if let Some(option) = asked.or_else(|| options.get(turn % options.len().max(1))) {
            let note = match (run, options.len()) {
                (1, 1) => None,
                (1, n) => Some(format!("Any of {n} items")),
                (n, _) => Some(format!("One of {n}")),
            };
            ingredient(frame, place, option, note.as_deref());
        }
    }
    jei::pictures(frame, (left, top), images, true, millis, scrolled);
    for text in texts {
        let color = if plain { jei::TEXT } else { text.color() };
        frame.line(left + text.x, top + text.y, &text.text, color, text.shadow);
    }
}

/// One ingredient, with `note` under its name.
fn ingredient(frame: &mut Frame, (x, y): (f32, f32), option: &Ingredient, note: Option<&str>) {
    let rect = [x, y, 16.0, 16.0];
    let hovered = frame.hovers(rect);
    if let Some((stack, tag)) = option.item() {
        frame.item(x, y, stack);
        if hovered {
            frame.add_tooltip(note.into_iter().chain(tag), GRAY);
        }
    }
    match option {
        Ingredient::Item { .. } => {}
        Ingredient::Other(name) => {
            frame.rect(rect, [0.2, 0.35, 0.7, 1.0]);
            frame.text(x + 5.0, y + 4.0, 16.0, name.get(..1).unwrap_or("?"), TITLE);
            if hovered {
                frame.tooltip(&[(name, TITLE)]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_items_in_one_place_fill_a_grid() {
        let raw = r#"{"categories":[{"id":"a","title":"A","width":9,"height":9,"catalysts":[],
            "recipes":[["r",0,[[63,0,"input",0],[0,0,"output",0],[0,0,"output",0],
                [0,0,"output",0],[0,0,"output",0],[0,0,"output",0]]]]}],
            "ingredients":[[["minecraft:coal",1]]],"drawings":[]}"#;
        let table = recipe_table::for_tests(raw);
        let slots = &table.recipe(0).unwrap().slots;
        let other = [63.0, 0.0];
        let boxes = vec![other, [1.0, 21.0], [19.0, 21.0]];
        let grid = Grid::new(slots, || Some(boxes)).unwrap();
        assert_eq!((grid.first, grid.count, grid.columns), (1, 5, 2));
        assert_eq!(grid.boxes.len(), 2);
        assert_eq!(grid.hidden_rows(), 2);
        // One box, or none recorded: they take turns.
        for boxes in [Some(vec![other, [1.0, 1.0]]), Some(Vec::new()), None] {
            assert!(Grid::new(slots, || boxes).is_none());
        }
    }
}
