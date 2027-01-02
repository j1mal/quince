//! Light that moves: what a dynamic lights mod adds around things that carry
//! it. It lies over the world's own light without being part of it, so walls
//! don't stop it. Terrain takes it in its shaders (`moving_lights.glsl`),
//! everything else as its light is looked up (`block_lighter`).

use glam::{DVec3, IVec3};

use super::camera::Camera;

/// How far it reaches, in blocks.
const REACH: f64 = 7.75;

/// As many as the shaders take, the nearest: `moving_lights.glsl` holds the
/// same number.
pub const MOST: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovingLight {
    /// The eye of what gives it.
    pub at: DVec3,
    /// 1..=15.
    pub level: u8,
}

/// The light in the block `cell`, by the distance to its middle.
pub fn in_block(lights: &[MovingLight], cell: IVec3) -> u8 {
    let middle = cell.as_dvec3() + 0.5;
    lights
        .iter()
        .map(|light| {
            let near = 1.0 - light.at.distance(middle) / REACH;
            (near * f64::from(light.level)).max(0.0) as u8
        })
        .max()
        .unwrap_or(0)
}

/// The light something whose eye is at `eye` gives itself.
pub fn carried(lights: &[MovingLight], eye: DVec3) -> u8 {
    lights
        .iter()
        .filter(|light| light.at.distance_squared(eye) < 1e-4)
        .map(|light| light.level)
        .max()
        .unwrap_or(0)
}

/// The nearest lights for the shaders, relative to the camera's anchor, with
/// the level in `w`; and how many there are.
pub fn for_shaders(lights: &[MovingLight], camera: &Camera) -> ([[f32; 4]; MOST], i32) {
    let mut near: Vec<&MovingLight> = lights.iter().collect();
    if near.len() > MOST {
        let away = |light: &MovingLight| light.at.distance_squared(*camera.position);
        near.sort_by(|a, b| away(a).total_cmp(&away(b)));
        near.truncate(MOST);
    }
    let mut out = [[0.0; 4]; MOST];
    for (slot, light) in out.iter_mut().zip(&near) {
        let at = (light.at - camera.anchor()).as_vec3();
        *slot = at.extend(f32::from(light.level)).to_array();
    }
    (out, near.len() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(x: f64, level: u8) -> MovingLight {
        MovingLight {
            at: DVec3::new(x, 0.5, 0.5),
            level,
        }
    }

    #[test]
    fn light_falls_off_with_the_distance_and_the_brightest_counts() {
        let torch = [light(0.5, 14)];
        assert_eq!(in_block(&torch, IVec3::ZERO), 14);
        assert_eq!(in_block(&torch, IVec3::new(3, 0, 0)), 8);
        assert_eq!(in_block(&torch, IVec3::new(8, 0, 0)), 0);
        let both = [light(0.5, 14), light(3.5, 10)];
        assert_eq!(in_block(&both, IVec3::new(3, 0, 0)), 10);
        assert_eq!(in_block(&[], IVec3::ZERO), 0);
    }

    #[test]
    fn what_carries_a_light_has_all_of_it() {
        let lights = [light(0.5, 14)];
        assert_eq!(carried(&lights, lights[0].at), 14);
        assert_eq!(carried(&lights, lights[0].at + DVec3::X), 0);
    }
}
