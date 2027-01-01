//! LDLib's `TextTexture`: a text in a picture's place, and what it does when
//! it is too long for it.

use super::*;

/// How a text stands in its place, by the name of LDLib's `TextType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui::ldlib_screen) enum Stands {
    /// All of its lines, one below the other.
    Lines(Side),
    /// One line. A longer text rolls by under the mouse, or always.
    Rolls { left: bool, always: bool },
    /// The same, with dots while it doesn't roll.
    Hides { left: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui::ldlib_screen) enum Side {
    Left,
    Middle,
    Right,
}

impl Stands {
    pub(in crate::ui::ldlib_screen) fn named(name: &str) -> Self {
        let rolls = |left, always| Self::Rolls { left, always };
        match name {
            "LEFT" => Self::Lines(Side::Left),
            "RIGHT" => Self::Lines(Side::Right),
            "HIDE" => Self::Hides { left: false },
            "LEFT_HIDE" => Self::Hides { left: true },
            "ROLL" => rolls(false, false),
            "ROLL_ALWAYS" => rolls(false, true),
            "LEFT_ROLL" => rolls(true, false),
            "LEFT_ROLL_ALWAYS" => rolls(true, true),
            _ => Self::Lines(Side::Middle),
        }
    }
}

/// A text's own settings.
#[derive(Clone, Debug)]
pub(in crate::ui::ldlib_screen) struct Style {
    pub color: [f32; 4],
    pub shadow: bool,
    pub stands: Stands,
    /// Where its lines break; they don't at zero.
    pub limit: f32,
    pub speed: f32,
}

/// The time by which texts roll, in milliseconds, which starts again as the
/// mod's does.
fn now() -> f32 {
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    (time.unwrap_or_default().as_millis() % 1_000_000) as f32
}

/// How far to the left of its place's end a rolling text is.
fn rolled(now: f32, speed: f32, place: f32, text: f32) -> f32 {
    let whole = place + text + 10.0;
    if speed > 0.0 {
        speed * now / 10.0 % whole
    } else {
        whole / 2.0
    }
}

impl View<'_> {
    pub(super) fn title(&mut self, line: &Spans, style: &Style, rect: [f32; 4]) {
        let [x, y, w, h] = rect;
        let mut line = line.clone();
        for span in &mut line {
            if span.color == WHITE {
                span.color = style.color;
            }
        }
        let width = |line: &Spans| (self.around.spans_width)(line, FONT_SIZE);
        let mut lines = match style.limit > 0.0 && width(&line) > style.limit {
            true => self.broken(style.limit, std::slice::from_ref(&line)),
            false => vec![line.clone()],
        };
        let long = lines.len() > 1;
        let over = self.panel.holds(self.cursor, rect);
        let side = match style.stands {
            Stands::Lines(side) => side,
            Stands::Rolls { always, .. } if long && (always || over) => {
                return self.roll(&line, style, rect);
            }
            Stands::Hides { .. } if long && over => return self.roll(&line, style, rect),
            Stands::Rolls { left, .. } | Stands::Hides { left } => {
                lines.truncate(1);
                if matches!(style.stands, Stands::Hides { .. })
                    && long
                    && let Some(last) = lines.first_mut().and_then(|line| line.last_mut())
                {
                    last.text.push_str("..");
                }
                if left { Side::Left } else { Side::Middle }
            }
        };
        let top = y + (h - LINE * lines.len() as f32) / 2.0;
        for (row, line) in lines.iter().enumerate() {
            let spare = w - (self.around.spans_width)(line, FONT_SIZE);
            let left = match side {
                Side::Left => x,
                Side::Middle => x + spare / 2.0,
                Side::Right => x + spare,
            };
            self.text(left.floor(), top + row as f32 * LINE, line, style.shadow);
        }
    }

    fn roll(&mut self, line: &Spans, style: &Style, rect: [f32; 4]) {
        let [x, y, w, h] = rect;
        let width = (self.around.spans_width)(line, FONT_SIZE);
        let left = x + w - rolled(now(), style.speed, w, width);
        let [px, py, pw, ph] = self.panel.rect(rect);
        self.elements.push(MenuElement::ScissorPush {
            x: px,
            y: py,
            w: pw,
            h: ph,
        });
        self.text(left.floor(), y + (h - LINE) / 2.0, line, style.shadow);
        self.elements.push(MenuElement::ScissorPop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_rolls_from_one_end_to_the_other() {
        // 0.7 of a pixel in ten milliseconds, over 100 + 40 + 10 pixels.
        assert_eq!(rolled(0.0, 0.7, 100.0, 40.0), 0.0);
        assert!((rolled(1000.0, 0.7, 100.0, 40.0) - 70.0).abs() < 0.01);
        assert!((rolled(3000.0, 0.7, 100.0, 40.0) - 60.0).abs() < 0.01);
        // One without a speed stands in the middle.
        assert_eq!(rolled(1234.0, 0.0, 100.0, 40.0), 75.0);
    }

    #[test]
    fn names_are_ldlibs() {
        assert_eq!(Stands::named("LEFT_HIDE"), Stands::Hides { left: true });
        let rolls = |left, always| Stands::Rolls { left, always };
        assert_eq!(Stands::named("ROLL"), rolls(false, false));
        assert_eq!(Stands::named("LEFT_ROLL_ALWAYS"), rolls(true, true));
        assert_eq!(Stands::named("NORMAL"), Stands::Lines(Side::Middle));
    }
}
