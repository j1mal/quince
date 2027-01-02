//! Where JEI 15.75 puts its list of items beside a window: its
//! `IngredientListOverlayLayout` and `IngredientGridButtonNavigationLayout`,
//! with the settings it comes with.

/// The side of an item's place.
pub(super) const CELL: i32 = 18;
/// The height of the search box, and of the page buttons above the list.
pub(super) const ROW: i32 = 20;
const MARGIN: i32 = 6;
/// The page buttons' row with the room under it, or the search's over it.
const ROW_ROOM: i32 = ROW + 2;
const COLUMNS: std::ops::RangeInclusive<i32> = 2..=9;
const MAX_ROWS: i32 = 16;
/// How near to an item's place something may come before nothing goes there.
const CLEAR: i32 = 2;
/// The most things beside a window it looks for room around.
const MAX_AROUND: usize = 12;
/// Farther than any screen reaches.
const FAR: f32 = 100_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    fn right(self) -> i32 {
        self.x + self.w
    }

    fn bottom(self) -> i32 {
        self.y + self.h
    }

    fn meets(self, other: Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    fn holds(self, other: Self) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    fn grown(self, by: i32) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            w: self.w + 2 * by,
            h: self.h + 2 * by,
        }
    }

    fn cells(self) -> impl Iterator<Item = Self> {
        let Self { x, y, w, h } = self;
        (0..h / CELL).flat_map(move |row| {
            (0..w / CELL).map(move |column| Self {
                x: x + column * CELL,
                y: y + row * CELL,
                w: CELL,
                h: CELL,
            })
        })
    }

    /// The row of the page buttons over a list here.
    pub fn pages(self) -> Self {
        let (y, h) = (self.y - ROW_ROOM, ROW);
        Self { y, h, ..self }
    }

    pub fn floats(self) -> [f32; 4] {
        [self.x, self.y, self.w, self.h].map(|side| side as f32)
    }
}

/// The whole pixels that `area` touches.
fn around([x, y, w, h]: [f32; 4]) -> Rect {
    let whole = |side: f32| side.clamp(-FAR, FAR) as i32;
    let (left, top) = (whole(x.floor()), whole(y.floor()));
    Rect {
        x: left,
        y: top,
        w: whole((x + w).ceil()) - left,
        h: whole((y + h).ceil()) - top,
    }
}

/// A list of items: all of its places, and those with nothing over them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Place {
    pub grid: Rect,
    pub cells: Vec<[f32; 4]>,
}

/// Where the list goes on a screen of `w` by `h` with a window that ends at
/// `left`, clear of what is `taken`.
pub(super) fn place(w: f32, h: f32, left: f32, taken: &[[f32; 4]]) -> Option<Place> {
    // 1.20.1 rounds a screen's size up.
    let (w, h, left) = (w.ceil() as i32, h.ceil() as i32, left as i32);
    let y = MARGIN + ROW_ROOM;
    let room = Rect {
        x: left + MARGIN,
        y,
        w: w - MARGIN - (left + MARGIN),
        h: h - ROW_ROOM - MARGIN - y,
    };
    let columns = (room.w / CELL).min(*COLUMNS.end());
    let rows = (room.h / CELL).min(MAX_ROWS);
    if columns < *COLUMNS.start() || rows < 1 {
        return None;
    }
    let grid = Rect {
        x: room.right() - columns * CELL,
        y: room.y,
        w: columns * CELL,
        h: rows * CELL,
    };
    let reach = Rect {
        y: room.y - ROW_ROOM,
        h: room.h + ROW_ROOM,
        ..room
    };
    let taken = taken.iter().map(|&area| around(area));
    let taken: Vec<Rect> = taken
        .filter(|area| area.meets(reach.grown(CLEAR)))
        .take(MAX_AROUND)
        .collect();
    let clear = |place: Rect| !taken.iter().any(|area| area.meets(place));
    let free = |cell: &Rect| clear(cell.grown(CLEAR));
    let count = |grid: Rect| {
        let pages = clear(grid.pages());
        pages.then(|| grid.cells().filter(free).count())
    };
    let best = match count(grid) {
        Some(1..) => grid,
        _ => elsewhere(room, grid, rows, &taken, count)?,
    };
    let cells = best.cells().filter(free).map(Rect::floats).collect();
    Some(Place { grid: best, cells })
}

/// The same for a list left of a window that starts at `edge`.
pub(super) fn place_left(w: f32, h: f32, edge: f32, taken: &[[f32; 4]]) -> Option<Place> {
    let w = w.ceil();
    let turned = taken
        .iter()
        .map(|&[x, y, wide, high]| [w - x - wide, y, wide, high]);
    let turned: Vec<_> = turned.collect();
    let Place { mut grid, cells } = place(w, h, w - edge.floor(), &turned)?;
    grid.x = w as i32 - grid.right();
    let back = |[x, y, wide, high]: [f32; 4]| [w - x - wide, y, wide, high];
    let mut cells: Vec<_> = cells.into_iter().map(back).collect();
    cells.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    Some(Place { grid, cells })
}

