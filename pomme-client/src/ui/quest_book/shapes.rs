//! The outlines of the map's tiles, and the pack's button cut to them.

use std::collections::HashMap;
use std::rc::Rc;

use super::data::Quest;
use crate::renderer::pipelines::menu_overlay::SpriteId;
use crate::ui::common::WHITE;
use crate::ui::mod_screens::Frame;
use crate::ui::quest_board::paint::{Sign, hex};

/// The button's picture and how much of it is its edge.
const SKIN: (usize, usize) = (200, 20);
const EDGE: usize = 4;
/// The most outlines kept at hand.
const MAX_KEPT: usize = 256;
/// Smaller than this a tile is a plain square.
const PLAIN: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    Square,
    Rounded,
    Circle,
    Diamond,
    Hexagon,
    Pentagon,
    Octagon,
    Heart,
    Gear,
    None,
}

impl Shape {
    pub fn of(name: &str) -> Self {
        match name {
            "rsquare" => Self::Rounded,
            "circle" | "goal" => Self::Circle,
            "diamond" => Self::Diamond,
            "hexagon" | "challenge" => Self::Hexagon,
            "pentagon" => Self::Pentagon,
            "octagon" => Self::Octagon,
            "heart" => Self::Heart,
            "gear" => Self::Gear,
            "none" => Self::None,
            _ => Self::Square,
        }
    }

    /// Its corners in a square of one by one, if it is made of straight lines.
    fn corners(self) -> Vec<(f64, f64)> {
        match self {
            Self::Pentagon => vec![
                (0.5, 0.0),
                (1.0, 0.382),
                (0.81, 1.0),
                (0.19, 1.0),
                (0.0, 0.382),
            ],
            Self::Octagon => {
                let (near, far) = (0.293, 0.707);
                vec![
                    (near, 0.0),
                    (far, 0.0),
                    (1.0, near),
                    (1.0, far),
                    (far, 1.0),
                    (near, 1.0),
                    (0.0, far),
                    (0.0, near),
                ]
            }
            Self::Heart => heart(),
            Self::Gear => gear(),
            _ => Vec::new(),
        }
    }

    /// The parts of row `row` of `n` inside, from one column to another.
    fn row(self, corners: &[(f64, f64)], n: usize, row: usize) -> Vec<(usize, usize)> {
        let (wide, y) = (n as f64, row as f64);
        if !corners.is_empty() {
            return between(corners, wide, (y + 0.5) / wide);
        }
        let off = (y - (wide - 1.0) / 2.0).abs();
        let inset = match self {
            Self::None => return Vec::new(),
            Self::Diamond => off.ceil(),
            Self::Circle => {
                ((wide - 1.0) / 2.0 - (wide * wide / 4.0 - off * off).max(0.0).sqrt()).ceil()
            }
            Self::Hexagon => (off / 2.0).ceil(),
            Self::Rounded => {
                let round = (wide * 0.22).max(1.0);
                let down = ((y + 0.5 - wide / 2.0).abs() - (wide / 2.0 - round)).max(0.0);
                (round - (round * round - down * down).max(0.0).sqrt() - 0.5).ceil()
            }
            _ => 0.0,
        };
        let inset = (inset.max(0.0) as usize).min((n.max(1) - 1) / 2);
        vec![(inset, n - inset)]
    }

    /// Its rows at `size` units, found at twice that.
    pub fn rows(self, size: usize) -> Vec<Vec<(usize, usize)>> {
        let corners = self.corners();
        let row = |at: usize| {
            let parts = self.row(&corners, size * 2, at * 2).into_iter();
            let halves = parts.map(|(from, to)| (from.div_ceil(2), to.div_ceil(2).min(size)));
            halves.filter(|(from, to)| from < to).collect()
        };
        (0..size).map(row).collect()
    }
}

/// Where a line across at `y` is inside the corners.
fn between(corners: &[(f64, f64)], wide: f64, y: f64) -> Vec<(usize, usize)> {
    let next = corners.iter().cycle().skip(1);
    let sides = corners.iter().zip(next);
    let mut met: Vec<f64> = sides
        .filter(|(a, b)| (a.1 <= y && b.1 > y) || (b.1 <= y && a.1 > y))
        .map(|(a, b)| a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1))
        .collect();
    met.sort_by(f64::total_cmp);
    let parts = met.as_chunks::<2>().0.iter().map(|pair| {
        let from = (pair[0] * wide - 0.5).ceil().max(0.0) as usize;
        let to = ((pair[1] * wide - 0.5).floor() + 1.0).clamp(0.0, wide) as usize;
        (from, to)
    });
    parts.filter(|(from, to)| from < to).collect()
}

