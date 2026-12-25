//! The book over an enchanting table and on a lectern: vanilla
//! `EnchantingTableBlockEntity.bookAnimationTick`, `EnchantTableRenderer`,
//! `LecternRenderer` and `BookModel.setupAnim`.

use std::f32::consts::{PI, TAU};

use glam::{DVec3, Mat4, Vec3};
use pomme_registry::builtin::BlockEntityKind;

use crate::world::block::PropMap;
use crate::world::chunk::ChunkStore;

/// How far from the table's middle a player opens its book.
const NEAR: f64 = 3.0;

/// The book's animation, which the client works out for itself. The `prev_`
/// ones are the last tick's.
#[derive(Clone, Copy, Debug, Default)]
pub struct EnchantingBook {
    time: i32,
    flip: f32,
    prev_flip: f32,
    /// Where the pages flip to, and how fast.
    flip_to: f32,
    flip_speed: f32,
    open: f32,
    prev_open: f32,
    turn: f32,
    prev_turn: f32,
    turn_to: f32,
}

/// `angle` between half a turn left and half a turn right.
fn wrapped(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

impl EnchantingBook {
    /// `bookAnimationTick`, `player` being where the nearest one is from the
    /// table's middle if that is near.
    fn tick(&mut self, player: Option<DVec3>) {
        self.prev_open = self.open;
        self.prev_turn = self.turn;
        if let Some(away) = player {
            self.turn_to = away.z.atan2(away.x) as f32;
            self.open += 0.1;
            if self.open < 0.5 || fastrand::i32(0..40) == 0 {
                let mut pages = 0;
                while pages == 0 {
                    pages = fastrand::i32(0..4) - fastrand::i32(0..4);
                }
                self.flip_to += pages as f32;
            }
        } else {
            self.turn_to += 0.02;
            self.open -= 0.1;
        }
        self.turn = wrapped(self.turn);
        self.turn_to = wrapped(self.turn_to);
        self.turn += wrapped(self.turn_to - self.turn) * 0.4;
        self.open = self.open.clamp(0.0, 1.0);
        self.time += 1;
        self.prev_flip = self.flip;
        let speed = ((self.flip_to - self.flip) * 0.4).clamp(-0.2, 0.2);
        self.flip_speed += (speed - self.flip_speed) * 0.9;
        self.flip += self.flip_speed;
    }

    /// `EnchantTableRenderer.submit`.
    pub fn pose(&self, partial_tick: f32) -> BookPose {
        let lerp = |from: f32, to: f32| from + (to - from) * partial_tick;
        let time = self.time as f32 + partial_tick;
        let turn = self.prev_turn + wrapped(self.turn - self.prev_turn) * partial_tick;
        let flip = lerp(self.prev_flip, self.flip);
        let page = |shift: f32| (flip + shift).rem_euclid(1.0) * 1.6 - 0.3;
        let height = 0.75 + 0.1 + (time * 0.1).sin() * 0.01;
        BookPose {
            place: Mat4::from_translation(Vec3::new(0.5, height, 0.5))
                * Mat4::from_rotation_y(-turn)
                * Mat4::from_rotation_z(80.0f32.to_radians()),
            angle: spread(time, lerp(self.prev_open, self.open)),
            pages: [page(0.25), page(0.75)].map(|page| page.clamp(0.0, 1.0)),
        }
    }
}

/// `BookModel.setupAnim`'s angle between the lids.
fn spread(time: f32, open: f32) -> f32 {
    ((time * 0.02).sin() * 0.1 + 1.25) * open
}

/// The book as a frame draws it.
#[derive(Clone, Copy, Debug)]
pub struct BookPose {
    /// From the block's corner.
    pub place: Mat4,
    angle: f32,
    /// How far the two loose pages have turned, 0 to 1.
    pages: [f32; 2],
}

impl BookPose {
    /// `LecternRenderer.submit`, if the lectern holds a book.
    pub fn on_lectern(props: &PropMap) -> Option<Self> {
        if props.get("has_book") != Some("true") {
            return None;
        }
        // `facing.getClockWise().toYRot()`.
        let turn: f32 = match props.get("facing")? {
            "north" => 270.0,
            "east" => 0.0,
            "south" => 90.0,
            _ => 180.0,
        };
        Some(Self {
            place: Mat4::from_translation(Vec3::new(0.5, 1.0625, 0.5))
                * Mat4::from_rotation_y(-turn.to_radians())
                * Mat4::from_rotation_z(67.5f32.to_radians())
                * Mat4::from_translation(Vec3::new(0.0, -0.125, 0.0)),
            angle: spread(0.0, 1.2),
            pages: [0.1, 0.9],
        })
    }

    /// Each part's Y rotation and X offset in pixels, in `bake_book_model`'s
    /// order.
    pub fn parts(&self) -> [(f32, f32); 7] {
        let angle = self.angle;
        let x = angle.sin();
        let [first, second] = self.pages.map(|page| (angle - angle * 2.0 * page, x));
        [
            (PI + angle, 0.0),
            (-angle, 0.0),
            (PI / 2.0, 0.0),
            (angle, x),
            (-angle, x),
            first,
            second,
        ]
    }
}

/// `Level.tickBlockEntities` for the enchanting tables.
pub fn tick_books(chunks: &mut ChunkStore, players: &[DVec3]) {
    let entities = &mut chunks.block_entities;
    for pos in entities.positions(BlockEntityKind::EnchantingTable) {
        let middle = pos.center();
        let nearest = players
            .iter()
            .map(|player| *player - middle)
            .filter(|away| away.length_squared() < NEAR * NEAR)
            .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
        if let Some(book) = entities
            .get_mut(&pos)
            .and_then(|entity| entity.book.as_mut())
        {
            book.tick(nearest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_book_opens_toward_a_player_and_closes_again() {
        let mut book = EnchantingBook::default();
        for _ in 0..40 {
            book.tick(Some(DVec3::new(0.0, 0.0, 2.0)));
        }
        assert_eq!(book.open, 1.0);
        assert!((book.turn - PI / 2.0).abs() < 0.01);
        for _ in 0..10 {
            book.tick(None);
        }
        assert!(book.open < 0.001);
        assert!(book.pose(1.0).angle < 0.01);
    }

    #[test]
    fn only_a_lectern_with_a_book_shows_one() {
        let props = |has| PropMap::from_pairs(vec![("facing", "north"), ("has_book", has)]);
        assert!(BookPose::on_lectern(&props("false")).is_none());
        assert!(BookPose::on_lectern(&props("true")).is_some());
    }
}
