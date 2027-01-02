//! Immersive Messages' box: a title and words that slide in at a corner and
//! out again. Other mods show their news in it: a trader nearby, tips.

use super::chat::wrap_spans;
use super::text::TextSpan;
use crate::renderer::pipelines::menu_overlay::MenuElement;

const GOLD: [f32; 3] = [1.0, 2.0 / 3.0, 0.0];
const WHITE: [f32; 3] = [1.0; 3];
/// The edge at the top and the bottom.
const EDGE: [[f32; 3]; 2] = [
    [57.9 / 255.0, 26.4 / 255.0, 105.6 / 255.0],
    [25.0 / 255.0, 1.0 / 255.0, 53.0 / 255.0],
];
/// How much of the box shows through nothing.
const THICK: f32 = 0.75;
const SLIDE: f32 = 0.3;
const FADE: f32 = 0.5;
/// How far outside it comes from and goes to.
const AWAY: f32 = 50.0;
/// The words' first line under the title's.
const WORDS_Y: f32 = 11.0;
const LINE: f32 = 10.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Corner {
    TopLeft,
    /// Without a box behind it.
    BottomLeft,
}

pub struct Message {
    title: String,
    words: String,
    /// How long it stays, in seconds, and for how long it has.
    stays: f32,
    age: f32,
    corner: Corner,
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn ease_out_sine(t: f32) -> f32 {
    (t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin()
}

/// The height of `lines` lines.
fn tall(lines: usize) -> f32 {
    8.0 + lines.saturating_sub(1) as f32 * LINE
}

impl Message {
    pub fn new(title: String, words: String, stays: f32, corner: Corner) -> Self {
        Self {
            title,
            words,
            stays,
            age: 0.0,
            corner,
        }
    }

    /// `dt` seconds on; whether it is still there.
    pub fn stays(&mut self, dt: f32) -> bool {
        self.age += dt.max(0.0);
        self.age < self.stays
    }

    /// How far right of its place it is.
    fn slid(&self) -> f32 {
        let leaves = self.stays - SLIDE;
        if self.age > leaves {
            AWAY * ease_out_cubic((self.age - leaves) / SLIDE)
        } else {
            AWAY * (ease_out_cubic(self.age / SLIDE) - 1.0)
        }
    }

    fn alpha(&self) -> f32 {
        let fades = self.stays - FADE;
        let shown = if self.age > fades {
            1.0 - ease_out_sine((self.age - fades) / FADE)
        } else {
            ease_out_sine(self.age / FADE)
        };
        (shown + 5.0 / 255.0).min(1.0)
    }

    /// Draws it on a screen of `w` by `h` pixels; `width` measures in gui
    /// units.
    pub fn draw(
        &self,
        elements: &mut Vec<MenuElement>,
        (w, h, gs): (f32, f32, f32),
        width: &dyn Fn(&[TextSpan]) -> f32,
    ) {
        let alpha = self.alpha();
        let span = |text: &str, [r, g, b]: [f32; 3]| TextSpan::new(text.into(), [r, g, b, alpha]);
        let most = (w / gs / 2.0).floor();
        let title = TextSpan {
            underline: true,
            ..span(&self.title, GOLD)
        };
        let title = wrap_spans(&[title], most, width);
        let words = wrap_spans(&[span(&self.words, WHITE)], most, width);
        let long = |lines: &[Vec<TextSpan>]| lines.iter().map(|l| width(l)).fold(0.0, f32::max);
        let wide = long(&title).max(long(&words)).ceil();
        let high = tall(title.len()).max(WORDS_Y + tall(words.len()));
        let (x, y) = match self.corner {
            Corner::TopLeft => (16.0 + self.slid(), 16.0),
            Corner::BottomLeft => (6.0 + self.slid(), (h / gs).ceil() - 6.0 - high),
        };
        let boxed = (self.corner == Corner::TopLeft).then(|| parts([x, y, wide, high], alpha));
        for ([x, y, w, h], [color_top, color_bottom]) in boxed.into_iter().flatten() {
            elements.push(MenuElement::GradientRect {
                x: x * gs,
                y: y * gs,
                w: w * gs,
                h: h * gs,
                corner_radius: 0.0,
                color_top,
                color_bottom,
            });
        }
        for (lines, top) in [(title, y), (words, y + WORDS_Y)] {
            for (i, spans) in lines.into_iter().enumerate() {
                elements.push(MenuElement::TextSpans {
                    x: x * gs,
                    y: (top + i as f32 * LINE) * gs,
                    spans,
                    scale: super::common::FONT_SIZE * gs,
                    centered: false,
                });
            }
        }
    }
}

/// The box around a text at `[x, y, w, h]`, with each part's colour at its
/// top and bottom.
fn parts([x, y, w, h]: [f32; 4], alpha: f32) -> [([f32; 4], [[f32; 4]; 2]); 9] {
    let (x, y, w, h) = (x - 3.0, y - 4.0, w + 6.0, h + 7.0);
    let color = |[r, g, b]: [f32; 3]| [r, g, b, THICK * alpha];
    let back = |rect| (rect, [color([0.0; 3]); 2]);
    let edge @ [top, bottom] = EDGE.map(color);
    [
        back([x, y - 1.0, w, 1.0]),
        back([x, y + h, w, 1.0]),
        back([x, y, w, h]),
        back([x - 1.0, y, 1.0, h]),
        back([x + w, y, 1.0, h]),
        ([x, y + 1.0, 1.0, h - 2.0], edge),
        ([x + w - 1.0, y + 1.0, 1.0, h - 2.0], edge),
        ([x, y, w, 1.0], [top; 2]),
        ([x, y + h - 1.0, w, 1.0], [bottom; 2]),
    ]
}

/// The tips on the pause and death screens (Immersive Tips), one after
/// another. The mod also fetches some from its maker's page; those are left
/// out.
#[derive(Default)]
pub struct Tips {
    shown: Option<Message>,
}

const TIP_STAYS: f32 = 15.0;

impl Tips {
    pub fn draw(
        &mut self,
        elements: &mut Vec<MenuElement>,
        screen: (f32, f32, f32),
        dt: f32,
        width: &dyn Fn(&[TextSpan]) -> f32,
    ) {
        if !crate::pack_features::Feature::Tips.is_on() {
            return;
        }
        if self.shown.is_none() {
            let words = crate::lang::any_under("tipsmod.tip.", "tipsmod.tip.no_tips");
            let title = crate::lang::translate("tipsmod.title.default").unwrap_or("Tip");
            self.shown = words.map(|words| {
                Message::new(title.into(), words.into(), TIP_STAYS, Corner::BottomLeft)
            });
        }
        if let Some(message) = &mut self.shown {
            // No more than two ticks at once, as the mod does.
            let stays = message.stays(dt.min(0.1));
            message.draw(elements, screen, width);
            if !stays {
                self.shown = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_slides_in_from_the_left_and_out_to_the_right() {
        let mut message = Message::new("A".into(), "B".into(), 7.0, Corner::TopLeft);
        assert_eq!(message.slid(), -AWAY);
        assert!(message.alpha() < 0.03);
        assert!(message.stays(1.0));
        assert_eq!((message.slid(), message.alpha()), (0.0, 1.0));
        assert!(message.stays(5.9));
        assert!(message.slid() > 0.0 && message.alpha() < 1.0);
        assert!(!message.stays(0.2));
    }

    #[test]
    fn the_box_is_around_both_texts() {
        let width = |spans: &[TextSpan]| spans.iter().map(|s| s.text.len() as f32 * 6.0).sum();
        let mut message = Message::new("Title".into(), "Words".into(), 7.0, Corner::TopLeft);
        message.stays(1.0);
        let mut elements = Vec::new();
        message.draw(&mut elements, (400.0, 200.0, 2.0), &width);
        let Some(MenuElement::GradientRect { x, y, w, h, .. }) = elements.get(2) else {
            panic!("no box");
        };
        assert_eq!([*x, *y, *w, *h], [26.0, 24.0, 72.0, 52.0]);
        assert_eq!(elements.len(), 11);
        let mut tip = Message::new("Tip".into(), "Words".into(), 15.0, Corner::BottomLeft);
        tip.stays(1.0);
        elements.clear();
        tip.draw(&mut elements, (400.0, 200.0, 2.0), &width);
        assert!(matches!(
            elements[0],
            MenuElement::TextSpans {
                x: 12.0,
                y: 150.0,
                ..
            }
        ));
        assert_eq!(elements.len(), 2);
    }
}