/// Two lobes and a point, round on both sides.
fn heart() -> Vec<(f64, f64)> {
    let mut half = vec![(0.5, 0.245)];
    let curves = [
        [(0.44, 0.11), (0.355, 0.025), (0.245, 0.025)],
        [(0.105, 0.025), (0.018, 0.15), (0.018, 0.302)],
        [(0.018, 0.52), (0.285, 0.77), (0.5, 0.975)],
    ];
    for [b, c, d] in curves {
        let a = half[half.len() - 1];
        for step in 1..=16 {
            let t = f64::from(step) / 16.0;
            let s = 1.0 - t;
            let mix = |a: f64, b: f64, c: f64, d: f64| {
                s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d
            };
            half.push((mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1)));
        }
    }
    let other: Vec<_> = half[1..half.len() - 1]
        .iter()
        .rev()
        .map(|(x, y)| (1.0 - x, *y))
        .collect();
    half.extend(other);
    half
}

/// Eight teeth.
fn gear() -> Vec<(f64, f64)> {
    let tooth = [
        (-16.0, 0.398),
        (-10.5, 0.478),
        (-8.0, 0.495),
        (8.0, 0.495),
        (10.5, 0.478),
        (16.0, 0.398),
    ];
    let all =
        (0..8).flat_map(|at| tooth.map(|(turn, far)| (f64::from(at) * 45.0 - 90.0 + turn, far)));
    all.map(|(turn, far): (f64, f64)| {
        let turn = turn.to_radians();
        (0.5 + turn.cos() * far, 0.5 + turn.sin() * far)
    })
    .collect()
}

/// A part of the tile and where in the button's picture it is from.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Patch {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    u: usize,
    v: usize,
}

pub struct Outline {
    rows: Vec<Vec<(usize, usize)>>,
    patches: Vec<Patch>,
}

/// The button's edge follows the outline: near one, a place shows what the
/// picture has as far from its own edge, and its inside is repeated.
fn patches(rows: &[Vec<(usize, usize)>]) -> Vec<Patch> {
    let size = rows.len();
    let mut inside = vec![false; size * size];
    for (y, row) in rows.iter().enumerate() {
        for &(from, to) in row {
            inside[y * size + from..y * size + to].fill(true);
        }
    }
    let far = |mut x: usize, mut y: usize, dx: isize, dy: isize| {
        let mut steps = 0;
        while steps < EDGE {
            let next = (x.checked_add_signed(dx), y.checked_add_signed(dy));
            let (Some(nx), Some(ny)) = next else { break };
            if nx >= size || ny >= size || !inside[ny * size + nx] {
                break;
            }
            (x, y) = (nx, ny);
            steps += 1;
        }
        steps
    };
    let (wide, high) = SKIN;
    let middle = |at: usize, long: usize| {
        let room = long - 2 * EDGE;
        EDGE + (at + room * EDGE - EDGE) % room
    };
    let source = |x: usize, y: usize| {
        let (left, right) = (far(x, y, -1, 0), far(x, y, 1, 0));
        let (up, down) = (far(x, y, 0, -1), far(x, y, 0, 1));
        let (across, along) = (left.min(right), up.min(down));
        let (mut u, mut v) = (middle(x, wide), middle(y, high));
        if across < EDGE && (along >= EDGE || across < along) {
            u = if left <= right {
                left
            } else {
                wide - 1 - right
            };
        } else if along < EDGE {
            v = if up <= down { up } else { high - 1 - down };
        }
        (u, v)
    };
    let mut done: Vec<Patch> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for (y, row) in rows.iter().enumerate() {
        let mut runs: Vec<Patch> = Vec::new();
        for &(from, to) in row {
            for x in from..to {
                let (u, v) = source(x, y);
                match runs.last_mut() {
                    Some(run) if run.x + run.w == x && run.u + run.w == u && run.v == v => {
                        run.w += 1;
                    }
                    _ => runs.push(Patch {
                        x,
                        y,
                        w: 1,
                        h: 1,
                        u,
                        v,
                    }),
                }
            }
        }
        let mut now = Vec::new();
        for run in runs {
            let above = open.iter().copied().find(|at| {
                let above = &done[*at];
                (above.x, above.w, above.u) == (run.x, run.w, run.u) && above.v + above.h == run.v
            });
            match above {
                Some(at) => {
                    done[at].h += 1;
                    now.push(at);
                }
                None => {
                    now.push(done.len());
                    done.push(run);
                }
            }
        }
        open = now;
    }
    done
}

