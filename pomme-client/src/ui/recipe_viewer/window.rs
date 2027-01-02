//! Where JEI 15.75 puts its recipe window and what is in it, in GUI units.

type Rect = [f32; 4];

const WIDTH: f32 = 198.0;
const MAX_HEIGHT: f32 = 350.0;
/// Around what is in the window.
const EDGE: f32 = 6.0;
pub const BUTTON: f32 = 13.0;
pub const TAB: f32 = 24.0;
/// From the top to the recipes: two rows of buttons.
const HEAD: f32 = 32.0;
/// A recipe's box goes this far around it.
pub const BOX: f32 = 4.0;
/// Between two recipes, at least.
const GAP: f32 = 4.0;
const MAX_COLUMNS: usize = 2;
/// The buttons beside a recipe, with what is before them.
const SIDE: f32 = BUTTON + 2.0;
/// The buttons for the order of recipes, lower left.
const OPTIONS: f32 = 44.0;

/// Where those go beside the window's `area`.
pub fn options([x, y, _, h]: Rect) -> Rect {
    [x - 22.0, y + h - OPTIONS, 28.0, OPTIONS]
}

pub struct Window {
    pub area: Rect,
    /// The same before it is made wide enough; the buttons stay where they
    /// were.
    ideal: Rect,
    rows: usize,
    columns: usize,
    recipe: [f32; 2],
    /// The box and what is beside it.
    whole: f32,
}

impl Window {
    /// For recipes of that size, in a screen of that size.
    pub fn new([w, h]: [f32; 2], [recipe_w, recipe_h]: [f32; 2], beside: bool) -> Self {
        // 1.20.1 rounds a screen's size up.
        let (w, h) = (w.ceil(), h.ceil());
        let room = (h - 58.0).max(175.0);
        let height = room.min(MAX_HEIGHT);
        let top = 45.0 + ((room - height) / 2.0).floor();
        let ideal = [((w - WIDTH) / 2.0).floor(), top, WIDTH, height];
        let recipe = [recipe_w + 2.0 * BOX, recipe_h + 2.0 * BOX];
        let whole = recipe[0] + if beside { SIDE } else { 0.0 };
        let wide = whole.max(WIDTH - 2.0 * EDGE) + 2.0 * EDGE;
        let fits = |room: f32, size: f32| ((room + GAP) / (size + GAP)).floor().max(1.0) as usize;
        let room = [WIDTH - 2.0 * EDGE, height - HEAD - EDGE - 2.0];
        Self {
            area: [((w - wide) / 2.0).floor(), top, wide, height],
            ideal,
            rows: fits(room[1], recipe[1]),
            columns: fits(room[0], whole).min(MAX_COLUMNS),
            recipe,
            whole,
        }
    }

    pub fn per_page(&self) -> usize {
        self.rows * self.columns
    }

    /// The box of the recipe at `place` on its page.
    pub fn recipe(&self, place: usize) -> Rect {
        let [x, y, w, h] = self.area;
        let (x, y) = (x + EDGE, y + HEAD + 2.0);
        let (w, h) = (w - 2.0 * EDGE, h - HEAD - EDGE - 2.0);
        let [recipe_w, recipe_h] = self.recipe;
        let (rows, columns) = (self.rows as f32, self.columns as f32);
        let column = ((w - (columns - 1.0) * GAP) / columns).floor();
        let (at, row) = ((place % self.columns) as f32, (place / self.columns) as f32);
        let left = x + at * (column + GAP);
        // In the middle without its buttons, if they still fit.
        let middle = column >= recipe_w + 2.0 * (self.whole - recipe_w);
        let taken = if middle { recipe_w } else { self.whole };
        let space = ((h.max(recipe_h) - rows * recipe_h) / (rows + 1.0)).floor();
        [
            left + ((column - taken) / 2.0).floor(),
            y + space + row * (recipe_h + space),
            recipe_w,
            recipe_h,
        ]
    }

    /// A button beside that box, from the lowest up, then in the next column.
    pub fn beside([x, y, w, h]: Rect, button: usize) -> Rect {
        let step = BUTTON + 2.0;
        let rows = (((h + 2.0) / step) as usize).max(1);
        let (column, row) = ((button / rows) as f32, (button % rows) as f32);
        [
            x + w + 2.0 + column * step,
            y + h - BUTTON - row * step,
            BUTTON,
            BUTTON,
        ]
    }

