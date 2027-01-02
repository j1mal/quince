//! The minimap and world map of a pack that has Xaero's. Everything on them
//! comes from chunks the client has seen.
//!
//! The map is a square of the sprite atlas that wraps around: a block's texel
//! is its position modulo the square's side, so moving only draws the chunks
//! that come in.

mod ground;
pub mod icons;
mod points;
pub mod quests;
pub mod screen;
mod store;
pub mod waystones;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::DVec3;

use self::ground::{NOTHING, Painter, Tile, lit, shade};
use self::icons::Brush;
use self::points::{Naming, Points};
use self::store::Store;
use super::common::{FONT_SIZE, WHITE};
use super::text::TextSpan;
use crate::pack_features::Feature;
use crate::position::ChunkPos;
use crate::renderer::distant::colors::DistantColors;
use crate::renderer::pipelines::map_patch::{MAP_SIDE, MapUpload, TILE_SIDE};
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId};
use crate::world::chunk::ChunkStore;
use crate::world::waypoints::WaypointCamera;

/// Tiles along the picture's side.
const SLOTS: i32 = (MAP_SIDE / TILE_SIDE) as i32;
/// Chunks looked at each tick.
const SCANS: usize = 4;
/// Ticks before a chunk is looked at again.
const RESCAN: u64 = 20;
/// Chunks around the player whose caves are looked at.
const CAVE_REACH: i32 = 5;
/// Ticks under a roof, or out from it, before the map follows; Xaero waits a
/// second.
const CAVE_DELAY: u32 = 20;
/// Tiles drawn into the picture in a frame.
const HUD_UPLOADS: usize = 64;

/// Whether the pack has any map.
pub fn in_pack() -> bool {
    Feature::Minimap.is_on() || Feature::WorldMap.is_on()
}

/// Where a server's or world's map goes, given its distant terrain's folder.
pub fn folder(distant: Option<&Path>) -> Option<PathBuf> {
    in_pack().then_some(distant?.join("map"))
}

/// A tile of the picture: `level` halvings of the ground, `pos` in tiles.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Slot {
    pos: ChunkPos,
    level: u32,
    cave: bool,
    /// [`day_steps`].
    day: u8,
}

/// The world, for looking at its chunks.
pub struct Level<'a> {
    pub chunks: &'a ChunkStore,
    pub dimension: &'a str,
    pub eye: DVec3,
    pub has_sky: bool,
    pub dead: bool,
}

/// What of it lies over the game.
pub enum Screen {
    World(screen::View),
    Name(Naming),
    /// The waypoints, and the page shown.
    List(usize),
}

#[derive(Default)]
pub struct Map {
    pub screen: Option<Screen>,
    pub points: Points,
    pub quests: quests::Quests,
    store: Store,
    painter: Option<Painter>,
    dimension: String,
    slots: Vec<Option<Slot>>,
    uploads: Vec<MapUpload>,
    /// The picture's own count of being made anew.
    picture: u32,
    /// When each chunk was last looked at.
    scanned: HashMap<ChunkPos, u64>,
    /// The game's tick last seen.
    ticked: Option<u64>,
    now: u64,
    caves: HashMap<ChunkPos, CaveTile>,
    in_cave: bool,
    cave_changing: u32,
}

struct CaveTile {
    top: i32,
    scanned: u64,
    tile: Box<Tile>,
}

