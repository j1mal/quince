//! Biome Music's `CaveDetectionSystem`: how much a place is a cave, from the
//! light, the depth, the roof and the walls.

use super::biome::Surroundings;
use super::music_choice::Scene;

/// How often the place is looked at.
const INTERVAL: u32 = 20;
const SMOOTHING: f32 = 0.07;
const ROOF_REACH: i32 = 18;
const SKY_REACH: i32 = 8;
/// Where walls are looked for, from the feet.
const WALLS: [[i32; 3]; 18] = [
    [4, 0, 0],
    [-4, 0, 0],
    [0, 0, 4],
    [0, 0, -4],
    [6, 1, 0],
    [-6, 1, 0],
    [0, 1, 6],
    [0, 1, -6],
    [3, 2, 3],
    [-3, 2, 3],
    [3, 2, -3],
    [-3, 2, -3],
    [0, 4, 0],
    [2, 4, 0],
    [-2, 4, 0],
    [0, 4, 2],
    [0, 4, -2],
    [0, 8, 0],
];

#[derive(Default)]
pub struct CaveDetector {
    wait: u32,
    raw: f32,
    smoothed: f32,
    /// How long it has looked like the other state.
    turning: u32,
    in_cave: bool,
    ticks: u32,
}

impl CaveDetector {
    /// Whether the place has been a cave long enough for its music.
    pub fn tick(&mut self, at: &Surroundings, scene: &Scene) -> bool {
        if self.wait == 0 {
            self.wait = INTERVAL;
            self.raw = score(at, scene);
        }
        self.wait -= 1;
        self.follow(self.raw)
    }

    fn follow(&mut self, raw: f32) -> bool {
        self.smoothed += (raw - self.smoothed) * SMOOTHING;
        let (turns, after) = if self.in_cave {
            (self.smoothed <= 0.48, 60)
        } else {
            (self.smoothed >= 0.68, 80)
        };
        self.ticks = if self.in_cave { self.ticks + 1 } else { 0 };
        self.turning = if turns { self.turning + 1 } else { 0 };
        if self.turning >= after {
            self.in_cave = !self.in_cave;
            self.turning = 0;
            self.ticks = 0;
        }
        self.in_cave && self.ticks >= 240 && self.smoothed >= 0.76
    }
}

fn score(at: &Surroundings, scene: &Scene) -> f32 {
    if scene.spectator || !scene.has_sky {
        return 0.0;
    }
    let [x, y, z] = scene.feet;
    let eye = [at.eyes.x, at.eyes.y, at.eyes.z].map(|c| c.floor() as i32);
    let (feet_light, eye_light) = ((at.light)(scene.feet), (at.light)(eye));
    let sky = feet_light.0.max(eye_light.0);
    let block = feet_light.1.max(eye_light.1);
    let sees_sky = |pos| (at.light)(pos).0 >= 15;
    let depth = scene.surface - y;

    let dark = 1.0 - (f32::from(sky) / 12.0).clamp(0.0, 1.0);
    let deep = ((depth - 5) as f32 / 28.0).clamp(0.0, 1.0);
    let roof = (1..=ROOF_REACH)
        .find(|up| (scene.closes)([eye[0], eye[1] + up, eye[2]]))
        .map_or(0.0, |up| 1.0 - (up - 1) as f32 / ROOF_REACH as f32);
    let around = || (-SKY_REACH..=SKY_REACH).step_by(4);
    let (mut seen, mut looked) = (0, 0);
    for (dx, dz) in around().flat_map(|dx| around().map(move |dz| (dx, dz))) {
        if dx.abs() + dz.abs() <= SKY_REACH + 2 {
            looked += 1;
            seen += i32::from(sees_sky([x + dx, y + 1, z + dz]));
        }
    }
    let covered = 1.0 - seen as f32 / looked as f32;
    let walls = WALLS
        .iter()
        .filter(|[dx, dy, dz]| (scene.closes)([x + dx, y + dy, z + dz]))
        .count();
    let closed = walls as f32 / WALLS.len() as f32;
    let lit = ((f32::from(block) - 10.0) / 20.0).clamp(0.0, 0.25);

    let mut score = dark * 0.32 + deep * 0.25 + roof * 0.18 + covered * 0.15 + closed * 0.1 - lit;
    if (sees_sky(eye) || sees_sky([x, y + 1, z])) && sky >= 8 {
        score *= 0.2;
    }
    if depth < 4 && sky > 2 {
        score *= 0.45;
    }
    score.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cave_is_one_after_a_while_and_no_more_soon_after() {
        let mut caves = CaveDetector::default();
        let found = (1..1000).find(|_| caves.follow(1.0));
        // 16 ticks up to the score, 80 to be sure, 240 to settle.
        assert!((330..345).contains(&found.unwrap()), "{found:?}");
        assert!((0..10).any(|_| !caves.follow(0.0)));
        for _ in 0..100 {
            caves.follow(0.0);
        }
        assert!(!caves.in_cave);
    }
}
