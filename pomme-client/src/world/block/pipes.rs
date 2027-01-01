//! The boxes of GregTech's pipes and cables, which its block entities decide
//! (`PipeBlock.getShape`): the middle, an arm to each side it is joined to and
//! the plates of its covers. They are the whole block to one who holds what
//! works on them, so that the grid of `tool_grid.rs` has a face to be on.
// TODO: a cover that lets a pipe through gives it an arm there, and one who
// sneaks with an empty hand sees a pipe with covers as a whole block.

use serde::Deserialize;
use simdnbt::owned::NbtCompound;

use super::model::Direction;
use super::synced::{self, Placed};
use crate::physics::block_shape::LocalBox;

const WHOLE: LocalBox = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
/// `MaterialBlock.FRAME_COLLISION_BOX`: one climbs a frame, so it is thinner.
const FRAME: LocalBox = [0.05, 0.0, 0.05, 0.95, 1.0, 0.95];
/// How thick a cover's plate is at most.
const PLATE: f64 = 1.0 / 16.0;

/// A pipe in the export's `synced.json`.
#[derive(Deserialize)]
pub struct Pipe {
    /// Pipes of one kind join.
    pub kind: String,
    /// The tool that joins and parts it.
    pub tool: String,
    /// Whether a side can be shut for what comes in.
    #[serde(default)]
    pub blocks: bool,
    pub joined_icon: String,
    pub free_icon: String,
    /// Its place among the shapes.
    pub(super) shape: usize,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct Shape {
    middle: Vec<LocalBox>,
    down: Vec<LocalBox>,
    up: Vec<LocalBox>,
    north: Vec<LocalBox>,
    south: Vec<LocalBox>,
    west: Vec<LocalBox>,
    east: Vec<LocalBox>,
}

impl Shape {
    fn arm(&self, side: Direction) -> &[LocalBox] {
        match side {
            Direction::Down => &self.down,
            Direction::Up => &self.up,
            Direction::North => &self.north,
            Direction::South => &self.south,
            Direction::West => &self.west,
            Direction::East => &self.east,
        }
    }

    fn boxes(&self, placed: &Placed) -> Vec<LocalBox> {
        let mut boxes = self.middle.clone();
        for side in Direction::VALUES {
            if placed.is_joined(side) {
                boxes.extend(self.arm(side));
            }
        }
        // `PipeCoverContainer.getCoverPlateThickness`
        let wide = self.middle.first().map_or(1.0, |it| it[3] - it[0]);
        let plate = PLATE.min((1.0 - wide) / 2.0);
        if plate > 0.0 {
            let covered = Direction::VALUES.into_iter();
            let covered = covered.filter(|&side| placed.is_covered(side));
            boxes.extend(covered.map(|side| plate_at(side, plate)));
        }
        boxes
    }
}

/// `ICoverable.getCoverPlateBox`
fn plate_at(side: Direction, thick: f64) -> LocalBox {
    let mut plate = WHOLE;
    let axis = side.offset().iter().position(|&way| way != 0);
    let axis = axis.unwrap_or_default();
    if side.offset()[axis] > 0 {
        plate[axis] = 1.0 - thick;
    } else {
        plate[axis + 3] = thick;
    }
    plate
}

/// One just placed may have no data yet: it has no arms.
fn placed(block: &str, nbt: Option<&NbtCompound>) -> Placed {
    nbt.and_then(|nbt| synced::placed(block, nbt))
        .unwrap_or_default()
}

/// What one who holds `held` points at; `None` for what is no pipe.
pub fn outline(
    block: &str,
    nbt: Option<&NbtCompound>,
    held: Option<&str>,
) -> Option<Vec<LocalBox>> {
    let pipe = synced::pipe(block)?;
    let placed = placed(block, nbt);
    let works = held.is_some_and(|held| {
        let same = synced::pipe(held).is_some_and(|other| other.kind == pipe.kind);
        same || synced::is_tool(held, &pipe.tool) || synced::is_cover(held)
    });
    if works || placed.has_frame() {
        return Some(vec![WHOLE]);
    }
    Some(synced::pipe_shape(pipe)?.boxes(&placed))
}

/// What one walks into; `None` for what is no pipe.
pub fn collision(block: &str, nbt: Option<&NbtCompound>) -> Option<Vec<LocalBox>> {
    let pipe = synced::pipe(block)?;
    let placed = placed(block, nbt);
    if placed.has_frame() {
        return Some(vec![FRAME]);
    }
    Some(synced::pipe_shape(pipe)?.boxes(&placed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arm_to_each_side_it_joins_and_a_plate_under_a_cover() {
        let shape: Shape = serde_json::from_str(
            r#"{"middle": [[0.375, 0.375, 0.375, 0.625, 0.625, 0.625]],
                "up": [[0.375, 0.625, 0.375, 0.625, 1, 0.625]]}"#,
        )
        .unwrap();
        let up = Direction::Up as u8;
        let boxes = shape.boxes(&Placed::for_test(1 << up, 1 << Direction::West as u8));
        assert_eq!(boxes.len(), 3);
        assert_eq!(boxes[1][4], 1.0);
        assert_eq!(boxes[2], [0.0, 0.0, 0.0, PLATE, 1.0, 1.0]);
        assert_eq!(shape.boxes(&Placed::default()).len(), 1);
    }

    #[test]
    fn a_plate_lies_at_its_side() {
        assert_eq!(
            plate_at(Direction::Up, 0.25),
            [0.0, 0.75, 0.0, 1.0, 1.0, 1.0]
        );
        assert_eq!(
            plate_at(Direction::North, 0.25),
            [0.0, 0.0, 0.0, 1.0, 1.0, 0.25]
        );
    }
}