/// The list with the most free places that leaves room for its page buttons,
/// then the largest, the nearest to where it would be, the widest, the highest
/// and the one farthest to the left.
fn elsewhere(
    room: Rect,
    grid: Rect,
    most_rows: i32,
    taken: &[Rect],
    count: impl Fn(Rect) -> Option<usize>,
) -> Option<Rect> {
    let mut tops = vec![room.y, room.bottom() - most_rows * CELL];
    for area in taken {
        tops.extend([area.bottom() + ROW_ROOM, area.y - ROW + ROW_ROOM]);
    }
    let mut best: Option<([i32; 6], Rect)> = None;
    for columns in *COLUMNS.start()..=grid.w / CELL {
        let w = columns * CELL;
        let mut lefts = vec![room.x, grid.x, room.right() - w];
        for area in taken {
            lefts.extend([area.right(), area.x - w]);
        }
        for &y in &tops {
            let rows = ((room.bottom() - y) / CELL).min(most_rows);
            for &x in &lefts {
                let h = rows * CELL;
                let here = Rect { x, y, w, h };
                if rows < 1 || !room.holds(here) {
                    continue;
                }
                let Some(free @ 1..) = count(here) else {
                    continue;
                };
                let moved = (x - grid.x).abs() + (y - grid.y).abs();
                let score = [free as i32, columns * rows, -moved, columns, -y, -x];
                if best.is_none_or(|(other, _)| score > other) {
                    best = Some((score, here));
                }
            }
        }
    }
    best.map(|(_, here)| here)
}

/// The search box under a list.
// TODO: the button to JEI's settings in the room beside it.
pub(super) fn search(h: f32, grid: Rect) -> Rect {
    let y = h.ceil() as i32 - MARGIN - ROW;
    let (w, h) = (grid.w - ROW, ROW);
    Rect { y, w, h, ..grid }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_where_jei_has_it() {
        // 1280 by 720 at a scale of 2, beside the inventory.
        let list = place(640.0, 360.0, 408.0, &[]).unwrap();
        let grid = Rect {
            x: 472,
            y: 28,
            w: 162,
            h: 288,
        };
        assert_eq!((list.grid, list.cells.len()), (grid, 144));
        assert_eq!(list.grid.pages().floats(), [472.0, 6.0, 162.0, 20.0]);
        assert_eq!(search(360.0, grid).floats(), [472.0, 334.0, 142.0, 20.0]);
        // At a scale of 3.
        let list = place(426.0, 240.0, 301.0, &[]).unwrap();
        assert_eq!(list.grid.floats(), [312.0, 28.0, 108.0, 180.0]);
        assert_eq!(place(426.0, 240.0, 390.0, &[]), None);
    }

    #[test]
    fn the_bookmarks_go_to_the_other_side() {
        let list = place_left(426.0, 240.0, 125.0, &[]).unwrap();
        assert_eq!(list.grid.floats(), [6.0, 28.0, 108.0, 180.0]);
        assert_eq!(list.cells[1], [24.0, 28.0, 18.0, 18.0]);
        assert_eq!(list.cells.len(), 60);
        let around = place_left(426.0, 240.0, 125.0, &[[8.0, 30.0, 4.0, 4.0]]).unwrap();
        assert_eq!(around.cells[0][0], 24.0);
        assert_eq!(place_left(426.0, 240.0, 40.0, &[]), None);
    }

    /// Two GregTech machines at a scale of 3, as seen in the real client.
    #[test]
    fn it_keeps_clear_of_an_icon_beside_the_window() {
        let list = |icon| place(427.0, 240.0, 302.0, &[icon]).unwrap();
        let macerator = list([302.0, 38.0, 20.0, 22.0]);
        assert_eq!(macerator.grid.x, 313);
        assert_eq!(macerator.cells.len(), 58);
        // Over the page buttons, and right beside the icon is too near.
        let collector = list([306.0, 25.0, 20.0, 22.0]);
        assert_eq!(collector.grid.floats(), [331.0, 28.0, 90.0, 180.0]);
        assert_eq!(collector.cells.len(), 50);
    }

    #[test]
    fn it_leaves_out_places_or_moves() {
        let at = |taken: &[[f32; 4]]| place(640.0, 360.0, 408.0, taken).unwrap();
        // Beside the window, where it doesn't reach.
        assert_eq!(at(&[[408.0, 0.0, 20.0, 300.0]]), at(&[]));
        // Over a few places: they stay empty.
        let over = at(&[[460.0, 100.0, 20.0, 20.0]]);
        assert_eq!((over.grid, over.cells.len()), (at(&[]).grid, 141));
        // Over the page buttons: the list goes beside it or under it.
        let beside = at(&[[408.0, 0.0, 70.0, 300.0]]);
        assert_eq!(beside.grid.floats(), [490.0, 28.0, 144.0, 288.0]);
        let under = at(&[[408.0, 0.0, 226.0, 20.0]]);
        assert_eq!(under.grid.floats(), [472.0, 42.0, 162.0, 288.0]);
        assert_eq!(
            place(640.0, 360.0, 408.0, &[[0.0, 0.0, 640.0, 360.0]]),
            None
        );
        let odd = [
            [f32::NAN; 4],
            [f32::INFINITY; 4],
            [-1.0e30, 0.0, 1.0e30, 1.0e30],
        ];
        assert!(place(640.0, 360.0, 408.0, &odd).is_some());
    }
}