/// The outlines drawn before.
#[derive(Default)]
pub struct Outlines {
    made: HashMap<(Shape, usize), Rc<Outline>>,
}

/// How a tile is shown.
#[derive(Clone, Copy, Default)]
pub struct Lit {
    pub chosen: bool,
    pub over: bool,
}

impl Outlines {
    fn get(&mut self, shape: Shape, size: usize) -> Rc<Outline> {
        if self.made.len() > MAX_KEPT {
            self.made.clear();
        }
        let made = self.made.entry((shape, size)).or_insert_with(|| {
            let rows = shape.rows(size);
            let patches = patches(&rows);
            Rc::new(Outline { rows, patches })
        });
        made.clone()
    }

    /// `QuestAppearance.draw`.
    pub fn tile(
        &mut self,
        frame: &mut Frame,
        quest: &Quest,
        (x, y): (f32, f32),
        size: usize,
        lit: Lit,
    ) {
        let long = size as f32;
        let bright = lit.chosen || lit.over;
        if size < PLAIN {
            let color = match quest {
                _ if bright => WHITE,
                quest if quest.complete => crate::ui::quest_board::paint::GREEN,
                _ => crate::ui::quest_board::paint::INK,
            };
            frame.rect([x, y, long, long], color);
            return;
        }
        let outline = self.get(quest.shape, size);
        let rows = |frame: &mut Frame, color: [f32; 4], out: f32| {
            for (at, parts) in outline.rows.iter().enumerate() {
                for &(from, to) in parts {
                    let (left, wide) = (x + from as f32, (to - from) as f32);
                    let top = y + at as f32;
                    frame.rect([left - out, top, wide + 2.0 * out, 1.0], color);
                    if out > 0.0 {
                        frame.rect([left, top - out, wide, 1.0 + 2.0 * out], color);
                    }
                }
            }
        };
        if bright {
            rows(frame, WHITE, 1.0);
        }
        let sprite = match bright {
            true => SpriteId::ButtonHover,
            false => SpriteId::ButtonNormal,
        };
        let (wide, high) = (SKIN.0 as f32, SKIN.1 as f32);
        for patch in &outline.patches {
            let uv = [
                patch.u as f32 / wide,
                patch.v as f32 / high,
                (patch.u + patch.w) as f32 / wide,
                (patch.v + patch.h) as f32 / high,
            ];
            let at = [
                x + patch.x as f32,
                y + patch.y as f32,
                patch.w as f32,
                patch.h as f32,
            ];
            frame.picture(sprite, at, uv);
        }
        if lit.over {
            rows(frame, hex(0x33FF_FFFF), 0.0);
        }
        let icon = (long / 2.0 * quest.icon_scale).round().clamp(1.0, long);
        if let Some(stack) = now_of(&quest.icons) {
            let off = ((long - icon) / 2.0).floor();
            frame.icon(x + off, y + off, icon, stack);
        }
        if quest.complete {
            rows(frame, hex(0x3900_0000), 0.0);
        } else if !quest.unlocked {
            rows(frame, hex(0x4900_0000), 0.0);
        }
    }
}

/// The marks on a tile's corners.
pub fn marks(
    frame: &mut Frame,
    quest: &Quest,
    (x, y): (f32, f32),
    size: usize,
    (ready, pinned): (bool, bool),
) {
    let long = size as f32;
    let fitted = |least: f32, most: f32| ((long + 2.0) / 2.0).floor().clamp(least, most);
    if size >= 14 && quest.complete && !ready {
        let side = fitted(5.0, 10.0);
        let at = (x + long - side + 1.0, y + long - side + 1.0);
        outlined(frame, Sign::Done, at, side, (0xFF7E_D957, 0xFF14_2114));
    } else if size >= 14 && !quest.complete && !quest.unlocked {
        let side = fitted(5.0, 8.0);
        let at = (x + long - side + 1.0, y + long - side + 1.0);
        lock(frame, at, side);
    }
    if size < 14 {
        return;
    }
    let side = ((long + 4.0) / 2.0).floor().clamp(6.0, 12.0);
    let (out, in_from_top) = if size >= 18 {
        (3.0, 2.0)
    } else {
        (2.0, side - 1.0)
    };
    let top = y - in_from_top;
    if ready {
        let at = (x + long + out - side, top);
        shaded(frame, Sign::Gift, at, side, (0xFFFF_C956, 0xFF47_3318));
    }
    if pinned {
        let at = (x - out, top);
        shaded(frame, Sign::Pinned, at, side, (0xFFFF_CF63, 0xFF35_2918));
    }
}

