//! A list to choose from, like the stonecutter's: what the item put in a slot,
//! or pointed at in the inventory, can become.

use std::collections::HashMap;

use pomme_item::{ItemStack, ItemStackData};

use super::press::Message;
use super::{Image, RowImage, Text};
use crate::recipe_table;

const MAX_CELLS: usize = 512;
const MAX_LIST: usize = 1024;

#[derive(serde::Deserialize)]
pub struct Row {
    slot: i32,
    layouts: Vec<RowLayout>,
    #[serde(default)]
    send: Vec<Message>,
    number: Option<usize>,
    #[serde(default)]
    take: Vec<Take>,
    lists: HashMap<String, Vec<(String, i32)>>,
}

#[derive(serde::Deserialize)]
struct RowLayout {
    from: usize,
    cells: Vec<[f32; 2]>,
    images: Vec<RowImage>,
    texts: Vec<Text>,
    hover: Vec<RowImage>,
    chosen: Vec<RowImage>,
}

/// A button that has the server make the choice.
#[derive(serde::Deserialize)]
pub struct Take {
    pub rect: [f32; 4],
    pub send: Vec<Message>,
}

pub struct Choices {
    /// The slot the list belongs to; `None` for a stack pointed at.
    pub slot: Option<usize>,
    layouts: Vec<Layout>,
    /// What choosing sends; nothing if only a [`Take`] does.
    pub send: Vec<Message>,
    /// The menu's number that says which is chosen.
    pub number: Option<usize>,
    pub take: Vec<Take>,
    lists: HashMap<String, Vec<(String, i32)>>,
}

/// How a list is drawn from so many entries on.
pub struct Layout {
    from: usize,
    pub cells: Vec<[f32; 2]>,
    pub images: Vec<Image>,
    pub texts: Vec<Text>,
    /// The picture of a cell, usual, pointed at and chosen, from the corner
    /// of its item.
    pub cell: [Vec<Image>; 3],
}

#[derive(Default)]
pub struct State {
    pub row: usize,
    pub chosen: Option<usize>,
    /// The inventory slot pointed at.
    pub pointed: Option<usize>,
    /// What the list is for, to start anew with another.
    of: Option<ItemStack>,
}

impl Choices {
    pub fn new(row: Row, place: &mut dyn FnMut(&str) -> Option<u16>) -> Option<Self> {
        let mut layouts = Vec::new();
        for layout in row.layouts {
            if layout.cells.len() > MAX_CELLS || layout.cells.is_empty() {
                return None;
            }
            layouts.push(Layout::new(layout, place));
        }
        (!layouts.is_empty()).then_some(Self {
            slot: usize::try_from(row.slot).ok(),
            layouts,
            send: row.send,
            number: row.number,
            take: row.take,
            lists: row.lists,
        })
    }

    pub fn layout(&self, count: usize) -> &Layout {
        let fits = self.layouts.iter().rfind(|layout| layout.from <= count);
        fits.unwrap_or(&self.layouts[0])
    }

    /// What `stack` can become.
    pub fn of(&self, stack: &ItemStack) -> Vec<ItemStack> {
        let Some(data) = stack.as_present() else {
            return Vec::new();
        };
        let name = recipe_table::old_name(&data.kind.to_string());
        let short = name.strip_prefix("minecraft:").unwrap_or(&name);
        let list = self.lists.get(short).map(Vec::as_slice).unwrap_or(&[]);
        let named = |(name, count): &(String, i32)| {
            let kind = recipe_table::item_named(name)?;
            Some(ItemStack::Present(ItemStackData::new(
                kind,
                (*count).max(1),
            )))
        };
        list.iter()
            .take(MAX_LIST)
            .map(|entry| named(entry).unwrap_or(ItemStack::Empty))
            .collect()
    }
}

impl State {
    /// Forgets the choice when the list is another's.
    pub fn show(&mut self, stack: &ItemStack) {
        let same = |of: &ItemStack| {
            of.as_present().map(|data| data.kind) == stack.as_present().map(|data| data.kind)
        };
        if !self.of.as_ref().is_some_and(same) {
            self.of = Some(stack.clone());
            self.row = 0;
            self.chosen = None;
        }
    }
}

impl Layout {
    fn new(row: RowLayout, place: &mut dyn FnMut(&str) -> Option<u16>) -> Self {
        let mut read = |images: Vec<RowImage>| -> Vec<Image> {
            let images = images.into_iter();
            images
                .filter_map(|image| Image::new(image, place))
                .collect()
        };
        let mut images = read(row.images);
        let [hover, chosen] = [row.hover, row.chosen].map(&mut read);
        // Hovering and choosing were tried on the second, as few have one.
        let second = row.cells.get(1).copied().unwrap_or(row.cells[0]);
        let around = |image: &Image, [x, y]: [f32; 2]| {
            let [ix, iy, w, h] = image.rect;
            w <= 24.0 && h <= 24.0 && ix <= x && iy <= y && ix + w >= x + 16.0 && iy + h >= y + 16.0
        };
        let from = |images: &[Image], cell: [f32; 2]| -> Vec<Image> {
            let own = images.iter().filter(|image| around(image, cell));
            own.map(|image| image.moved(-cell[0], -cell[1])).collect()
        };
        let usual = from(&images, second);
        let mut states = [usual.clone(), from(&hover, second), from(&chosen, second)];
        for state in &mut states[1..] {
            if state.is_empty() {
                *state = usual.clone();
            }
        }
        images.retain(|image| !row.cells.iter().any(|&cell| around(image, cell)));
        Self {
            from: row.from,
            cells: row.cells,
            images,
            texts: row.texts,
            cell: states,
        }
    }

    pub fn columns(&self) -> usize {
        let top = self.cells[0][1];
        self.cells
            .iter()
            .take_while(|cell| cell[1] == top)
            .count()
            .max(1)
    }

    /// How many rows down a list of `count` can go.
    pub fn rows_below(&self, count: usize) -> usize {
        let columns = self.columns();
        let shown = self.cells.len().div_ceil(columns);
        count.div_ceil(columns).saturating_sub(shown)
    }
}