impl Map {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            points: Points::new(folder.clone()),
            store: Store::new(folder),
            ..Self::default()
        }
    }

    pub fn open_world(&mut self) {
        self.screen = Some(Screen::World(Default::default()));
    }

    pub fn open_list(&mut self) {
        self.screen = Some(Screen::List(0));
    }

    /// Asks for the name of a waypoint at `at`.
    pub fn open_new(&mut self, at: DVec3) {
        self.screen = Some(Screen::Name(Naming::new(at.floor().as_ivec3())));
    }

    pub fn wants_text(&self) -> bool {
        matches!(self.screen, Some(Screen::Name(_)))
    }

    pub fn take_uploads(&mut self) -> Vec<MapUpload> {
        std::mem::take(&mut self.uploads)
    }

    /// Everything is to be drawn again when the picture was made anew.
    pub fn sync_picture(&mut self, picture: u32) {
        if self.picture != picture {
            self.picture = picture;
            self.slots.clear();
        }
    }

    /// Once a tick: looks at a few chunks.
    pub fn tick(&mut self, now: u64, level: &Level, colors: impl FnOnce() -> Arc<DistantColors>) {
        if self.ticked == Some(now) {
            return;
        }
        self.ticked = Some(now);
        self.now += 1;
        if self.dimension != level.dimension {
            self.dimension = level.dimension.to_owned();
            self.store.enter(level.dimension);
            self.points.enter(level.dimension);
            self.slots.clear();
            self.scanned.clear();
            self.caves.clear();
            self.in_cave = false;
        }
        if self.store.update() {
            self.slots.clear();
        }
        self.points.follow(level.eye, level.dead);
        let eye = level.eye.floor().as_ivec3();
        let here = ChunkPos::new(eye.x.div_euclid(16), eye.z.div_euclid(16));
        let roofed = (-1..=1).all(|x| {
            (-1..=1).all(|z| {
                level
                    .chunks
                    .motion_blocking_height(eye.x + x, eye.z + z)
                    .saturating_sub(1)
                    > eye.y
            })
        });
        let dark = level.chunks.get_sky_light(eye.x, eye.y, eye.z) == 0;
        // The Nether is all cave, and is remembered as such.
        let all_cave = !level.has_sky && roofed;
        self.follow_roof(level.has_sky && roofed && dark);

        let mut due = self.due_chunks(level.chunks, here);
        let mut due_caves = Vec::new();
        if self.in_cave {
            due_caves = self.due_caves(level.chunks, here, eye.y);
            due.truncate(1);
        }
        if due.is_empty() && due_caves.is_empty() {
            return;
        }
        let painter = match &mut self.painter {
            Some(painter) => {
                painter.update(colors());
                painter
            }
            none => none.insert(Painter::new(colors())),
        };
        let mut changed = Vec::new();
        for pos in due {
            self.scanned.insert(pos, self.now);
            let top = all_cave.then_some(eye.y);
            // What has only its sky loaded says nothing about the ground.
            if let Some(tile) = painter.scan(level.chunks, pos, top)
                && !tile.is_empty()
                && self.store.set(pos, tile)
            {
                changed.push((pos, false));
            }
        }
        for pos in due_caves {
            if let Some(tile) = painter.scan(level.chunks, pos, Some(eye.y)) {
                let old = self.caves.get(&pos);
                if old.is_none_or(|old| old.tile != tile) {
                    changed.push((pos, true));
                }
                let cave = CaveTile {
                    top: eye.y,
                    scanned: self.now,
                    tile,
                };
                self.caves.insert(pos, cave);
            }
        }
        for (pos, cave) in changed {
            self.redraw(pos, cave);
        }
    }

    fn follow_roof(&mut self, roofed: bool) {
        if roofed == self.in_cave {
            self.cave_changing = 0;
            return;
        }
        self.cave_changing += 1;
        if self.cave_changing >= CAVE_DELAY {
            self.cave_changing = 0;
            self.in_cave = roofed;
            self.caves.clear();
        }
    }

    /// The chunks to look at now: the nearest not seen yet, else those seen
    /// longest ago.
    fn due_chunks(&mut self, chunks: &ChunkStore, here: ChunkPos) -> Vec<ChunkPos> {
        let mut due: Vec<(bool, u64, ChunkPos)> = chunks
            .loaded_positions()
            .filter_map(|pos| {
                let far = distance(pos, here);
                match self.scanned.get(&pos) {
                    None => Some((false, far, pos)),
                    Some(&at) if self.now - at >= RESCAN => Some((true, at + far * 8, pos)),
                    Some(_) => None,
                }
            })
            .collect();
        let count = SCANS.min(due.len());
        if count < due.len() {
            due.select_nth_unstable_by_key(count, |&(seen, order, _)| (seen, order));
            due.truncate(count);
        }
        // Chunks left behind are new again when they come back.
        if self.now.is_multiple_of(600) {
            self.scanned
                .retain(|pos, _| chunks.get_chunk(pos).is_some());
        }
        due.into_iter().map(|(.., pos)| pos).collect()
    }

    fn due_caves(&mut self, chunks: &ChunkStore, here: ChunkPos, top: i32) -> Vec<ChunkPos> {
        self.caves
            .retain(|&pos, _| distance(pos, here) <= CAVE_REACH as u64 + 1);
        let mut due: Vec<(u64, ChunkPos)> = square(here, CAVE_REACH)
            .filter(|pos| chunks.get_chunk(pos).is_some())
            .filter(|pos| {
                self.caves
                    .get(pos)
                    .is_none_or(|cave| cave.top != top || self.now - cave.scanned >= RESCAN)
            })
            .map(|pos| (distance(pos, here), pos))
            .collect();
        due.sort_unstable_by_key(|&(far, _)| far);
        // The oldest of the far ones get their turn too.
        due.truncate(SCANS * 2);
        due.into_iter().map(|(_, pos)| pos).collect()
    }

    /// The chunk at `pos` changed; so do the slopes of those east and south.
    fn redraw(&mut self, pos: ChunkPos, cave: bool) {
        for (x, z) in [(0, 0), (1, 0), (0, 1)] {
            for level in 0..=screen::MAX_LEVEL {
                let pos = ChunkPos::new((pos.x + x) >> level, (pos.z + z) >> level);
                if let Some(drawn) = self.slots.get_mut(slot_index(pos))
                    && drawn
                        .is_some_and(|slot| (slot.pos, slot.level, slot.cave) == (pos, level, cave))
                {
                    *drawn = None;
                }
            }
        }
    }

    fn tile(&mut self, pos: ChunkPos, cave: bool) -> Option<&Tile> {
        if cave {
            self.caves.get(&pos).map(|cave| &*cave.tile)
        } else {
            self.store.tile(pos)
        }
    }

    /// Draws the ground `half` blocks around `center` into `rect` of the
    /// screen, `texel` pixels to a texel of `1 << level` blocks.
    fn draw(&mut self, elements: &mut Vec<MenuElement>, ground: &Ground) {
        let blocks = f64::from(1 << ground.level);
        let [x, y, w, h] = ground.rect;
        let texel = f64::from(ground.texel);
        let left = ground.center.0 / blocks - f64::from(w) / 2.0 / texel;
        let top = ground.center.1 / blocks - f64::from(h) / 2.0 / texel;
        let (across, down) = (f64::from(w) / texel, f64::from(h) / texel);
        self.fill(ground, [left, top, left + across, top + down]);

        let side = f64::from(MAP_SIDE);
        for (from_x, to_x) in spans(left, across, side) {
            for (from_y, to_y) in spans(top, down, side) {
                let (cell_x, cell_y) = ((from_x / side).floor(), (from_y / side).floor());
                elements.push(MenuElement::SubImage {
                    x: x + ((from_x - left) * texel) as f32,
                    y: y + ((from_y - top) * texel) as f32,
                    w: ((to_x - from_x) * texel) as f32,
                    h: ((to_y - from_y) * texel) as f32,
                    sprite: SpriteId::ModMap,
                    src_rect: [
                        (from_x / side - cell_x) as f32,
                        (from_y / side - cell_y) as f32,
                        (to_x / side - cell_x) as f32,
                        (to_y / side - cell_y) as f32,
                    ],
                    tint: WHITE,
                });
            }
        }
    }

    /// Brings the tiles over `texels` into the picture, a few a frame.
    fn fill(&mut self, ground: &Ground, texels: [f64; 4]) {
        self.slots.resize((SLOTS * SLOTS) as usize, None);
        let [x0, z0, x1, z1] =
            texels.map(|t| (t / f64::from(TILE_SIDE)).floor().clamp(-1e8, 1e8) as i32);
        let mut left = ground.uploads;
        for z in z0..=z1.min(z0 + SLOTS - 1) {
            for x in x0..=x1.min(x0 + SLOTS - 1) {
                let slot = Slot {
                    pos: ChunkPos::new(x, z),
                    level: ground.level,
                    cave: ground.cave,
                    day: ground.day,
                };
                let index = slot_index(slot.pos);
                if self.slots[index] == Some(slot) || left == 0 {
                    continue;
                }
                left -= 1;
                let rgba = self.paint(slot);
                self.slots[index] = Some(slot);
                self.uploads.push(MapUpload {
                    x: x.rem_euclid(SLOTS) as u32 * TILE_SIDE,
                    y: z.rem_euclid(SLOTS) as u32 * TILE_SIDE,
                    rgba,
                });
            }
        }
    }

    fn paint(&mut self, slot: Slot) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((TILE_SIDE * TILE_SIDE * 4) as usize);
        let side = TILE_SIDE as i32;
        // A chunk's edges look at the chunks west and north of it.
        let mut row_heights = [NOTHING; TILE_SIDE as usize];
        for z in 0..side {
            let mut west = NOTHING;
            for x in -1..side {
                let block_x = (slot.pos.x * side + x) << slot.level;
                let block_z = (slot.pos.z * side + z) << slot.level;
                if z == 0 && x >= 0 {
                    let north = self.block(block_x, block_z - (1 << slot.level), slot.cave);
                    row_heights[x as usize] = north.map_or(NOTHING, |(_, height, _)| height);
                }
                let block = self.block(block_x, block_z, slot.cave);
                let height = block.map_or(NOTHING, |(_, height, _)| height);
                if x >= 0 {
                    let north = std::mem::replace(&mut row_heights[x as usize], height);
                    match block.filter(|_| height != NOTHING) {
                        Some(([r, g, b], _, light)) => {
                            let [sr, sg, sb] = shade(height, west, north);
                            let light = lit(f32::from(slot.day) / f32::from(DAY), light);
                            let channel = |c: u8, s: f32| (f32::from(c) * s * light) as u8;
                            rgba.extend([channel(r, sr), channel(g, sg), channel(b, sb), 255]);
                        }
                        None => rgba.extend([0; 4]),
                    }
                }
                west = height;
            }
        }
        rgba
    }

    fn block(&mut self, x: i32, z: i32, cave: bool) -> Option<([u8; 3], i16, u8)> {
        let pos = ChunkPos::new(x.div_euclid(16), z.div_euclid(16));
        let tile = self.tile(pos, cave)?;
        let at = (z.rem_euclid(16) * 16 + x.rem_euclid(16)) as usize;
        Some((tile.colors[at], tile.heights[at], tile.lights[at]))
    }

    /// The minimap in the top right corner, laid out as Xaero's.
    pub fn build_hud(&mut self, elements: &mut Vec<MenuElement>, hud: &Hud) {
        let shown = hud.shown;
        let side = (hud.screen.1 * 0.242 / 2.0).round() * 2.0;
        let unit = (hud.gs * 2.0 / 3.0).round().max(1.0);
        let texel = PIXELS_PER_BLOCK * side / 174.0;
        // In the pixels of a map at Xaero's usual size.
        let pixel = f64::from(unit) / 2.0;
        let (zoom, wide) = (f64::from(texel) / pixel, f64::from(side) / pixel);
        self.points.quests = self.quests.on_minimap(shown.at, zoom, wide);
        let brush = Brush {
            unit,
            cave: self.in_cave,
            width: hud.width,
        };
        self.points
            .draw_in_world(elements, hud.screen, &brush, hud.camera, shown.at);
        let frame = unit * 3.0;
        let x = hud.screen.0 - side - frame - unit * 4.0;
        let y = frame + unit * 5.0 + hud.top;
        for (out, color) in [(frame, BLACK), (frame - unit, FRAME), (unit, BLACK)] {
            let size = side + out * 2.0;
            elements.push(rect([x - out, y - out, size, size], color));
        }
        self.draw(
            elements,
            &Ground {
                center: (shown.at.x, shown.at.z),
                rect: [x, y, side, side],
                texel,
                level: 0,
                cave: self.in_cave,
                day: if self.in_cave { 0 } else { shown.day },
                uploads: HUD_UPLOADS,
            },
        );
        let middle = (x + side / 2.0, y + side / 2.0);
        let reach = side / 2.0;
        elements.push(MenuElement::ScissorPush {
            x,
            y,
            w: side,
            h: side,
        });
        for dot in &shown.dots {
            let dx = (dot.at.x - shown.at.x) as f32 * texel;
            let dz = (dot.at.z - shown.at.z) as f32 * texel;
            if dx.abs() < reach && dz.abs() < reach {
                dot.draw(elements, (middle.0 + dx, middle.1 + dz), &brush);
            }
        }
        elements.push(MenuElement::ScissorPop);
        // Those too far for it wait on its frame.
        let edge = side / 2.0 + unit;
        self.points.draw_on_map(elements, &brush, |at| {
            let dx = (at.x - shown.at.x) as f32 * texel;
            let dz = (at.z - shown.at.z) as f32 * texel;
            let over = (dx.abs().max(dz.abs()) / edge).max(1.0);
            Some((middle.0 + dx / over, middle.1 + dz / over))
        });
        let edge = side / 2.0 - unit * 7.5;
        for (letter, dx, dz) in [
            ("N", 0.0, -1.0),
            ("S", 0.0, 1.0),
            ("W", -1.0, 0.0),
            ("E", 1.0, 0.0),
        ] {
            let (cx, cy) = (middle.0 + dx * edge, middle.1 + dz * edge + unit);
            elements.push(rect(
                [cx - unit * 4.0, cy - unit * 5.0, unit * 8.0, unit * 9.5],
                [0.0, 0.0, 0.0, 0.75],
            ));
            elements.push(text(cx, cy - unit * 4.0, letter.to_owned(), unit));
        }
        push_arrow(elements, middle, shown.yaw, unit);

        let block = shown.at.floor().as_ivec3();
        let mut line_y = y + side + frame + unit * 6.0;
        let position = format!("{}, {}, {}", block.x, block.y, block.z);
        // Xaero counts its frame in.
        let fits = |line: &str| (hud.width)(line, FONT_SIZE * unit) <= side + unit * 18.0;
        for line in std::iter::once(position).chain(broken(hud.biome, fits)) {
            elements.push(text(middle.0, line_y, line, unit));
            line_y += unit * 10.0;
        }
    }
}

