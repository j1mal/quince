//! The bars GregTech draws on its tools in place of the game's: how whole the
//! tool is, always shown, and its charge. Facts from its
//! `ToolChargeBarRenderer`; which items have them is in the pack's export.

use pomme_item::ItemStackData;
use pomme_item::components::CustomData;
use pomme_item::modded::{ToolBars, tool_bars};

use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::ui::common::rgb;

const WIDTH: f32 = 13.0;
/// Where the durability's bar is in the slot, and how far above it the
/// charge's.
const PLACE: [f32; 2] = [2.0, 13.0];
const ABOVE: f32 = 2.0;
/// Columns a bar is drawn in at most, whatever the scale.
const MAX_COLUMNS: f32 = 256.0;

type Ends = [[f32; 4]; 2];
const DURABILITY: Ends = [rgb(0x147C00), rgb(0x73FF59)];
const ENERGY: Ends = [rgb(0x0065B2), rgb(0xD9EEFF)];
const DEPLETED: Ends = [rgb(0x7A0000), rgb(0xFF1B1B)];
/// A bar no longer than this is red.
const LOW: f32 = 3.0;

struct Bar {
    width: f32,
    up: f32,
    ends: Ends,
}

/// Draws them if the item has such bars, and says whether it does.
pub fn push(
    elements: &mut Vec<MenuElement>,
    x: f32,
    y: f32,
    scale: f32,
    data: &ItemStackData,
) -> bool {
    let Some(kind) = tool_bars(data.kind) else {
        return false;
    };
    for bar in bars(kind, data) {
        draw(elements, x, y, scale, &bar);
    }
    true
}

fn bars(kind: ToolBars, data: &ItemStackData) -> Vec<Bar> {
    let tag = data.component::<CustomData>();
    let tag = tag.and_then(|data| data.nbt.compound());
    let mut bars = Vec::new();
    if let Some((damage, max)) = data.durability() {
        // A tool can have its own, which its item doesn't know.
        let own = tag
            .as_ref()
            .and_then(|tag| tag.compound("GT.Tool")?.int("MaxDamage"));
        let max = own.unwrap_or(max);
        if max > 0 {
            bars.extend(bar(
                WIDTH - damage as f32 * WIDTH / max as f32,
                0.0,
                DURABILITY,
            ));
        }
    }
    if kind == ToolBars::Electric
        && let Some(tag) = &tag
        && let (Some(charge), Some(max)) = (tag.long("Charge"), tag.long("MaxCharge"))
        && charge > 0
        && max > 0
    {
        let up = if bars.is_empty() { 0.0 } else { ABOVE };
        bars.extend(bar(charge as f32 * WIDTH / max as f32, up, ENERGY));
    }
    bars
}

fn bar(width: f32, up: f32, ends: Ends) -> Option<Bar> {
    let width = width.round().clamp(0.0, WIDTH);
    let ends = if width <= LOW { DEPLETED } else { ends };
    width.is_finite().then_some(Bar { width, up, ends })
}

fn draw(elements: &mut Vec<MenuElement>, x: f32, y: f32, scale: f32, bar: &Bar) {
    let (x, y) = (x + PLACE[0] * scale, y + (PLACE[1] - bar.up) * scale);
    let mut fill = |x: f32, w: f32, h: f32, color| {
        elements.push(MenuElement::Rect {
            x,
            y,
            w,
            h,
            corner_radius: 0.0,
            color,
        });
    };
    fill(x, WIDTH * scale, 2.0 * scale, rgb(0));
    // The colour goes from one end to the other, a pixel at a time.
    let whole = bar.width * scale;
    let columns = whole.ceil().clamp(0.0, MAX_COLUMNS);
    let step = whole / columns.max(1.0);
    for at in 0..columns as usize {
        let part = (at as f32 + 0.5) / columns;
        let [from, to] = bar.ends;
        let color = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * part);
        fill(x + at as f32 * step, step, scale, color);
    }
}

#[cfg(test)]
mod tests {
    use pomme_registry::builtin::ItemKind;

    use super::*;

    fn drill(kind: ToolBars, damage: i32, tag: &str) -> Vec<(f32, f32, bool)> {
        use pomme_item::components::{Damage, Nbt};
        let stack = pomme_item::ItemStack::new(ItemKind::IronPickaxe, 1)
            .with(&Damage { amount: damage })
            .with(&CustomData {
                nbt: Nbt::new(&simdnbt::owned::NbtTag::Compound(
                    crate::ui::snbt::read(tag).unwrap(),
                )),
            });
        let bars = bars(kind, stack.as_present().unwrap());
        bars.iter()
            .map(|bar| (bar.width, bar.up, bar.ends == DEPLETED))
            .collect()
    }

    #[test]
    fn a_tool_always_shows_how_whole_it_is() {
        let plain = |damage, tag| drill(ToolBars::Plain, damage, tag);
        assert_eq!(plain(0, "{}"), [(13.0, 0.0, false)]);
        // Its own 100, not the item's 250.
        assert_eq!(plain(90, "{GT.Tool:{MaxDamage:100}}"), [(1.0, 0.0, true)]);
        assert!(plain(9, "{GT.Tool:{MaxDamage:0}}").is_empty());
        // Only an electric one shows a charge.
        assert_eq!(plain(0, "{Charge:5L,MaxCharge:10L}").len(), 1);
    }

    #[test]
    fn a_charge_is_above_the_durability() {
        let electric = |tag| drill(ToolBars::Electric, 0, tag);
        assert_eq!(
            electric("{Charge:50L,MaxCharge:100L}")[1],
            (7.0, 2.0, false)
        );
        assert_eq!(electric("{Charge:900L,MaxCharge:100L}")[1].0, 13.0);
        for none in [
            "{}",
            "{Charge:0L,MaxCharge:9L}",
            "{Charge:9L,MaxCharge:0L}",
            "{Charge:-9L,MaxCharge:-9L}",
        ] {
            assert_eq!(electric(none).len(), 1);
        }
    }

    #[test]
    fn any_other_item_is_left_to_the_game() {
        let mut elements = Vec::new();
        for kind in ItemKind::ALL {
            assert!(!push(
                &mut elements,
                0.0,
                0.0,
                2.0,
                &ItemStackData::new(*kind, 1)
            ));
        }
        assert!(elements.is_empty());
    }

    #[test]
    fn a_bar_is_bounded_and_ends_where_it_should() {
        let mut elements = Vec::new();
        let full = bar(13.0, 0.0, ENERGY).unwrap();
        draw(&mut elements, 0.0, 0.0, 3.0, &full);
        assert_eq!(elements.len(), 1 + 39);
        let Some(MenuElement::Rect { x, w, .. }) = elements.last() else {
            panic!("no bar");
        };
        assert_eq!(x + w, 45.0);
        elements.clear();
        draw(&mut elements, 0.0, 0.0, 1e9, &full);
        assert!(elements.len() <= 257);
    }
}
