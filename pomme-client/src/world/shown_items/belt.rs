//! Where an item on a belt is (`BeltRenderer.renderItem`). The server says it
//! only when something changes, and the client moves it on.

use glam::{Mat4, Vec3};
use simdnbt::owned::NbtCompound;

use super::{Around, MAX_SLOTS, up};
use crate::util::JavaRandom;

/// The belt's speed in blocks a tick, towards where its positions count to.
fn speed(around: &Around, facing: Vec3) -> f32 {
    let speed = around.nbt.float("Speed").filter(|speed| speed.is_finite());
    let along = if facing.x != 0.0 { -facing.x } else { facing.z };
    speed.unwrap_or(0.0) / 480.0 * along
}

/// `BeltInventory.tick`: how far along the item `slot` is, not past the end
/// nor closer than a block to the one before it.
// TODO: a belt that ends at a block or a funnel stops its items a bit sooner.
fn along(items: &[NbtCompound], slot: usize, length: f32, moved: f32) -> f32 {
    let mut before: Option<f32> = None;
    for item in items.iter().take(slot.min(MAX_SLOTS) + 1) {
        let from = item.float("Pos").filter(|at| at.is_finite()).unwrap_or(0.0);
        let held = item.byte("Locked").is_some_and(|locked| locked != 0);
        let moved = if held { 0.0 } else { moved };
        let to = match moved < 0.0 {
            true => (from + moved)
                .max(before.map_or(0.0, |it| it + 1.0))
                .min(from),
            false => (from + moved)
                .min(before.map_or(length, |it| it - 1.0))
                .max(from),
        };
        before = Some(to);
    }
    before.unwrap_or(0.0)
}

pub(super) fn place(items: &[NbtCompound], slot: usize, copy: usize, around: &Around) -> Mat4 {
    let facing = match around.properties.get("facing") {
        Some("north") => Vec3::NEG_Z,
        Some("south") => Vec3::Z,
        Some("west") => Vec3::NEG_X,
        _ => Vec3::X,
    };
    let along_x = facing.x != 0.0;
    let rises = match around.properties.get("slope") {
        Some("upward") => 1.0,
        Some("downward") => -1.0,
        _ => 0.0,
    };
    let length = around.nbt.int("Length").unwrap_or(1).clamp(1, 1 << 10) as f32;
    let at = along(items, slot, length, speed(around, facing) * around.since);
    let item = items.get(slot);
    let side = item.and_then(|item| item.float("Offset")).unwrap_or(0.0);
    let angle = item.and_then(|item| item.int("Angle")).unwrap_or(0);

    let height = rises * (at.min(length - 0.5) - 0.5).max(0.0);
    let side = match along_x {
        true => Vec3::NEG_Z * side,
        false => Vec3::X * side,
    };
    let corner = Vec3::new(0.5, 0.9375, 0.5) - facing * 0.5;
    let pose = Mat4::from_translation(corner + facing * at + Vec3::Y * height + side);
    let sloped = rises != 0.0 && at > 0.5 && at < length - 0.5;
    let lean = match sloped {
        // Up towards where the belt rises to.
        true if along_x => {
            Mat4::from_rotation_z((45.0 * rises * facing.x).to_radians()) * up(0.125)
        }
        true => Mat4::from_rotation_x((-45.0 * rises * facing.z).to_radians()) * up(0.125),
        false => Mat4::IDENTITY,
    };
    let turn = |degrees: f32| Mat4::from_rotation_y(degrees.to_radians());
    let angle = turn((angle % 360) as f32);
    let piled = if around.solid {
        let mut random =
            JavaRandom::new(i64::from(item.and_then(|it| it.int("Angle")).unwrap_or(0)));
        let mut aside = Vec3::ZERO;
        for _ in 0..=copy {
            aside = Vec3::new(random.next_float(), 0.0, random.next_float());
        }
        let aside = Mat4::from_translation(aside * 0.0625 * copy as f32);
        up(copy as f32 * 0.015625) * angle * aside
    } else {
        let each = turn(10.0) * up(0.0625);
        (0..copy).fold(Mat4::IDENTITY, |pose, _| pose * each) * angle
    };
    pose * lean * piled
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    fn at(pos: f32) -> NbtCompound {
        NbtCompound::from_values(vec![("Pos".into(), NbtTag::Float(pos))])
    }

    #[test]
    fn items_move_on_and_queue_at_the_end() {
        let items = [at(3.0), at(1.0)];
        assert_eq!(along(&items, 0, 5.0, 0.5), 3.5);
        assert_eq!(along(&items, 1, 5.0, 0.5), 1.5);
        assert_eq!(along(&items, 0, 5.0, 100.0), 5.0);
        assert_eq!(along(&items, 1, 5.0, 100.0), 4.0);
    }

    #[test]
    fn a_belt_runs_backwards_too() {
        let items = [at(1.0), at(3.0)];
        assert_eq!(along(&items, 0, 5.0, -100.0), 0.0);
        assert_eq!(along(&items, 1, 5.0, -100.0), 1.0);
    }
}