fn outlined(
    frame: &mut Frame,
    sign: Sign,
    (x, y): (f32, f32),
    side: f32,
    (color, dark): (u32, u32),
) {
    for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
        sign.scaled(frame, (x + dx, y + dy), side, hex(dark));
    }
    sign.scaled(frame, (x, y), side, hex(color));
}

fn shaded(frame: &mut Frame, sign: Sign, (x, y): (f32, f32), side: f32, (color, dark): (u32, u32)) {
    let step = side / 12.0;
    sign.scaled(frame, (x + step, y + step), side, hex(dark));
    sign.scaled(frame, (x, y), side, hex(color));
}

/// A bow over a box with a keyhole.
fn lock(frame: &mut Frame, (x, y): (f32, f32), side: f32) {
    let thick = (side / 7.0).floor().max(1.0);
    let inset = (side / 4.0).floor().max(1.0);
    let half = (side / 2.0).floor().max(2.0);
    let parts = [
        [x + inset, y + thick, side - 2.0 * inset, thick],
        [x + inset, y + thick, thick, half - thick],
        [x + side - inset - thick, y + thick, thick, half - thick],
        [x + thick, y + half, side - 2.0 * thick, side - half],
    ];
    for [x, y, w, h] in parts {
        frame.rect([x - 1.0, y, w + 2.0, h], hex(0xFF21_1517));
        frame.rect([x, y - 1.0, w, h + 2.0], hex(0xFF21_1517));
    }
    for part in parts {
        frame.rect(part, hex(0xFFC3_C8CE));
    }
    let hole = [
        x + ((side - thick) / 2.0).floor(),
        y + half + thick,
        thick,
        (side - half - 2.0 * thick).max(0.0),
    ];
    frame.rect(hole, hex(0xFF30_3339));
}

/// The one of several items on show now: two seconds each.
pub fn now_of(icons: &[pomme_item::ItemStackData]) -> Option<&pomme_item::ItemStackData> {
    let at = millis() / 2000;
    icons.get((at % icons.len().max(1) as u64) as usize)
}

/// Time for what moves in the journal.
pub fn millis() -> u64 {
    static START: std::sync::LazyLock<std::time::Instant> =
        std::sync::LazyLock::new(std::time::Instant::now);
    START.elapsed().as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Shape; 10] = [
        Shape::Square,
        Shape::Rounded,
        Shape::Circle,
        Shape::Diamond,
        Shape::Hexagon,
        Shape::Pentagon,
        Shape::Octagon,
        Shape::Heart,
        Shape::Gear,
        Shape::None,
    ];

    #[test]
    fn a_shape_stays_in_its_square_and_is_covered_once() {
        for shape in ALL {
            for size in [1, 2, 12, 26, 33, 97] {
                let rows = shape.rows(size);
                let area: usize = rows.iter().flatten().map(|(from, to)| to - from).sum();
                assert!(rows.iter().flatten().all(|(_, to)| *to <= size));
                let patches = patches(&rows);
                let drawn: usize = patches.iter().map(|patch| patch.w * patch.h).sum();
                assert_eq!(area, drawn);
                assert!((patches.iter()).all(|p| p.u + p.w <= SKIN.0 && p.v + p.h <= SKIN.1));
                assert_eq!(area == 0, shape == Shape::None);
            }
        }
    }

    #[test]
    fn a_square_shows_the_button_edge_to_edge() {
        let patches = patches(&Shape::Square.rows(26));
        let at = |x: usize, y: usize| {
            let holds = |p: &&Patch| (p.x..p.x + p.w).contains(&x) && (p.y..p.y + p.h).contains(&y);
            let patch = patches.iter().find(holds).unwrap();
            (patch.u + x - patch.x, patch.v + y - patch.y)
        };
        assert_eq!(at(0, 10).0, 0);
        assert_eq!(at(25, 10).0, 199);
        assert_eq!(at(10, 0).1, 0);
        assert_eq!(at(10, 25).1, 19);
    }
}
