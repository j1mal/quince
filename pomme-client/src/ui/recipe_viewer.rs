//! The recipe viewer: what makes an item and what it is used for, from the
//! pack's own recordings of JEI, and the searchable list of items beside an
//! inventory.

use std::sync::LazyLock;
use std::time::Instant;

use pomme_item::ItemStackData;
use pomme_registry::builtin::ItemKind;

use super::mod_screens::{Action, Frame, GRAY, TITLE, YELLOW};
use super::text_edit::{SystemClipboard, TextFieldState, TextInputEvent};
use crate::player::recipe_fill::{self, Bench};
use crate::recipe_table::{self, Ingredient, RecipeTable, Role, Slot};

const PANEL: [f32; 4] = [0.16, 0.17, 0.2, 0.97];
const BORDER: [f32; 4] = [0.45, 0.47, 0.55, 1.0];
const CELL: [f32; 4] = [0.08, 0.08, 0.1, 1.0];
/// The most recent pages Backspace goes back through.
const MAX_BACK: usize = 64;

struct Page {
    kind: ItemKind,
    uses: bool,
    /// The categories with a recipe about it, and those recipes.
    found: Vec<(usize, Vec<u32>)>,
    tab: usize,
    first: usize,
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

pub struct RecipeViewer {
    /// The list shows without a search too, where a mod hides it.
    list_shown: bool,
    pages: Vec<Page>,
    /// For the turn of a slot's alternatives.
    opened: Instant,
    search: TextFieldState,
    typing: bool,
    /// What the search found, for the text it was run on.
    found: Option<(String, Vec<usize>)>,
    list_page: usize,
}

impl Default for RecipeViewer {
    fn default() -> Self {
        Self {
            list_shown: false,
            pages: Vec::new(),
            opened: Instant::now(),
            search: TextFieldState::new(64),
            typing: false,
            found: None,
            list_page: 0,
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
        let found = table.about(kind, uses);
        if found.is_empty() {
            return;
        }
        if self.pages.len() >= MAX_BACK {
            self.pages.remove(0);
        }
        self.typing = false;
        self.pages.push(Page {
            kind,
            uses,
            found,
            tab: 0,
            first: 0,
        });
    }

    pub fn build(&mut self, frame: &mut Frame, bench: Option<&Bench>, actions: &mut Vec<Action>) {
        let Some(table) = recipe_table::get() else {
            return;
        };
        let turn = self.opened.elapsed().as_secs() as usize;
        let Some(page) = self.pages.last_mut() else {
            return;
        };
        let Some((category, recipes)) = page.found.get(page.tab) else {
            return;
        };
        let category = &table.categories[*category];
        let w = (category.width + 48.0).max(196.0).min(frame.w);
        let (x, top) = (((frame.w - w) / 2.0).floor(), 6.0);
        let h = frame.h - 12.0;
        frame.panel([x, top, w, h], PANEL, BORDER);

        // The categories, then what the page is about.
        let tabs = page.found.len();
        let mut tab = page.tab;
        if frame.button([x + 4.0, top + 4.0, 16.0, 16.0], "<", tabs > 1) {
            tab = (tab + tabs - 1) % tabs;
        }
        if frame.button([x + w - 20.0, top + 4.0, 16.0, 16.0], ">", tabs > 1) {
            tab = (tab + 1) % tabs;
        }
        let title = format!("{} ({}/{tabs})", category.title, page.tab + 1);
        frame.text(x + 25.0, top + 8.0, w - 50.0, &title, TITLE);
        let about = ItemStackData::new(page.kind, 1);
        frame.item(x + 4.0, top + 24.0, &about);
        let verb = if page.uses { "Uses of" } else { "Recipes for" };
        let line = format!("{verb} {}", super::common::item_display_name(&about));
        frame.text(x + 25.0, top + 28.0, w - 50.0, &line, GRAY);

        // What makes them.
        let mut y = top + 44.0;
        if !category.catalysts.is_empty() {
            frame.text(x + 6.0, y + 4.0, 44.0, "Made in", GRAY);
            for (index, catalyst) in category.catalysts.iter().take(8).enumerate() {
                let at = (x + 50.0 + index as f32 * 18.0, y);
                if at.0 + 18.0 < x + w {
                    ingredient(frame, at, catalyst, None);
                }
            }
            y += 20.0;
        }

        let foot = top + h - 22.0;
        let row = category.height + 10.0;
        let fits = (((foot - y) / row) as usize).max(1);
        let pages = recipes.len().div_ceil(fits);
        let mut first = page.first.min(recipes.len() - 1) / fits;
        let scrolled = frame.hovers([x, top, w, h]) && frame.pointer.scroll != 0.0;
        let turned = if scrolled {
            -frame.pointer.scroll.signum()
        } else {
            0.0
        };
        if frame.button([x + 4.0, foot, 16.0, 16.0], "<", pages > 1) || turned < 0.0 {
            first = (first + pages - 1) % pages;
        }
        if frame.button([x + w - 20.0, foot, 16.0, 16.0], ">", pages > 1) || turned > 0.0 {
            first = (first + 1) % pages;
        }
        let count = format!("Page {} of {pages}", first + 1);
        frame.text(x + w / 2.0 - 30.0, foot + 4.0, 100.0, &count, GRAY);
        let crafting = category.id == "minecraft:crafting";
        let body = [x + 1.0, y - 1.0, w - 2.0, foot - y];
        frame.clipped(body, |frame| {
            for &place in recipes.iter().skip(first * fits).take(fits) {
                let Some(recipe) = table.recipe(place) else {
                    continue;
                };
                let left = (x + (w - category.width) / 2.0).floor();
                frame.rect(
                    [left - 5.0, y - 1.0, category.width + 10.0, row - 3.0],
                    CELL,
                );
                draw_recipe(frame, table, (left, y + 2.0), recipe, turn);
                if let Some(bench) = bench.filter(|_| crafting) {
                    let grid = recipe_table::crafting_grid(table, recipe);
                    let ready = recipe_fill::clicks(bench, &grid).is_some();
                    let button = [left + category.width + 7.0, y + 38.0, 14.0, 14.0];
                    if frame.button(button, "+", ready) {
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
                y += row;
            }
        });
        page.first = first * fits;
        if tab != page.tab {
            page.tab = tab;
            page.first = 0;
        }
    }

    /// The items beside a screen whose panel is `panel_w` wide, clear of what
    /// is `taken` by it; true when it has the pointer.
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
        let left = (frame.w + panel_w) / 2.0 + 6.0;
        let columns = ((frame.w - left - 2.0) / 18.0).floor().min(9.0);
        if columns < 3.0 {
            self.typing = false;
            return false;
        }
        let w = columns * 18.0;
        let x = frame.w - w - 2.0;
        let search = [x, frame.h - 18.0, w, 16.0];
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
            self.found = Some((query.to_owned(), table.search(query)));
            self.list_page = 0;
        }
        let area = [x, 0.0, w + 2.0, frame.h];
        if let Some(hidden) = HIDDEN.as_ref()
            && self.hides(frame, hidden, [x, w])
        {
            self.search_field(frame, search);
            return frame.hovers(search);
        }

        let found = self.found.as_ref().map_or(&[][..], |(_, found)| found);
        let [top, nav_x] = head([x, w], taken);
        let rows = ((frame.h - 38.0 - top) / 18.0).floor().max(1.0);
        let cells = (0..(rows * columns) as usize).map(|index| {
            let column = (index % columns as usize) as f32;
            let row = (index / columns as usize) as f32;
            [x + column * 18.0, top + 17.0 + row * 18.0, 18.0, 18.0]
        });
        let free = |cell: &[f32; 4]| !taken.iter().any(|&area| meet(*cell, area));
        let cells = cells.filter(free).collect::<Vec<_>>();
        let fits = cells.len();
        if fits == 0 {
            self.typing = false;
            return false;
        }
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
        if frame.button([nav_x, top, 14.0, 14.0], "<", pages > 1) {
            self.list_page = (self.list_page + pages - 1) % pages;
        }
        if frame.button([x + w - 14.0, top, 14.0, 14.0], ">", pages > 1) {
            self.list_page = (self.list_page + 1) % pages;
        }
        let page = self.list_page.min(pages - 1);
        let label = format!("{}/{pages}", page + 1);
        let label_w = width(&label);
        let label_x = nav_x + (x + w - nav_x - label_w) / 2.0;
        frame.text(label_x, top + 3.0, w, &label, TITLE);

        for (&item, [x, y, ..]) in found.iter().skip(page * fits).zip(cells) {
            frame.item(x + 1.0, y + 1.0, &table.items[item].stack);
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
        let border = if self.typing { YELLOW } else { BORDER };
        frame.panel(search, [0.0, 0.0, 0.0, 1.0], border);
        let text = self.search.value();
        // JEI's own says nothing while it is empty.
        let caret = if self.typing { "_" } else { "" };
        let text = format!("{text}{caret}");
        frame.text(x + 4.0, search[1] + 4.0, w - 8.0, &text, TITLE);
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

fn meet(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..2).all(|at| a[at] < b[at] + b[at + 2] && b[at] < a[at] + a[at + 2])
}

/// Where the row with the list's page buttons goes, in the `w` from `x`: its
/// top, and how far left it starts. It is as high up as there is room.
fn head([x, w]: [f32; 2], taken: &[[f32; 4]]) -> [f32; 2] {
    const TOP: f32 = 2.0;
    const ROOM: f32 = 70.0;
    let starts = |top: f32| {
        let row = [x, top, w, 14.0];
        let beside = taken.iter().filter(|&&area| meet(row, area));
        beside.fold(x, |left, area| left.max(area[0] + area[2] + 1.0))
    };
    let mut tops: Vec<f32> = taken.iter().map(|area| area[1] + area[3]).collect();
    tops.retain(|&top| top > TOP);
    tops.push(TOP);
    tops.sort_by(f32::total_cmp);
    let fits = tops
        .into_iter()
        .map(|top| [top, starts(top)])
        .find(|[_, left]| x + w - left >= ROOM.min(w));
    fits.filter(|[top, _]| *top < 100.0).unwrap_or([TOP, x])
}

fn draw_recipe(
    frame: &mut Frame,
    table: &RecipeTable,
    (left, top): (f32, f32),
    recipe: &recipe_table::Recipe,
    turn: usize,
) {
    for text in table.texts(recipe) {
        // Recorded for a light background, so in one colour that shows here.
        frame.text(left + text.x, top + text.y, 400.0, &text.text, GRAY);
    }
    let same = |a: &Slot, b: &Slot| a.x == b.x && a.y == b.y && a.role == b.role;
    let mut at = 0;
    while let Some(slot) = recipe.slots.get(at) {
        // Slots in one place take turns, as in the lists some mods scroll.
        let run = recipe.slots[at..]
            .iter()
            .take_while(|other| same(slot, other))
            .count();
        let slot = &recipe.slots[at + turn % run];
        at += run;
        let place = (left + slot.x, top + slot.y);
        let edge = match slot.role {
            Role::Output => YELLOW,
            _ => BORDER,
        };
        frame.panel([place.0 - 1.0, place.1 - 1.0, 18.0, 18.0], PANEL, edge);
        let options = table.options(slot);
        if let Some(option) = options.get(turn % options.len().max(1)) {
            let note = match (run, options.len()) {
                (1, 1) => None,
                (1, n) => Some(format!("Any of {n} items")),
                (n, _) => Some(format!("One of {n}")),
            };
            ingredient(frame, place, option, note.as_deref());
        }
    }
}

/// One ingredient, with `note` under its name.
fn ingredient(frame: &mut Frame, (x, y): (f32, f32), option: &Ingredient, note: Option<&str>) {
    let rect = [x, y, 16.0, 16.0];
    let hovered = frame.hovers(rect);
    match option {
        Ingredient::Item { stack, tag } => {
            frame.item(x, y, stack);
            if hovered {
                frame.add_tooltip(note.into_iter().chain(tag.as_deref()), GRAY);
            }
        }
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
    fn the_list_starts_where_there_is_room() {
        let list = [400.0, 160.0];
        assert_eq!(head(list, &[]), [2.0, 400.0]);
        // Beside what is there, or below it if that is too wide.
        let narrow = [380.0, 0.0, 40.0, 300.0];
        assert_eq!(head(list, &[narrow]), [2.0, 421.0]);
        assert_eq!(
            head(list, &[narrow, [380.0, 0.0, 170.0, 20.0]]),
            [20.0, 421.0]
        );
        // No room at all.
        assert_eq!(head(list, &[[0.0, 0.0, 900.0, 900.0]]), [2.0, 400.0]);
        assert!(!meet([0.0, 0.0, 18.0, 18.0], [18.0, 0.0, 5.0, 5.0]));
    }
}
