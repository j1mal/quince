//! JEI's own look for the recipe window, from its pictures in the pack. An
//! older JEI named those differently; then the parts are plain.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_item::ItemStackData;

use super::window::{TAB, Window};
use super::{Ingredient, Page, RecipeTable};
use crate::recipe_table::{Category, Icon, Picture};
use crate::renderer::pipelines::menu_overlay::SpriteId;
use crate::resources::ResourceId;
use crate::ui::mod_screens::{Frame, TITLE};

type Rect = [f32; 4];

/// A pack says how big its pictures are.
const MOST_TILES: f32 = 32.0;

/// A picture whose edges keep their size: left, right, top and bottom.
pub struct Look {
    name: &'static str,
    size: [f32; 2],
    edges: [f32; 4],
    /// What stands in for it.
    plain: [f32; 4],
}

const fn look(name: &'static str, size: f32, edges: [f32; 4], plain: f32) -> Look {
    Look {
        name,
        size: [size, size],
        edges,
        plain: [plain, plain, plain, 1.0],
    }
}

pub const WINDOW: Look = look("gui_background", 64.0, [16.0; 4], 0.776);
pub const RECIPE: Look = look("single_recipe_background", 64.0, [16.0; 4], 0.8);
pub const CATALYSTS: Look = look("catalyst_tab", 28.0, [8.0, 9.0, 8.0, 8.0], 0.776);
pub const CATALYST_SLOTS: Look = look("recipe_catalyst_slot_background", 18.0, [4.0; 4], 0.545);
pub const SLOT: Look = look("slot", 18.0, [1.0; 4], 0.545);
const TAB_ON: Look = look("tab_selected", 24.0, [0.0; 4], 0.776);
const TAB_OFF: Look = look("tab_unselected", 24.0, [0.0; 4], 0.545);
const BUTTON_ON: Look = look("button_enabled", 20.0, [6.0; 4], 0.545);
const BUTTON_OVER: Look = look("button_highlight", 20.0, [6.0; 4], 0.65);
const BUTTON_DOWN: Look = look("button_pressed", 20.0, [6.0; 4], 0.4);
const BUTTON_DOWN_OVER: Look = look("button_pressed_highlight", 20.0, [6.0; 4], 0.5);
/// Behind the buttons for the order of recipes.
pub const OPTIONS: Look = look("recipe_options_tab", 28.0, [8.0, 9.0, 8.0, 8.0], 0.776);
const BUTTON_OFF: Look = look("button_disabled", 20.0, [6.0; 4], 0.3);

/// The knob of a grid's scroll bar, and what it slides on.
const SCROLLED: &str = "scrollbar_marker";
const SCROLL_BACK: &str = "scrollbar_background";

/// Besides those.
const ICONS: [&str; 10] = [
    "icons/recipe_bookmark",
    "icons/bookmark_button_enabled",
    "icons/bookmark_button_disabled",
    "icons/bookmarks_first",
    "icons/craftable_first",
    SCROLLED,
    SCROLL_BACK,
    "icons/arrow_next",
    "icons/arrow_previous",
    "icons/recipe_transfer",
];

/// The sign of a button nobody points at.
const SIGN: [f32; 4] = [0.878, 0.878, 0.878, 1.0];
/// The sign of a button that can't be pressed.
const DIM: [f32; 4] = [0.627, 0.627, 0.627, 1.0];
/// Behind the title and the page number.
const STRIP: [f32; 4] = [0.0, 0.0, 0.0, 0.188];
pub const TEXT: [f32; 4] = [0.25, 0.25, 0.25, 1.0];
/// For a category with nothing to show on its tab.
const LETTERS: [f32; 4] = [0.878, 0.878, 0.878, 1.0];

fn names() -> impl Iterator<Item = &'static str> {
    let looks = [
        &WINDOW,
        &RECIPE,
        &CATALYSTS,
        &CATALYST_SLOTS,
        &SLOT,
        &TAB_ON,
        &TAB_OFF,
        &BUTTON_ON,
        &BUTTON_OVER,
        &BUTTON_OFF,
        &BUTTON_DOWN,
        &BUTTON_DOWN_OVER,
        &OPTIONS,
    ];
    looks.into_iter().map(|look| look.name).chain(ICONS)
}

fn path(name: &str) -> String {
    format!("textures/gui/sprites/{name}.png")
}