    /// The buttons back and on, of the categories (0) or the pages (1).
    pub fn turn(&self, row: usize) -> [Rect; 2] {
        let [x, y, w, _] = self.ideal;
        let y = y + 4.0 + row as f32 * (BUTTON + 2.0);
        [x + EDGE, x + w - EDGE - BUTTON].map(|x| [x, y, BUTTON, BUTTON])
    }

    /// Between those.
    pub fn title(&self, row: usize) -> Rect {
        let [[x, y, w, h], [end, ..]] = self.turn(row);
        [x + w, y, end - x - w, h]
    }

    pub fn tabs_per_page(&self) -> usize {
        ((WIDTH - 4.0) / TAB) as usize
    }

    pub fn tab(&self, place: usize) -> Rect {
        let [x, y, ..] = self.ideal;
        [x + 2.0 + place as f32 * TAB, y - 21.0, TAB, TAB]
    }

    /// The buttons back and on above the tabs, for when there are too many.
    pub fn turn_tabs(&self, tabs: usize) -> [Rect; 2] {
        let [x, y, ..] = self.tab(0);
        let end = x + tabs.min(self.tabs_per_page()) as f32 * TAB;
        [x, end - 20.0].map(|x| [x, y - 22.0, 20.0, 20.0])
    }

    /// The panel of what makes the recipes, left of the window, and how many
    /// go under each other.
    pub fn catalysts(&self, count: usize) -> (Rect, usize) {
        let [x, y, _, h] = self.area;
        let room = h - OPTIONS - 8.0;
        let most = (((room - 12.0) / 16.0) as usize).max(1);
        let columns = count.div_ceil(most).max(1);
        let rows = count.div_ceil(columns);
        let w = 12.0 + columns as f32 * 16.0;
        let h = 12.0 + rows as f32 * 16.0;
        ([x - w + 6.0, y, w, h], rows.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read off the real client, at 1280 by 720 and GUI scale 3.
    #[test]
    fn crafting_goes_where_jei_has_it() {
        let window = Window::new([426.67, 240.0], [116.0, 54.0], true);
        assert_eq!(window.area, [114.0, 45.0, 198.0, 182.0]);
        assert_eq!(window.per_page(), 2);
        assert_eq!(window.recipe(0), [151.0, 85.0, 124.0, 62.0]);
        assert_eq!(window.recipe(1), [151.0, 153.0, 124.0, 62.0]);
        assert_eq!(
            Window::beside(window.recipe(0), 0),
            [277.0, 134.0, 13.0, 13.0]
        );
        assert_eq!(
            window.turn(0),
            [[120.0, 49.0, 13.0, 13.0], [293.0, 49.0, 13.0, 13.0]]
        );
        assert_eq!(window.turn(1)[0][1], 64.0);
        assert_eq!(window.tab(1), [140.0, 24.0, 24.0, 24.0]);
        assert_eq!(window.tabs_per_page(), 8);
        assert_eq!(window.catalysts(1), ([92.0, 45.0, 28.0, 28.0], 1));
        assert_eq!(window.catalysts(4), ([92.0, 45.0, 28.0, 76.0], 4));
    }

    #[test]
    fn narrow_recipes_take_two_columns_and_wide_ones_widen_the_window() {
        let narrow = Window::new([426.67, 240.0], [61.0, 43.0], false);
        assert_eq!(narrow.per_page(), 4);
        assert!(narrow.recipe(1)[0] > narrow.recipe(0)[0] + 69.0);
        assert_eq!(narrow.recipe(2)[0], narrow.recipe(0)[0]);
        let wide = Window::new([426.67, 240.0], [200.0, 300.0], false);
        assert_eq!(wide.area[2], 220.0);
        assert_eq!(wide.per_page(), 1);
        assert_eq!(wide.recipe(0)[1], wide.area[1] + 34.0);
        assert_eq!(wide.turn(0), narrow.turn(0));
    }

    #[test]
    fn a_tall_screen_leaves_room_above() {
        let window = Window::new([640.0, 500.0], [116.0, 54.0], true);
        assert_eq!(window.area[1], 91.0);
        assert_eq!(window.area[3], 350.0);
    }
}
