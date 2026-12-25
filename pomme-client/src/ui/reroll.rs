//! The enchanting table's button for other offers, which Easy Magic puts where
//! the book is. What it costs is in the server's config.

use super::common::{FONT_SIZE, WHITE, hit_test, rgb};
use super::container::Panel;
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId, TooltipLine};

/// The menu button the mod's table listens to.
pub const BUTTON: u32 = 4;

const RECT: [f32; 4] = [14.0, 16.0, 38.0, 27.0];
const GRAY: [f32; 4] = rgb(0xAAAAAA);
const RED: [f32; 4] = rgb(0xFF5555);
const EXPERIENCE: [f32; 4] = rgb(0x80FF20);
const LAPIS: [f32; 4] = rgb(0x7FA7FF);

pub struct Reroll {
    lapis: i32,
    experience: i32,
}

/// What the player has for it.
pub struct Purse {
    pub lapis: i32,
    pub level: i32,
    pub creative: bool,
}

impl Reroll {
    /// `None` on a table without the button.
    // TODO: a config that wants an item of its own for it, in a third slot.
    pub fn of_server() -> Option<Self> {
        let setting = |name| crate::compat::setting(name);
        if setting("reroll")? == 0 || setting("reroll_own_item") == Some(1) {
            return None;
        }
        Some(Self {
            lapis: setting("reroll_lapis").unwrap_or(0),
            experience: setting("reroll_experience").unwrap_or(0),
        })
    }

    fn affordable(&self, purse: &Purse) -> bool {
        purse.creative || purse.lapis >= self.lapis && points_at(purse.level) >= self.experience
    }

    /// Draws it; whether a click there now rerolls. `offers` says that the
    /// table has any.
    pub fn push(
        &self,
        elements: &mut Vec<MenuElement>,
        panel: &Panel,
        cursor: (f32, f32),
        offers: bool,
        purse: &Purse,
        text_width: &dyn Fn(&str, f32) -> f32,
    ) -> bool {
        let usable = offers && self.affordable(purse);
        let [x, y, w, h] = panel.rect(RECT);
        let hovered = hit_test(cursor, [x, y, w, h]);
        elements.push(MenuElement::NineSlice {
            x,
            y,
            w,
            h,
            sprite: match (usable, hovered) {
                (false, _) => SpriteId::EnchantmentSlotDisabled,
                (true, false) => SpriteId::EnchantmentSlot,
                (true, true) => SpriteId::EnchantmentSlotHighlighted,
            },
            border: panel.scale,
            tint: WHITE,
        });
        if offers {
            let s = panel.scale;
            let mut text = |line: String, right: Option<f32>, top: f32, size: f32, color| {
                let width = text_width(&line, size);
                elements.push(MenuElement::Text {
                    x: right.map_or(x + 4.0 * s, |right| x + right * s - width),
                    y: y + top * s,
                    text: line,
                    scale: size,
                    color,
                    centered: false,
                });
            };
            let dim = |color| if usable { color } else { GRAY };
            text("↻".into(), None, 6.0, FONT_SIZE * 1.6 * s, dim(WHITE));
            for (cost, top, color) in [
                (self.lapis, 4.0, LAPIS),
                (self.experience, 15.0, EXPERIENCE),
            ] {
                if cost > 0 {
                    text(cost.to_string(), Some(34.0), top, FONT_SIZE * s, dim(color));
                }
            }
        }
        usable && hovered
    }

    pub fn tooltip(
        &self,
        panel: &Panel,
        cursor: (f32, f32),
        purse: &Purse,
        screen: (f32, f32),
    ) -> Option<MenuElement> {
        if !hit_test(cursor, panel.rect(RECT)) {
            return None;
        }
        let mut lines = vec![TooltipLine::new("Reroll enchantments".into(), WHITE)];
        if !purse.creative {
            let paid = |enough| if enough { GRAY } else { RED };
            if self.lapis > 0 {
                let line = format!("{} Lapis Lazuli", self.lapis);
                lines.push(TooltipLine::new(line, paid(purse.lapis >= self.lapis)));
            }
            if self.experience > 0 {
                let line = match self.experience {
                    1 => "1 Experience Point".into(),
                    points => format!("{points} Experience Points"),
                };
                let enough = points_at(purse.level) >= self.experience;
                lines.push(TooltipLine::new(line, paid(enough)));
            }
        }
        Some(MenuElement::TooltipLines {
            x: cursor.0,
            y: cursor.1,
            lines,
            scale: FONT_SIZE * panel.scale,
            screen_w: screen.0,
            screen_h: screen.1,
        })
    }
}

/// The experience points it takes to reach `level`, leaving out those
/// towards the next.
fn points_at(level: i32) -> i32 {
    let l = f64::from(level.max(0));
    let points = match level {
        ..=16 => l * l + 6.0 * l,
        17..=31 => 2.5 * l * l - 40.5 * l + 360.0,
        _ => 4.5 * l * l - 162.5 * l + 2220.0,
    };
    points as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reroll_needs_its_lapis_and_points() {
        assert_eq!([1, 16, 30, 32].map(points_at), [7, 352, 1395, 1628]);
        let reroll = Reroll {
            lapis: 1,
            experience: 5,
        };
        let purse = |lapis, level, creative| Purse {
            lapis,
            level,
            creative,
        };
        assert!(reroll.affordable(&purse(1, 1, false)));
        assert!(!reroll.affordable(&purse(0, 1, false)));
        assert!(!reroll.affordable(&purse(1, 0, false)));
        assert!(reroll.affordable(&purse(0, 0, true)));
    }
}
