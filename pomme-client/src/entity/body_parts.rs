//! Modded entities made of separate pieces, Forge's `PartEntity`: a hydra's
//! heads and necks, a naga's segments. The server says where each is; each is
//! drawn and hit on its own.

use glam::DVec3;

use crate::physics::aabb::Aabb;

/// How many ticks a piece takes to reach where the server put it.
const STEPS: u8 = 3;

/// Where the server has a piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub position: DVec3,
    pub y_rot: f32,
    pub x_rot: f32,
    /// 0 for a piece that isn't there now, such as a severed head.
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Piece {
    now: Placed,
    before: Placed,
    target: Placed,
    steps: u8,
}

impl Piece {
    /// Its position, yaw and pitch.
    pub fn at(&self, partial: f32) -> (DVec3, f32, f32) {
        let (before, now) = (&self.before, &self.now);
        (
            before.position.lerp(now.position, f64::from(partial)),
            super::lerp_angle(before.y_rot, now.y_rot, partial),
            super::lerp_angle(before.x_rot, now.x_rot, partial),
        )
    }

    fn is_there(&self) -> bool {
        self.now.width > 0.0 && self.now.height > 0.0
    }
}

/// An entity's pieces, in the mod's order.
#[derive(Clone, Debug, Default)]
pub struct Body(Vec<Option<Piece>>);

impl Body {
    /// Moves the pieces to where the server has them; `None` keeps one.
    pub fn place(&mut self, parts: &[Option<Placed>]) {
        self.0.resize(parts.len(), None);
        for (piece, placed) in self.0.iter_mut().zip(parts) {
            let Some(placed) = *placed else {
                continue;
            };
            match piece {
                Some(piece) if piece.is_there() => {
                    piece.target = placed;
                    piece.now.width = placed.width;
                    piece.now.height = placed.height;
                    piece.steps = STEPS;
                }
                _ => {
                    *piece = Some(Piece {
                        now: placed,
                        before: placed,
                        target: placed,
                        steps: 0,
                    });
                }
            }
        }
    }

    pub fn tick(&mut self) {
        for piece in self.0.iter_mut().flatten() {
            piece.before = piece.now;
            if piece.steps > 0 {
                let part = 1.0 / f64::from(piece.steps);
                let (now, target) = (&mut piece.now, &piece.target);
                now.position = now.position.lerp(target.position, part);
                now.y_rot = super::lerp_angle(now.y_rot, target.y_rot, part as f32);
                now.x_rot = super::lerp_angle(now.x_rot, target.x_rot, part as f32);
                piece.steps -= 1;
            }
        }
    }

    /// The pieces that are there, with their places in the mod's order.
    pub fn shown(&self) -> impl Iterator<Item = (usize, &Piece)> + '_ {
        let pieces = self.0.iter().enumerate();
        pieces
            .filter_map(|(index, piece)| Some((index, piece.as_ref()?)))
            .filter(|(_, piece)| piece.is_there())
    }

    /// Each piece's id, position and pick box. The server numbers the pieces
    /// right after `entity`, as it makes them with it.
    pub fn boxes(&self, entity: i32) -> impl Iterator<Item = (i32, DVec3, Aabb)> + '_ {
        self.shown().filter_map(move |(index, piece)| {
            let id = entity
                .checked_add(1)?
                .checked_add(i32::try_from(index).ok()?)?;
            let Placed {
                position,
                width,
                height,
                ..
            } = piece.now;
            let aabb = Aabb::from_center(position, f64::from(width) / 2.0, f64::from(height) / 2.0);
            Some((id, position, aabb))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(x: f64, width: f32) -> Placed {
        Placed {
            position: DVec3::new(x, 0.0, 0.0),
            y_rot: 0.0,
            x_rot: 0.0,
            width,
            height: width,
        }
    }

    #[test]
    fn pieces_glide_and_missing_ones_cannot_be_hit() {
        let mut body = Body::default();
        body.place(&[Some(placed(0.0, 1.0)), Some(placed(5.0, 0.0))]);
        body.place(&[Some(placed(3.0, 1.0)), None]);
        body.tick();
        let boxes: Vec<_> = body.boxes(10).collect();
        assert_eq!(boxes.len(), 1);
        assert_eq!((boxes[0].0, boxes[0].1.x), (11, 1.0));
        body.tick();
        body.tick();
        assert_eq!(body.boxes(10).next().map(|piece| piece.1.x), Some(3.0));
        // One that appears does so at once, and ids never overflow.
        body.place(&[None, Some(placed(9.0, 2.0))]);
        assert_eq!(
            body.boxes(10).last().map(|piece| (piece.0, piece.1.x)),
            Some((12, 9.0))
        );
        assert_eq!(body.boxes(i32::MAX).count(), 0);
    }
}
