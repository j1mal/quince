//! Waybound's way to a Quest Board: the boards seen in this world, and a line
//! over the hotbar with the place of the nearest, once the guild's window was
//! asked for it.

use std::collections::VecDeque;

use glam::{DVec3, IVec3};

use super::common::{FONT_SIZE, rgb};
use super::quest_board::t;
use super::text::TextSpan;
use crate::renderer::pipelines::menu_overlay::MenuElement;

const MAX_BOARDS: usize = 64;
/// So near that one sees it, in blocks.
const ARRIVED: f64 = 4.0;
/// From the bottom of the screen, in GUI units.
const UP: f32 = 66.0;
const COLOR: u32 = 0xFF_DF79;

#[derive(Default)]
pub struct Boards {
    dimension: String,
    /// The one seen last at the end.
    known: VecDeque<IVec3>,
    shown: Option<IVec3>,
}

/// The block a packed position means: 26 bits for x and z, 12 for y.
pub fn unpack(packed: i64) -> IVec3 {
    let part = |left: u32, bits: u32| (packed << left >> (64 - bits)) as i32;
    IVec3::new(part(0, 26), part(52, 12), part(26, 26))
}

fn middle(board: IVec3) -> DVec3 {
    board.as_dvec3() + 0.5
}

impl Boards {
    /// Takes in a board of this dimension. Those of another are forgotten.
    pub fn remember(&mut self, dimension: &str, board: IVec3) {
        self.enter(dimension);
        if !self.known.contains(&board) {
            self.known.push_back(board);
        }
        if self.known.len() > MAX_BOARDS {
            self.known.pop_front();
        }
    }

    fn enter(&mut self, dimension: &str) {
        if self.dimension != dimension {
            *self = Self {
                dimension: dimension.to_owned(),
                ..Default::default()
            };
        }
    }

    /// Shows the way to the nearest from `feet`; false without any.
    pub fn show(&mut self, dimension: &str, feet: DVec3) -> bool {
        self.enter(dimension);
        let far = |board: &&IVec3| middle(**board).distance_squared(feet);
        let nearest = self.known.iter().min_by(|a, b| far(a).total_cmp(&far(b)));
        self.shown = nearest.copied();
        self.shown.is_some()
    }

    /// What to say now. `wanted` is false once the trial is over, and `gone`
    /// tells of a place in sight that has no board any more.
    pub fn line(
        &mut self,
        dimension: &str,
        feet: DVec3,
        wanted: bool,
        gone: impl Fn(IVec3) -> bool,
    ) -> Option<String> {
        self.enter(dimension);
        let board = self.shown?;
        if gone(board) {
            self.known.retain(|known| *known != board);
            self.shown = None;
            return None;
        }
        // Java cuts the blocks off.
        let blocks = middle(board).distance(feet).floor();
        if blocks <= ARRIVED || !wanted {
            self.shown = None;
            return None;
        }
        let [x, y, z] = board.to_array().map(|part| part.to_string());
        let blocks = blocks.to_string();
        Some(t("guild.board_distance", &[&x, &y, &z, &blocks]))
    }
}

/// The line in the middle over the hotbar.
pub fn draw(elements: &mut Vec<MenuElement>, (sw, sh, gs): (f32, f32, f32), line: String) {
    elements.push(MenuElement::McText {
        x: sw / 2.0,
        y: sh - UP * gs,
        spans: vec![TextSpan::new(line, rgb(COLOR))],
        scale: FONT_SIZE * gs,
        centered: true,
        shadow: true,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = "minecraft:overworld";

    #[test]
    fn a_packed_place_is_read_with_its_signs() {
        let pack =
            |x: i64, y: i64, z: i64| (x & 0x3FF_FFFF) << 38 | (z & 0x3FF_FFFF) << 12 | y & 0xFFF;
        for (x, y, z) in [(38, 171, 3), (-1, -64, -30_000_000), (30_000_000, 319, 0)] {
            let want = IVec3::new(x as i32, y as i32, z as i32);
            assert_eq!(unpack(pack(x, y, z)), want);
        }
    }

    #[test]
    fn the_nearest_board_is_shown_until_one_is_there() {
        let mut boards = Boards::default();
        assert!(!boards.show(HERE, DVec3::ZERO));
        boards.remember(HERE, IVec3::new(100, 0, 0));
        boards.remember(HERE, IVec3::new(0, 0, 20));
        assert!(boards.show(HERE, DVec3::ZERO));
        assert_eq!(boards.shown, Some(IVec3::new(0, 0, 20)));
        assert!(boards.line(HERE, DVec3::ZERO, true, |_| false).is_some());
        let near = DVec3::new(0.0, 0.0, 17.0);
        assert!(boards.line(HERE, near, true, |_| false).is_none());
        assert_eq!(boards.shown, None);
    }

    #[test]
    fn a_board_that_is_gone_is_forgotten() {
        let mut boards = Boards::default();
        boards.remember(HERE, IVec3::new(0, 0, 20));
        boards.show(HERE, DVec3::ZERO);
        assert!(boards.line(HERE, DVec3::ZERO, true, |_| true).is_none());
        assert!(!boards.show(HERE, DVec3::ZERO));
        boards.remember(HERE, IVec3::new(0, 0, 20));
        assert!(!boards.show("minecraft:the_nether", DVec3::ZERO));
        for x in 0..100 {
            boards.remember(HERE, IVec3::new(x, 0, 0));
        }
        assert_eq!(boards.known.len(), MAX_BOARDS);
    }
}
