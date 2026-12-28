//! 1.20.1's box behind a tooltip (`TooltipRenderUtil`) and its light over the
//! slot under the mouse: drawn in code, not from pictures, so a resource pack
//! made for later versions too doesn't change them.

use super::text::argb32;
use crate::renderer::pipelines::menu_overlay::MenuElement;

const BACKGROUND: u32 = 0xF010_0010;
/// At the top and the bottom.
const EDGE: [u32; 2] = [0x5050_00FF, 0x5028_007F];

pub fn shown() -> bool {
    pomme_modpack::active().is_some()
}

/// `[x, y, w, h]` and the colours at the top and bottom of each part, around
/// a tooltip's text. `px` is a gui unit.
pub fn parts([x, y, w, h]: [f32; 4], px: f32) -> [([f32; 4], [[f32; 4]; 2]); 9] {
    let (x, y) = (x - 3.0 * px, y - 3.0 * px);
    let (w, h) = (w + 6.0 * px, h + 6.0 * px);
    let back = |rect| (rect, [argb32(BACKGROUND); 2]);
    let edge @ [top, bottom] = EDGE.map(argb32);
    [
        back([x, y - px, w, px]),
        back([x, y + h, w, px]),
        back([x, y, w, h]),
        back([x - px, y, px, h]),
        back([x + w, y, px, h]),
        ([x, y + px, px, h - 2.0 * px], edge),
        ([x + w - px, y + px, px, h - 2.0 * px], edge),
        ([x, y, w, px], [top; 2]),
        ([x, y + h - px, w, px], [bottom; 2]),
    ]
}

/// `AbstractContainerScreen.renderSlotHighlight`.
pub fn push_slot_highlight(elements: &mut Vec<MenuElement>, x: f32, y: f32, scale: f32) {
    let color = argb32(0x80FF_FFFF);
    elements.push(MenuElement::GradientRect {
        x,
        y,
        w: 16.0 * scale,
        h: 16.0 * scale,
        corner_radius: 0.0,
        color_top: color,
        color_bottom: color,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_is_around_the_text() {
        let parts = parts([100.0, 50.0, 40.0, 16.0], 2.0);
        assert_eq!(parts[2].0, [94.0, 44.0, 52.0, 28.0]);
        assert_eq!(parts[0].0, [94.0, 42.0, 52.0, 2.0]);
        assert_eq!(parts[4].0, [146.0, 44.0, 2.0, 28.0]);
        // The edge lies within, in one line without overlaps.
        assert_eq!(parts[5].0, [94.0, 46.0, 2.0, 24.0]);
        assert_eq!(parts[8].0, [94.0, 70.0, 52.0, 2.0]);
        assert_eq!(parts[8].1[0], argb32(EDGE[1]));
    }
}
