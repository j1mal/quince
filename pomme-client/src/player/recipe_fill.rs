//! Filling a crafting grid from the inventory, by the clicks a player would
//! make. The server only sees those, so it needs no recipe viewer of its own.

use pomme_item::ItemStack;
use pomme_registry::builtin::ItemKind;

use super::click::{ClickOperation, PickupClick};

/// What each place of a 3x3 grid takes; an empty list for nothing.
pub type Grid = [Vec<ItemKind>; 9];

fn takes(cell: &[ItemKind], stack: &ItemStack) -> bool {
    stack
        .as_present()
        .is_some_and(|stack| cell.contains(&stack.kind))
}

/// Which of `slots` each place takes one item from, and how many places get
/// nothing. A place with fewer choices picks first.
fn sources(slots: &[ItemStack], grid: &Grid) -> (Vec<(usize, usize)>, usize) {
    let count = |stack: &ItemStack| stack.as_present().map_or(0, |stack| stack.count);
    let mut left: Vec<i32> = slots.iter().map(count).collect();
    let mut cells: Vec<usize> = (0..9).filter(|&cell| !grid[cell].is_empty()).collect();
    cells.sort_by_key(|&cell| grid[cell].len());
    let mut from = Vec::with_capacity(cells.len());
    let wanted = cells.len();
    for cell in cells {
        let fits = |&slot: &usize| left[slot] > 0 && takes(&grid[cell], &slots[slot]);
        if let Some(slot) = (0..slots.len()).find(fits) {
            left[slot] -= 1;
            from.push((cell, slot));
        }
    }
    let missing = wanted - from.len();
    (from, missing)
}

/// An open menu with a crafting grid, `columns` wide and high, whose places
/// start at slot 1.
pub struct Bench<'a> {
    pub slots: &'a [ItemStack],
    pub inventory: std::ops::Range<usize>,
    pub columns: usize,
}

/// How many of the places of `grid` the inventory has nothing for; `None` if
/// it is too big for the bench.
pub fn missing(bench: &Bench, grid: &Grid) -> Option<usize> {
    let fits = |cell: usize| cell / 3 < bench.columns && cell % 3 < bench.columns;
    let slots = bench.slots.get(bench.inventory.clone())?;
    let wanted = (0..9).filter(|&cell| !grid[cell].is_empty());
    wanted.clone().all(fits).then(|| sources(slots, grid).1)
}

/// The clicks that lay out `grid`, if the inventory has it all and it fits.
/// The bench's grid and the cursor must be empty.
pub fn clicks(bench: &Bench, grid: &Grid) -> Option<Vec<ClickOperation>> {
    let (start, columns) = (bench.inventory.start, bench.columns);
    let slots = bench.slots.get(bench.inventory.clone())?;
    let slot = |index: usize| u16::try_from(index).ok();
    let mut clicks = Vec::new();
    let (sources, missing) = sources(slots, grid);
    if missing > 0 {
        return None;
    }
    for (cell, from) in sources {
        let (row, column) = (cell / 3, cell % 3);
        if row >= columns || column >= columns {
            return None;
        }
        let from = slot(start + from);
        let to = slot(1 + row * columns + column);
        clicks.push(PickupClick::Left { slot: from });
        clicks.push(PickupClick::Right { slot: to });
        clicks.push(PickupClick::Left { slot: from });
    }
    let clicks: Vec<_> = clicks.into_iter().map(ClickOperation::Pickup).collect();
    (!clicks.is_empty()).then_some(clicks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(items: &[(ItemKind, i32)]) -> Vec<ItemStack> {
        let mut slots = vec![ItemStack::Empty; 10];
        slots.extend(
            items
                .iter()
                .map(|&(kind, count)| ItemStack::new(kind, count)),
        );
        slots
    }

    fn laid(slots: &[ItemStack], columns: usize, grid: &Grid) -> Option<Vec<ClickOperation>> {
        let bench = Bench {
            slots,
            inventory: 10..slots.len(),
            columns,
        };
        clicks(&bench, grid)
    }

    fn grid(cells: &[(usize, &[ItemKind])]) -> Grid {
        let mut grid = Grid::default();
        for (cell, kinds) in cells {
            grid[*cell] = kinds.to_vec();
        }
        grid
    }

    #[test]
    fn each_place_gets_one_item_and_the_rest_goes_back() {
        let slots = slots(&[(ItemKind::Stick, 1), (ItemKind::Coal, 3)]);
        let torch = grid(&[(1, &[ItemKind::Coal]), (4, &[ItemKind::Stick])]);
        let clicks = laid(&slots, 3, &torch).unwrap();
        let at: Vec<_> = clicks.iter().map(|click| click.slot_num()).collect();
        let some = |slots: [u16; 6]| slots.map(Some).to_vec();
        assert_eq!(at, some([11, 2, 11, 10, 5, 10]));
    }

    #[test]
    fn a_place_with_one_choice_is_served_before_one_with_many() {
        let slots = slots(&[(ItemKind::OakPlanks, 1), (ItemKind::BirchPlanks, 1)]);
        let any: &[_] = &[ItemKind::OakPlanks, ItemKind::BirchPlanks];
        assert!(laid(&slots, 3, &grid(&[(0, any), (1, &[ItemKind::OakPlanks])])).is_some());
        assert!(laid(&slots, 3, &grid(&[(0, any), (1, any), (3, any)])).is_none());
        assert!(laid(&slots, 3, &Grid::default()).is_none());
    }

    #[test]
    fn a_recipe_too_big_for_the_grid_is_refused() {
        let slots = slots(&[(ItemKind::Stick, 9)]);
        let wide = grid(&[(2, &[ItemKind::Stick])]);
        assert!(laid(&slots, 2, &wide).is_none());
        assert!(laid(&slots, 3, &wide).is_some());
    }
}