/// Those of them the pack has.
pub fn textures() -> Vec<ResourceId> {
    let Some(pack) = pomme_modpack::active() else {
        return Vec::new();
    };
    let there = names().filter(|name| pack.resource(&format!("assets/jei/{}", path(name))).is_ok());
    there
        .filter_map(|name| ResourceId::from_parts("jei", &path(name)).ok())
        .collect()
}

fn sprite(name: &str) -> Option<SpriteId> {
    static KNOWN: LazyLock<HashMap<&str, SpriteId>> = LazyLock::new(|| {
        let find = |name| crate::ui::recorded_screen::texture(&format!("jei:{}", path(name)));
        names()
            .filter_map(|name| Some((name, find(name)?)))
            .collect()
    });
    KNOWN.get(name).copied()
}

/// `look` over all of `rect`, its edges as they are and the rest repeated.
pub fn frame(frame: &mut Frame, look: &Look, rect: Rect) {
    let Some(sprite) = sprite(look.name) else {
        frame.panel(rect, look.plain, [0.1, 0.1, 0.1, 1.0]);
        return;
    };
    stretched(frame, sprite, rect, look.edges, look.size);
}

fn stretched(frame: &mut Frame, sprite: SpriteId, rect: Rect, edges: [f32; 4], size: [f32; 2]) {
    let [x, y, w, h] = rect;
    let [left, right, top, bottom] = edges;
    let columns = tiles(parts(w, size[0], left, right), size[0]);
    let rows = tiles(parts(h, size[1], top, bottom), size[1]);
    for &[row, tall, v0, v1] in &rows {
        for &[column, wide, u0, u1] in &columns {
            if wide > 0.0 && tall > 0.0 {
                frame.picture(sprite, [x + column, y + row, wide, tall], [u0, v0, u1, v1]);
            }
        }
    }
}

/// The start edge, the middle and the end edge along one side: where each
/// starts, its length, and its part of the picture.
fn parts(length: f32, size: f32, start: f32, end: f32) -> [[f32; 4]; 3] {
    // One too small for both edges has less of each.
    let fit = (length / (start + end).max(1.0)).min(1.0);
    let (from, to) = ((start * fit).floor(), (end * fit).floor());
    [
        [0.0, from, 0.0, from / size],
        [from, length - from - to, start / size, 1.0 - end / size],
        [length - to, to, 1.0 - to / size, 1.0],
    ]
}

/// Those with the middle one repeated at its own size, the last cut off, as
/// `DrawableNineSliceTexture.drawTiled` does; stretched if it took too many.
fn tiles([first, middle, last]: [[f32; 4]; 3], size: f32) -> Vec<[f32; 4]> {
    let [from, length, start, end] = middle;
    let own = (end - start) * size;
    let count = (length / own).ceil();
    let mut all = vec![first];
    if own >= 1.0 && count <= MOST_TILES {
        for tile in 0..count as usize {
            let done = tile as f32 * own;
            let long = own.min(length - done);
            all.push([from + done, long, start, start + long / size]);
        }
    } else {
        all.push(middle);
    }
    all.push(last);
    all
}

/// A button with the picture `icon`, `size` wide, in its middle; true when
/// clicked.
pub fn button(frame: &mut Frame, rect: Rect, icon: &str, size: f32, enabled: bool) -> bool {
    let look = match enabled {
        false => &BUTTON_OFF,
        true if frame.hovers(rect) => &BUTTON_OVER,
        true => &BUTTON_ON,
    };
    let tint = if enabled { TITLE } else { DIM };
    sign(frame, look, rect, icon, size, tint);
    enabled && frame.clicks(rect)
}

/// The same for one that stays down while it is `on`.
pub fn toggle(frame: &mut Frame, rect: Rect, icon: &str, size: f32, on: bool) -> bool {
    let (look, tint) = match (on, frame.hovers(rect)) {
        (false, false) => (&BUTTON_ON, SIGN),
        (false, true) => (&BUTTON_OVER, TITLE),
        (true, false) => (&BUTTON_DOWN, SIGN),
        (true, true) => (&BUTTON_DOWN_OVER, TITLE),
    };
    sign(frame, look, rect, icon, size, tint);
    frame.clicks(rect)
}

