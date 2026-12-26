//! A shulker box's contents drawn in its tooltip, as Quark does
//! (`ShulkerBoxTooltips`), in place of vanilla's list.

use std::sync::LazyLock;

use pomme_item::ItemStackData;
use pomme_item::components::CustomData;
use serde_json::Value;
use simdnbt::owned::NbtCompound;

use super::common::{self, FONT_SIZE};
use super::recorded_screen;
use crate::renderer::pipelines::entity_renderer::dye_color_tint;
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId, TooltipLine};

/// The mod's picture of a slot and its frame.
pub const TEXTURE: &str = "quark:textures/misc/shulker_widget.png";
/// The texture is this wide and high.
const SHEET: f32 = 256.0;
const COLUMNS: usize = 9;
const CORNER: f32 = 5.0;
const SLOT: f32 = 18.0;
/// What the picture takes up in the tooltip.
const WIDTH: f32 = 171.0;
const HEIGHT: f32 = 65.0;
/// Rows drawn at most.
const MAX_ROWS: usize = 12;

fn sprite() -> Option<SpriteId> {
    static SPRITE: LazyLock<Option<SpriteId>> = LazyLock::new(|| recorded_screen::texture(TEXTURE));
    *SPRITE
}

/// Whether the contents `stored` (`BlockEntityTag`) are drawn.
pub fn draws(stored: &Value) -> bool {
    let has = |key: &str| stored.get(key).is_some();
    sprite().is_some() && has("id") && !has("LootTable")
}

/// Pushes the tooltip of a filled box with `lines`; false for anything else.
/// `width` measures spans at the font's size.
#[allow(clippy::too_many_arguments)]
pub fn push(
    elements: &mut Vec<MenuElement>,
    stack: &ItemStackData,
    lines: &[TooltipLine],
    cursor: (f32, f32),
    (screen_w, screen_h): (f32, f32),
    gs: f32,
    width: &dyn Fn(&[super::text::TextSpan]) -> f32,
) -> bool {
    let Some(sprite) = sprite() else {
        return false;
    };
    let name = stack.kind.to_str();
    let data = stack.component::<CustomData>();
    let data = data.filter(|_| name.ends_with("shulker_box"));
    let data = data.and_then(|data| Some(data.nbt.compound()?.compound("BlockEntityTag")?.clone()));
    let stored = data.filter(|stored| stored.contains("id") && !stored.contains("LootTable"));
    let (Some(stored), Some((title, rest))) = (stored, lines.split_first()) else {
        return false;
    };
    let stacks = stacks(&stored);
    let rows = rows(stacks.iter().map(|(slot, _)| *slot));

    let widest = lines
        .iter()
        .map(|line| width(&line.spans))
        .fold(0.0, f32::max);
    let size = (widest.max(WIDTH), 12.0 + HEIGHT + rest.len() as f32 * 10.0);
    let screen = ((screen_w / gs).ceil(), (screen_h / gs).ceil());
    let at = ((cursor.0 / gs).floor(), (cursor.1 / gs).floor());
    let (x, y) = position(at, screen, size);

    for (sprite, border) in [
        (SpriteId::TooltipBackground, 9.0),
        (SpriteId::TooltipFrame, 10.0),
    ] {
        elements.push(MenuElement::NineSlice {
            x: (x - 12.0) * gs,
            y: (y - 12.0) * gs,
            w: (size.0 + 24.0) * gs,
            h: (size.1 + 24.0) * gs,
            sprite,
            border: border * gs,
            tint: common::WHITE,
        });
    }
    let line = |line: &TooltipLine, y: f32| MenuElement::TextSpans {
        x: x * gs,
        y: y * gs,
        spans: line.spans.clone(),
        scale: FONT_SIZE * gs,
        centered: false,
    };
    elements.push(line(title, y));

    let (left, top) = (x, y + 11.0);
    let tint = color(name);
    for ([u, v], [w, h], [dx, dy]) in pieces(rows) {
        elements.push(MenuElement::SubImage {
            x: (left + dx) * gs,
            y: (top + dy) * gs,
            w: w * gs,
            h: h * gs,
            sprite,
            src_rect: [u / SHEET, v / SHEET, (u + w) / SHEET, (v + h) / SHEET],
            tint,
        });
    }
    for (slot, stack) in &stacks {
        let (column, row) = (slot % COLUMNS, slot / COLUMNS);
        if row < rows {
            let x = (left + CORNER + 1.0 + column as f32 * SLOT) * gs;
            let y = (top + CORNER + 1.0 + row as f32 * SLOT) * gs;
            common::push_item_icon(elements, x, y, 16.0 * gs, gs, stack);
        }
    }
    for (i, text) in rest.iter().enumerate() {
        elements.push(line(text, y + 12.0 + HEIGHT + i as f32 * 10.0));
    }
    true
}

