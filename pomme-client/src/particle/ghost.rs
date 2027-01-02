//! The elder guardian that flies through the view of one it curses
//! (1.20.1's `MobAppearanceParticle`).

use std::f32::consts::PI;

use glam::{DVec3, Mat4, Vec3};

const LIFETIME: u32 = 30;
/// The most at once: each is drawn as a whole mob, and a server may send any
/// number of them.
pub(super) const MOST: usize = 16;
/// The box every particle begins with (`Particle.setSize`), half as wide.
const BOX: DVec3 = DVec3::new(0.1, 0.2, 0.1);

pub struct Ghost {
    pos: DVec3,
    age: u32,
}

impl Ghost {
    pub(super) fn new(pos: DVec3) -> Self {
        Self { pos, age: 0 }
    }

    /// Whether it still is there after another tick.
    pub(super) fn tick(&mut self) -> bool {
        self.age += 1;
        self.age <= LIFETIME
    }

    /// Forge doesn't draw a particle while this is out of view. The server puts
    /// it at the player's feet, so only one who looks down sees the ghost.
    pub fn bounds(&self) -> (DVec3, DVec3) {
        let side = DVec3::new(BOX.x, 0.0, BOX.z);
        (self.pos - side, self.pos + BOX)
    }

    /// How opaque it is, and where its model stands from a camera with that
    /// yaw and pitch in degrees.
    pub fn look(&self, (yaw, pitch): (f32, f32), partial_tick: f32) -> (f32, Mat4) {
        let way = (self.age as f32 + partial_tick) / LIFETIME as f32;
        let alpha = 0.05 + 0.5 * (way * PI).sin();
        let camera =
            Mat4::from_rotation_y(-yaw.to_radians()) * Mat4::from_rotation_x(pitch.to_radians());
        let turned = Mat4::from_rotation_x((150.0 * way - 60.0).to_radians());
        // Its model is moved down by 1.101, where others are by the 1.501
        // that our parts have in them, and 1.5 away.
        let away = Mat4::from_translation(Vec3::new(0.0, -0.4, 1.5));
        // And our parts look the other way: its eye is turned to the player.
        (alpha, camera * turned * away * Mat4::from_rotation_y(PI))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_from_above_and_fades_again() {
        let mut ghost = Ghost::new(DVec3::ZERO);
        let (alpha, pose) = ghost.look((0.0, 0.0), 0.0);
        assert!((alpha - 0.05).abs() < 1.0e-6);
        // Ahead of a camera that looks south, and above.
        let at = pose.w_axis.truncate();
        assert!(at.y > 0.0 && at.z > 0.0, "{at}");
        for _ in 0..15 {
            assert!(ghost.tick());
        }
        assert!((ghost.look((0.0, 0.0), 0.0).0 - 0.55).abs() < 1.0e-6);
        let ticks = (0..).take_while(|_| ghost.tick()).count();
        assert_eq!(ticks, 15);
    }
}