fn sign(frame: &mut Frame, look: &Look, rect: Rect, icon: &str, size: f32, tint: [f32; 4]) {
    self::frame(frame, look, rect);
    let [x, y, w, h] = rect;
    // Down, its sign goes half a pixel along.
    let down = if look.name.starts_with("button_pressed") {
        0.5
    } else {
        0.0
    };
    let gs = frame.gs;
    let middle = |from: f32, room: f32| ((from + (room - size) / 2.0 + down) * gs).round() / gs;
    let at = [middle(x, w), middle(y, h), size, size];
    if let Some(icon) = sprite(&format!("icons/{icon}")) {
        frame.tinted(icon, at, [0.0, 0.0, 1.0, 1.0], tint);
    } else {
        let sign = match icon {
            "arrow_previous" => "<",
            "arrow_next" => ">",
            "recipe_bookmark" | "bookmarks_first" => "*",
            "bookmark_button_enabled" | "bookmark_button_disabled" => "*",
            _ => "+",
        };
        frame.centered(rect, sign, TITLE);
    }
}

/// The buttons back and on around `title`; which of `count` is shown next.
pub fn turn(
    frame: &mut Frame,
    window: &Window,
    row: usize,
    title: &str,
    (at, count): (usize, usize),
) -> usize {
    let [back, on] = window.turn(row);
    let strip = window.title(row);
    frame.rect(strip, STRIP);
    frame.centered(strip, title, TITLE);
    around(frame, [back, on], (at, count), 9.0)
}

pub fn around(
    frame: &mut Frame,
    [back, on]: [Rect; 2],
    (at, count): (usize, usize),
    size: f32,
) -> usize {
    let several = count > 1;
    let back = button(frame, back, "arrow_previous", size, several);
    let on = button(frame, on, "arrow_next", size, several);
    match (back, on) {
        (true, _) => (at + count - 1) % count,
        (_, true) => (at + 1) % count,
        _ => at,
    }
}

/// The categories along the top; the one clicked.
pub fn tabs(
    frame: &mut Frame,
    window: &Window,
    table: &RecipeTable,
    page: &mut Page,
    millis: u64,
) -> Option<usize> {
    let per_page = window.tabs_per_page();
    let pages = page.found.len().div_ceil(per_page);
    if pages > 1 {
        let [back, on] = window.turn_tabs(per_page);
        let between = [back[0], back[1], on[0] + on[2] - back[0], back[3]];
        frame.centered(between, &format!("{}/{pages}", page.tab_page + 1), TITLE);
        page.tab_page = around(frame, [back, on], (page.tab_page, pages), 9.0);
    }
    let mut clicked = None;
    let first = page.tab_page * per_page;
    let shown = page.found.iter().enumerate().skip(first).take(per_page);
    for (place, (tab, (category, _))) in shown.enumerate() {
        let rect = window.tab(place);
        let look = if tab == page.tab { &TAB_ON } else { &TAB_OFF };
        self::frame(frame, look, rect);
        let category = &table.categories[*category];
        let made_in = category
            .catalysts
            .iter()
            .find_map(|catalyst| match catalyst {
                Ingredient::Item { stack, .. } => Some(stack),
                Ingredient::Other(_) => None,
            });
        match (&category.icon, made_in) {
            (Some(icon), _) => draw_icon(frame, rect, icon, millis),
            (None, Some(stack)) => in_middle(frame, rect, stack),
            (None, None) => {
                let letters: String = category.title.chars().take(2).collect();
                frame.centered(rect, &letters, LETTERS);
            }
        }
        if frame.hovers(rect) {
            frame.tooltip(&[(&category.title, TITLE)]);
        }
        if frame.clicks(rect) {
            clicked = Some(tab);
        }
    }
    clicked
}

fn in_middle(frame: &mut Frame, [x, y, ..]: Rect, stack: &ItemStackData) {
    let edge = (TAB - 16.0) / 2.0;
    frame.icon(x + edge, y + edge, 16.0, stack);
}

fn draw_icon(frame: &mut Frame, rect: Rect, icon: &Icon, millis: u64) {
    let [x, y, w, h] = rect;
    let at = (
        x + ((w - icon.size[0]) / 2.0).floor(),
        y + ((h - icon.size[1]) / 2.0).floor(),
    );
    pictures(frame, at, &icon.drawing.images, false, millis, 0.0);
    if let Some(stack) = &icon.item {
        in_middle(frame, rect, stack);
    }
    pictures(frame, at, &icon.drawing.images, true, millis, 0.0);
}