fn stacks(stored: &NbtCompound) -> Vec<(usize, ItemStackData)> {
    let mut stacks = crate::net::translate::stored_stacks(stored);
    stacks.truncate(MAX_ROWS * COLUMNS);
    stacks
}

/// A box has three rows; a mod's bigger one is told by where its last stack
/// is.
fn rows(slots: impl Iterator<Item = usize>) -> usize {
    let last = slots.max().unwrap_or(0);
    (last / COLUMNS + 1).clamp(3, MAX_ROWS)
}

/// `DefaultTooltipPositioner`.
fn position(at: (f32, f32), screen: (f32, f32), (w, h): (f32, f32)) -> (f32, f32) {
    let (mut x, mut y) = (at.0 + 12.0, at.1 - 12.0);
    if x + w > screen.0 {
        x = (x - 24.0 - w).max(4.0);
    }
    if y + h + 3.0 > screen.1 {
        y = screen.1 - h - 3.0;
    }
    (x, y)
}

/// `DyeColor.getTextureDiffuseColors` of the box, if it is dyed.
fn color(name: &str) -> [f32; 4] {
    use crate::world::block_entity::DYE_COLOR_NAMES;
    let dye = name
        .strip_prefix("minecraft:")
        .and_then(|name| name.strip_suffix("_shulker_box"))
        .and_then(|name| DYE_COLOR_NAMES.iter().position(|dye| *dye == name));
    dye.map_or(common::WHITE, |dye| dye_color_tint(dye as u8))
}

/// `renderTooltipBackground`: where each part is in the texture, its size and
/// where it goes.
fn pieces(rows: usize) -> Vec<([f32; 2], [f32; 2], [f32; 2])> {
    let (right, bottom) = (CORNER + SLOT * COLUMNS as f32, CORNER + SLOT * rows as f32);
    let corner = [CORNER, CORNER];
    let mut pieces = vec![
        ([0.0, 0.0], corner, [0.0, 0.0]),
        ([25.0, 25.0], corner, [right, bottom]),
        ([25.0, 0.0], corner, [right, 0.0]),
        ([0.0, 25.0], corner, [0.0, bottom]),
    ];
    for column in 0..COLUMNS {
        let x = CORNER + SLOT * column as f32;
        pieces.push(([6.0, 0.0], [SLOT, CORNER], [x, 0.0]));
        pieces.push(([6.0, 25.0], [SLOT, CORNER], [x, bottom]));
        for row in 0..rows {
            let y = CORNER + SLOT * row as f32;
            pieces.push(([6.0, 6.0], [SLOT, SLOT], [x, y]));
        }
    }
    for row in 0..rows {
        let y = CORNER + SLOT * row as f32;
        pieces.push(([0.0, 6.0], [CORNER, SLOT], [0.0, y]));
        pieces.push(([25.0, 6.0], [CORNER, SLOT], [right, y]));
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_covers_every_slot() {
        assert_eq!(rows([0, 26].into_iter()), 3);
        assert_eq!(rows([53].into_iter()), 6);
        assert_eq!(rows([usize::MAX].into_iter()), MAX_ROWS);
        let slots = |rows| {
            let pieces = pieces(rows).into_iter();
            pieces.filter(|(_, size, _)| *size == [SLOT, SLOT]).count()
        };
        assert_eq!(slots(3), 27);
    }

    #[test]
    fn a_dyed_box_tints_its_picture() {
        assert_eq!(color("minecraft:shulker_box"), common::WHITE);
        assert_eq!(color("minecraft:red_shulker_box"), dye_color_tint(14));
        assert_eq!(color("mod:red_shulker_box"), common::WHITE);
    }
}
