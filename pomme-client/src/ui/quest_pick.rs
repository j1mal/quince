//! Waybound's window for choosing an item: all there are, those the player
//! carries and those chosen before. Laid out as the mod's `CreatorCatalog`.

use pomme_item::ItemStackData;

use super::common::WHITE;
use super::mod_screens::{Frame, GRAY};
use super::quest_board::paint::{Face, INK, RULE, Rect, Sign, button, button_width, line, panel};
use super::quest_board::t;
use super::text_edit::TextFieldState;
use crate::recipe_table::{self, RecipeTable};
use crate::renderer::pipelines::menu_overlay::SpriteId;

const EDGE: f32 = 12.0;
const CELL: f32 = 22.0;
const MAX_QUERY: usize = 128;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Search,
    Carried,
    Recent,
}

const TABS: [(Tab, &str); 3] = [
    (Tab::Search, "ui.search"),
    (Tab::Carried, "ui.inventory"),
    (Tab::Recent, "ui.recent"),
];

/// What the player did in a frame.
pub enum Picked {
    Nothing,
    Left,
    /// An item, by its name in this client.
    Item(String),
}

pub struct Picker {
    /// For the reward, not for what is wanted.
    pub reward: bool,
    pub carried: Vec<ItemStackData>,
    tab: Tab,
    search: TextFieldState,
    /// What was found last, and for what.
    found: Option<(Query, Vec<ItemStackData>)>,
    /// The first row on show.
    row: usize,
    dragging: bool,
}

/// All that what is found hangs on.
#[derive(PartialEq)]
struct Query {
    tab: Tab,
    text: String,
    /// Whether the pack's items are read yet.
    ready: bool,
    carried: Vec<ItemStackData>,
}

/// An item's words for the search: its name, and what it is called.
fn words(stack: &ItemStackData) -> (String, String) {
    let id = stack.kind.to_str().to_owned();
    (
        crate::lang::item_display_name(stack.kind).to_lowercase(),
        id,
    )
}

/// The better ones first: the very name, then those that start with it.
fn rank((name, id): &(String, String), query: &str) -> u8 {
    let path = id.split_once(':').map_or(&**id, |(_, path)| path);
    if name == query || path == query {
        0
    } else if name.starts_with(query) || path.starts_with(query) {
        1
    } else {
        2
    }
}

/// `query`'s words are in the name or the id; `@` asks for a mod.
fn fits((name, id): &(String, String), query: &str) -> bool {
    query
        .split_whitespace()
        .all(|word| match word.strip_prefix('@') {
            Some(space) => id.split(':').next().is_some_and(|own| own.contains(space)),
            None => name.contains(word) || id.contains(word),
        })
}

/// How far the rows can go up.
fn furthest(count: usize, columns: usize, rows: usize) -> usize {
    count.div_ceil(columns.max(1)).saturating_sub(rows)
}

impl Picker {
    pub fn new(reward: bool) -> Self {
        Self {
            reward,
            carried: Vec::new(),
            // What one pays with is at hand.
            tab: if reward { Tab::Carried } else { Tab::Search },
            search: TextFieldState::new(MAX_QUERY),
            found: None,
            row: 0,
            dragging: false,
        }
    }

    fn find(&self, table: Option<&RecipeTable>, recent: &[String]) -> Vec<ItemStackData> {
        let query = self.search.value().trim().to_lowercase();
        let mut found: Vec<ItemStackData> = match (self.tab, table) {
            // The table has its words at hand for a whole pack.
            (Tab::Search, Some(table)) => {
                let found = table.search(&query).into_iter();
                let mut found: Vec<_> = found.map(|at| table.items[at].stack.clone()).collect();
                // As Minecraft's ids are: by their paths first.
                found.sort_by_cached_key(|stack| {
                    let name = recipe_table::old_name(stack.kind.to_str());
                    let (space, path) = name.split_once(':').unwrap_or_default();
                    (path.to_owned(), space.to_owned())
                });
                found
            }
            (Tab::Search, None) => Vec::new(),
            // Without their numbers, as the mod draws them.
            (Tab::Carried, _) => {
                let one = |stack: &ItemStackData| ItemStackData {
                    count: 1,
                    ..stack.clone()
                };
                self.carried.iter().map(one).collect()
            }
            (Tab::Recent, _) => {
                let known = |name: &String| super::mod_screens::stack(name, 1);
                recent.iter().filter_map(known).collect()
            }
        };
        if !query.is_empty() {
            if self.tab != Tab::Search {
                found.retain(|stack| fits(&words(stack), &query));
            }
            found.sort_by_cached_key(|stack| rank(&words(stack), &query));
        }
        found
    }