/// What is on a category's tab, half as big.
pub fn small_icon(frame: &mut Frame, [x, y]: [f32; 2], category: &Category) {
    let made_in = || category.catalysts.iter().find_map(Ingredient::item);
    match &category.icon {
        Some(icon) => {
            for picture in &icon.drawing.images {
                if let Some(sprite) = picture.sprite {
                    let ([left, top, w, h], uv) = picture.at(0);
                    let rect = [x + left / 2.0, y + top / 2.0, w / 2.0, h / 2.0];
                    frame.picture(sprite, rect, uv);
                }
            }
            if let Some(stack) = &icon.item {
                frame.icon(x, y, 8.0, stack);
            }
        }
        None => {
            if let Some((stack, _)) = made_in() {
                frame.icon(x, y, 8.0, stack);
            }
        }
    }
}

/// The boxes of a grid in a recipe, as the places of items in them.
pub fn boxes(images: &[Picture]) -> Vec<[f32; 2]> {
    let slot = sprite(SLOT.name);
    let slots = images
        .iter()
        .filter(|image| slot.is_some() && image.sprite == slot);
    slots
        .map(|image| [image.rect[0] + 1.0, image.rect[1] + 1.0])
        .collect()
}

/// How far down a grid's knob goes.
fn travel(images: &[Picture]) -> f32 {
    let height = |name| {
        let wanted = sprite(name)?;
        let mut all = images.iter();
        Some(all.find(|image| image.sprite == Some(wanted))?.rect[3])
    };
    match (height(SCROLL_BACK), height(SCROLLED)) {
        (Some(back), Some(knob)) => (back - 2.0 - knob).max(0.0),
        _ => 0.0,
    }
}

/// What was recorded under the ingredients, or `over` them. `scrolled` is how
/// far a grid is, from 0 to 1.
pub fn pictures(
    frame: &mut Frame,
    at: (f32, f32),
    images: &[Picture],
    over: bool,
    millis: u64,
    scrolled: f32,
) {
    let knob = sprite(SCROLLED);
    let down = if scrolled > 0.0 {
        (travel(images) * scrolled).round()
    } else {
        0.0
    };
    for picture in images.iter().filter(|picture| picture.over == over) {
        let Some(sprite) = picture.sprite else {
            continue;
        };
        let ([x, mut y, w, h], uv) = picture.at(millis);
        if Some(sprite) == knob {
            y += down;
        }
        let rect = [at.0 + x, at.1 + y, w, h];
        if let Some([left, right, top, bottom, wide, tall]) = picture.edges {
            let size = [wide.max(1.0), tall.max(1.0)];
            stretched(frame, sprite, rect, [left, right, top, bottom], size);
        } else if w > 0.0 && h > 0.0 {
            frame.picture(sprite, rect, uv);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_keep_their_size() {
        let [start, middle, end] = parts(198.0, 64.0, 16.0, 16.0);
        assert_eq!(start, [0.0, 16.0, 0.0, 0.25]);
        assert_eq!(middle, [16.0, 166.0, 0.25, 0.75]);
        assert_eq!(end, [182.0, 16.0, 0.75, 1.0]);
    }

    #[test]
    fn the_middle_is_repeated() {
        let all = tiles(parts(88.0, 15.0, 2.0, 1.0), 15.0);
        // 85 pixels of 12 each: seven whole ones and one pixel.
        assert_eq!(all.len(), 10);
        assert_eq!(all[7][..2], [74.0, 12.0]);
        assert_eq!(all[8][..2], [86.0, 1.0]);
        assert!((all[8][3] - 3.0 / 15.0).abs() < 1.0e-6);
        assert_eq!(all[9][..2], [87.0, 1.0]);
        // None for no room, and one for a middle that is too small.
        assert_eq!(tiles(parts(20.0, 64.0, 16.0, 16.0), 64.0).len(), 2);
        assert_eq!(tiles(parts(5000.0, 3.0, 1.0, 1.0), 3.0).len(), 3);
        assert_eq!(tiles(parts(50.0, 2.0, 1.0, 1.0), 2.0).len(), 3);
    }

    #[test]
    fn a_small_one_shares_what_there_is() {
        let [start, middle, end] = parts(20.0, 64.0, 16.0, 16.0);
        assert_eq!((start[1], middle[1], end[1]), (10.0, 0.0, 10.0));
        assert_eq!(parts(24.0, 24.0, 0.0, 0.0)[1], [0.0, 24.0, 0.0, 1.0]);
    }
}
