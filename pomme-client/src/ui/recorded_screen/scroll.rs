//! A menu with more slots than its window shows moves them when the wheel
//! turns, a row at a time, and tells the server.

use super::press::Message;
use super::{Image, RowImage};

#[derive(serde::Deserialize, Clone)]
pub struct Row {
    down: Vec<Message>,
    up: Vec<Message>,
    #[serde(default)]
    shift: f32,
    number: Option<usize>,
    per: Option<f32>,
    steps: Option<usize>,
    handle: Option<RowImage>,
    end: Option<[f32; 4]>,
}

pub struct Scroll {
    pub down: Vec<Message>,
    pub up: Vec<Message>,
    /// How far one step moves the slots.
    pub shift: f32,
    steps: Steps,
    /// The scroll bar's handle among the images, and how far it goes down.
    handle: Option<(usize, f32)>,
}

enum Steps {
    Always(usize),
    /// So much of one of the menu's numbers for each.
    Per(usize, f32),
}

impl Scroll {
    pub fn new(row: Row, images: &[Image]) -> Option<Self> {
        let steps = match (row.number, row.per, row.steps) {
            (Some(number), Some(per), _) if per >= 1.0 => Steps::Per(number, per),
            (_, _, Some(steps)) => Steps::Always(steps),
            _ => return None,
        };
        let handle = row.handle.zip(row.end).and_then(|(handle, end)| {
            let is = |image: &Image| image.rect == handle.rect && image.uv == handle.uv;
            Some((images.iter().position(is)?, end[1] - handle.rect[1]))
        });
        (row.shift.abs() <= 256.0).then_some(Self {
            down: row.down,
            up: row.up,
            shift: row.shift,
            steps,
            handle,
        })
    }

    pub fn steps(&self, numbers: &[i16]) -> usize {
        match self.steps {
            Steps::Always(steps) => steps,
            Steps::Per(number, per) => {
                let number = numbers.get(number).copied().unwrap_or(0).max(0);
                (f32::from(number) / per) as usize
            }
        }
    }

    /// How far the image `index` is moved down after `at` steps.
    pub fn moved(&self, index: usize, at: usize, numbers: &[i16]) -> f32 {
        match self.handle {
            Some((handle, way)) if handle == index => {
                (way * at as f32 / self.steps(numbers).max(1) as f32).round()
            }
            _ => 0.0,
        }
    }
}