/// The lines of `words` below the map, broken where one more word is too wide.
fn broken(words: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in words.split(' ') {
        match lines.last_mut() {
            Some(line) if fits(&format!("{line} {word}")) => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// Screen pixels a block takes on a 174 pixel wide map.
const PIXELS_PER_BLOCK: f32 = 1.5;
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const FRAME: [f32; 4] = [0.4, 0.4, 0.4, 1.0];
const RED: [f32; 4] = [0.8, 0.1, 0.1, 1.0];
const SHADOW: [f32; 4] = [0.0, 0.0, 0.0, 0.5];

/// What to draw of the ground, and where.
struct Ground {
    /// The block in the middle.
    center: (f64, f64),
    rect: [f32; 4],
    /// Pixels a texel takes.
    texel: f32,
    /// A texel is `1 << level` blocks wide.
    level: u32,
    cave: bool,
    day: u8,
    uploads: usize,
}

pub struct Hud<'a> {
    pub screen: (f32, f32),
    pub gs: f32,
    /// Pixels taken above it, by the effects' icons.
    pub top: f32,
    pub biome: &'a str,
    pub shown: &'a screen::Shown,
    pub camera: &'a WaypointCamera,
    /// How wide a text is at a font size.
    pub width: &'a dyn Fn(&str, f32) -> f32,
}

/// A biome's name in the player's language.
pub fn biome_name(id: &str) -> String {
    let key = format!("biome.{}", id.replace([':', '/'], "."));
    crate::lang::translate(&key).map_or(key, ToString::to_string)
}

/// The sky's light at noon, [`day_steps`].
const DAY: u8 = 11;

/// How light the sky is when it's `darken` levels darker than at noon.
pub fn day_steps(darken: u8) -> u8 {
    DAY - darken.min(DAY)
}

fn distance(a: ChunkPos, b: ChunkPos) -> u64 {
    let (x, z) = (a.x.abs_diff(b.x), a.z.abs_diff(b.z));
    u64::from(x.max(z))
}

fn square(center: ChunkPos, reach: i32) -> impl Iterator<Item = ChunkPos> {
    (-reach..=reach)
        .flat_map(move |z| (-reach..=reach).map(move |x| ChunkPos::new(center.x + x, center.z + z)))
}

fn slot_index(pos: ChunkPos) -> usize {
    (pos.z.rem_euclid(SLOTS) * SLOTS + pos.x.rem_euclid(SLOTS)) as usize
}

/// `from` and the `length` after it, cut where the picture wraps around.
fn spans(from: f64, length: f64, side: f64) -> Vec<(f64, f64)> {
    let to = from + length.min(side);
    let cut = ((from / side).floor() + 1.0) * side;
    if cut < to {
        vec![(from, cut), (cut, to)]
    } else {
        vec![(from, to)]
    }
}

fn rect([x, y, w, h]: [f32; 4], color: [f32; 4]) -> MenuElement {
    MenuElement::Rect {
        x,
        y,
        w,
        h,
        corner_radius: 0.0,
        color,
    }
}

fn text(x: f32, y: f32, line: String, unit: f32) -> MenuElement {
    MenuElement::TextSpans {
        x,
        y,
        spans: vec![TextSpan::new(line, WHITE)],
        scale: FONT_SIZE * unit,
        centered: true,
    }
}

/// The player's arrow, `yaw` degrees around from south.
fn push_arrow(elements: &mut Vec<MenuElement>, (x, y): (f32, f32), yaw: f32, unit: f32) {
    let (sin, cos) = (yaw + 180.0).to_radians().sin_cos();
    // Its shadow lies a little lower on the screen.
    for (lower, color) in [(unit * 0.5, SHADOW), (0.0, RED)] {
        let corner = |(cx, cy): (f32, f32)| {
            let (cx, cy) = (cx * unit, cy * unit);
            (x + cx * cos - cy * sin, y + lower + cx * sin + cy * cos)
        };
        let [tip, right, notch, left] =
            [(0.0, -8.0), (5.0, 2.0), (0.0, -0.5), (-5.0, 2.0)].map(corner);
        for half in [[tip, right, notch], [tip, notch, left]] {
            push_triangle(elements, half, color);
        }
    }
}

/// A triangle as rows a pixel high.
fn push_triangle(elements: &mut Vec<MenuElement>, corners: [(f32, f32); 3], color: [f32; 4]) {
    let ys = corners.map(|(_, y)| y);
    let top = ys.iter().copied().fold(f32::INFINITY, f32::min).floor();
    let bottom = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max).ceil();
    for row in 0..(bottom - top).clamp(0.0, 200.0) as i32 {
        let y = top + row as f32 + 0.5;
        let (mut from, mut to) = (f32::INFINITY, f32::NEG_INFINITY);
        for i in 0..3 {
            let (a, b) = (corners[i], corners[(i + 1) % 3]);
            if (a.1 <= y) != (b.1 <= y) {
                let x = a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0);
                from = from.min(x);
                to = to.max(x);
            }
        }
        if from < to {
            elements.push(rect([from, y - 0.5, to - from, 1.0], color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_biome_name_takes_two_lines() {
        let fits = |line: &str| line.len() <= 14;
        assert_eq!(broken("Dark Forest", fits), ["Dark Forest"]);
        assert_eq!(
            broken("Dense Mushroom Forest", fits),
            ["Dense Mushroom", "Forest"]
        );
    }

    #[test]
    fn the_picture_is_cut_where_it_wraps() {
        assert_eq!(spans(10.0, 20.0, 1024.0), [(10.0, 30.0)]);
        assert_eq!(spans(-5.0, 20.0, 1024.0), [(-5.0, 0.0), (0.0, 15.0)]);
        assert_eq!(slot_index(ChunkPos::new(-1, 0)), SLOTS as usize - 1);
    }

    #[test]
    fn a_drawn_tile_is_drawn_again_only_when_it_changes() {
        let mut map = Map::default();
        let ground = Ground {
            center: (8.0, 8.0),
            rect: [0.0, 0.0, 16.0, 16.0],
            texel: 1.0,
            level: 0,
            cave: false,
            day: DAY,
            uploads: 64,
        };
        let mut elements = Vec::new();
        map.draw(&mut elements, &ground);
        assert_eq!(elements.len(), 1);
        assert_eq!(map.take_uploads().len(), 4);
        map.draw(&mut elements, &ground);
        assert!(map.take_uploads().is_empty());
        map.redraw(ChunkPos::new(0, 0), false);
        map.draw(&mut elements, &ground);
        assert_eq!(map.take_uploads().len(), 3);
    }

    #[test]
    fn the_arrow_is_finite_whatever_the_yaw() {
        let mut elements = Vec::new();
        for yaw in [0.0, 45.0, -720.0, f32::NAN] {
            push_arrow(&mut elements, (50.0, 50.0), yaw, 2.0);
        }
        assert!(elements.len() < 1000);
    }
}
