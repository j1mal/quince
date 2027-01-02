//! Four letters to turn a block with. The way the player looks is up, so a
//! recording, which was made looking one way, has them in the wrong places.

use super::{FONT_SIZE, Fact, Message, View};
use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::ui::common;

/// `compass` of a menu in `recorded_screens`.
#[derive(serde::Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Compass {
    /// The corners of its four squares, from the upper one clockwise.
    at: [[f32; 2]; 4],
    size: f32,
    /// What turns the block to the south, west, north and east.
    send: [Vec<Message>; 4],
    /// The fact that says where it points, and the one that says whether it
    /// does.
    points: String,
    shown: String,
}

const SIDES: [(&str, &str); 4] = [("south", "S"), ("west", "W"), ("north", "N"), ("east", "E")];
const CHOSEN: u32 = 0x00_FF00;

impl Compass {
    pub fn rects(&self) -> impl Iterator<Item = [f32; 4]> {
        let size = self.size;
        self.at.iter().map(move |&[x, y]| [x, y, size, size])
    }

    pub fn facts(&self) -> [&str; 2] {
        [&self.points, &self.shown]
    }

    pub fn is_readable(&self) -> bool {
        let facts = self.facts();
        facts.iter().all(|fact| Fact::parse(fact).is_some())
    }

    /// The square of `side`, counted as in [`SIDES`], for who looks to
    /// `facing`.
    fn square(&self, side: usize, facing: usize) -> [f32; 4] {
        let [x, y] = self.at[(side + 4 - facing % 4) % 4];
        [x, y, self.size, self.size]
    }
}

impl View<'_> {
    pub(super) fn compass(&mut self, state: &mut super::State) {
        let Some(compass) = &self.screen.compass else {
            return;
        };
        let says = |fact: &String| state.said.get(fact).map_or("", String::as_str);
        if says(&compass.shown) != "true" {
            return;
        }
        let points = says(&compass.points).to_owned();
        for (side, (name, letter)) in SIDES.iter().enumerate() {
            let chosen = *name == points;
            let rect = compass.square(side, state.facing);
            let scale = FONT_SIZE * self.panel.scale;
            let [x, y, w, h] = self.panel.rect(rect);
            let width = (self.around.width)(letter, scale).floor();
            let unit = self.panel.scale;
            self.elements.push(MenuElement::Text {
                x: x + ((w - width) / 2.0 / unit).floor() * unit,
                y: y + ((h / unit - 8.0) / 2.0).floor() * unit,
                text: (*letter).to_owned(),
                scale,
                color: if chosen {
                    common::rgb(CHOSEN)
                } else {
                    common::WHITE
                },
                centered: false,
            });
            if !chosen && self.panel.holds(self.cursor, rect) {
                self.pointer = true;
                if self.input.left_pressed && self.press().is_some() {
                    let sent = self.fill(state, None, false).messages(&compass.send[side]);
                    state.outbox.extend(sent);
                    state.pressed = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_player_looks_at_is_up() {
        let compass = Compass {
            at: [[20.0, 0.0], [40.0, 20.0], [20.0, 40.0], [0.0, 20.0]],
            size: 20.0,
            send: Default::default(),
            points: "block.facing".into(),
            shown: "block.directional".into(),
        };
        assert!(compass.is_readable());
        // Looking south, west is on the right; looking north, on the left.
        assert_eq!(compass.square(0, 0), [20.0, 0.0, 20.0, 20.0]);
        assert_eq!(compass.square(1, 0), [40.0, 20.0, 20.0, 20.0]);
        assert_eq!(compass.square(2, 2), [20.0, 0.0, 20.0, 20.0]);
        assert_eq!(compass.square(1, 2), [0.0, 20.0, 20.0, 20.0]);
        assert_eq!(compass.square(3, 3), [20.0, 0.0, 20.0, 20.0]);
    }
}