    pub fn build(&mut self, frame: &mut Frame, recent: &[String]) -> Picked {
        let (sw, sh) = (frame.w.ceil(), frame.h.ceil());
        let (w, h) = (sw - 24.0, sh - 16.0);
        let (left, top) = (12.0, 8.0);
        panel(frame, [left, top, w, h]);
        let (x, wide) = (left + EDGE, w - 2.0 * EDGE);
        let title = match self.reward {
            true => t("job.reward", &[]),
            false => t("ui.choose_item_or_block", &[]),
        };
        line(frame, (x, top + 12.0), wide, &title, 1.0, false);

        let (mut at, mut y) = (x, top + 32.0);
        let most = ((wide - 8.0) / 3.0).floor().min(96.0);
        for (tab, label) in TABS {
            let label = t(label, &[]);
            let long = button_width(frame, &label, most, false);
            let chosen = tab == self.tab;
            let look = if chosen { Face::Chosen } else { Face::Plain };
            if button(frame, [at, y, long, 20.0], &label, look, true) && !chosen {
                self.tab = tab;
                self.search.clear();
                self.row = 0;
            }
            at += long + 4.0;
        }
        if x + wide - at < 140.0 {
            (at, y) = (x, y + 24.0);
        }
        let hint = t("ui.picker_filter_hint", &[]);
        let before = self.search.value().to_owned();
        let field = [at, y, x + wide - at, 20.0];
        super::waystones::field_of(frame, field, &mut self.search, &hint, true);
        if self.search.value() != before {
            self.row = 0;
        }
        y += 24.0;

        let table = recipe_table::get();
        let query = Query {
            tab: self.tab,
            text: self.search.value().to_owned(),
            ready: table.is_some(),
            carried: self.carried.clone(),
        };
        let found = match self.found.take() {
            Some((last, found)) if last == query => found,
            _ => self.find(table, recent),
        };
        let columns = (((wide - 8.0) / CELL).floor() as usize).max(1);
        let rows = (((top + h - 36.0 - y) / CELL).floor() as usize).max(1);
        let tall = rows as f32 * CELL;
        let far = furthest(found.len(), columns, rows);
        self.scroll(frame, [x, y, wide, tall], far);
        let mut picked = Picked::Nothing;
        let shown = found.iter().skip(self.row * columns).take(rows * columns);
        for (at, stack) in shown.enumerate() {
            let cell = [
                x + (at % columns) as f32 * CELL,
                y + (at / columns) as f32 * CELL,
                20.0,
                20.0,
            ];
            if slot(frame, cell, stack) {
                picked = Picked::Item(stack.kind.to_str().to_owned());
            }
        }
        if found.is_empty() {
            line(
                frame,
                (x, y + 6.0),
                wide,
                &t("ui.no_matching_items", &[]),
                1.0,
                false,
            );
        }
        if far > 0 {
            let long = (tall * rows as f32 / (far + rows) as f32).floor().max(8.0);
            let bar = x + wide - 4.0;
            frame.rect([bar, y, 3.0, tall], RULE);
            let down = ((tall - long) * self.row as f32 / far as f32).floor();
            frame.rect([bar, y + down, 3.0, long], INK);
        }
        self.found = Some((query, found));
        let back = t("ui.back", &[]);
        let long = button_width(frame, &back, wide, true);
        let foot = [x, top + h - 30.0, long, 20.0];
        if button(frame, foot, &back, Face::Sign(Sign::Back), true) {
            return Picked::Left;
        }
        picked
    }

    fn scroll(&mut self, frame: &mut Frame, [x, y, w, h]: Rect, far: usize) {
        self.row = self.row.min(far);
        let pointer = frame.pointer;
        if pointer.scroll != 0.0 && frame.hovers([x, y, w, h]) {
            self.row = match pointer.scroll > 0.0 {
                true => self.row.saturating_sub(1),
                false => (self.row + 1).min(far),
            };
        }
        self.dragging &= pointer.held;
        if far > 0 && frame.clicks([x + w - 8.0, y, 10.0, h]) {
            self.dragging = true;
        }
        if self.dragging {
            let down = ((pointer.at.1 - y) / (h - 1.0).max(1.0)).clamp(0.0, 1.0);
            self.row = (down * far as f32).round() as usize;
        }
    }
}

/// An item in its slot; true when clicked.
fn slot(frame: &mut Frame, rect: Rect, stack: &ItemStackData) -> bool {
    let [x, y, ..] = rect;
    // The first slot of the inventory's picture.
    let uv = [7.0 / 176.0, 83.0 / 166.0, 25.0 / 176.0, 101.0 / 166.0];
    frame.picture(SpriteId::InventoryBackground, rect, uv);
    frame.icon(x + 2.0, y + 2.0, 16.0, stack);
    if frame.hovers(rect) {
        frame.rect([x + 1.0, y + 1.0, 18.0, 18.0], [1.0, 1.0, 1.0, 0.25]);
        let name = crate::lang::item_display_name(stack.kind);
        let id = recipe_table::old_name(stack.kind.to_str());
        frame.tooltip(&[(&name, WHITE), (&id, GRAY)]);
    }
    frame.clicks(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_or_its_mod_is_found() {
        let stone = (
            "polished stone".to_owned(),
            "create:stone_polished".to_owned(),
        );
        assert!(fits(&stone, "stone pol") && fits(&stone, "@create stone"));
        assert!(!fits(&stone, "@minecraft") && !fits(&stone, "iron"));
        assert_eq!(rank(&stone, "polished stone"), 0);
        assert_eq!(rank(&stone, "stone"), 1);
        assert_eq!(rank(&stone, "ished"), 2);
    }

    #[test]
    fn the_last_rows_stay_on_show() {
        assert_eq!(furthest(0, 10, 4), 0);
        assert_eq!(furthest(40, 10, 4), 0);
        assert_eq!(furthest(41, 10, 4), 1);
        assert_eq!(furthest(5, 0, 1), 4);
    }
}
