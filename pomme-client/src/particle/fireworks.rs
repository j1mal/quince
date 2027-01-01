//! A firework's burst: the sparks in the shape of each of its stars, a flash
//! for each and the sounds, as 1.20.1's `FireworkParticles` makes them.

use glam::{DVec3, dvec3};
use simdnbt::owned::NbtCompound;

use super::modded::ParticleSound;
use super::{Kind, Particle, ParticleSprites, ParticleStore, next_gaussian};
use crate::audio::CATEGORY_AMBIENT;
use crate::renderer::chunk::atlas::AtlasRegion;

/// Frame order from `assets/minecraft/particles/firework.json`.
pub(super) const SPARK_SPRITES: [&str; 8] = [
    "particle/spark_7",
    "particle/spark_6",
    "particle/spark_5",
    "particle/spark_4",
    "particle/spark_3",
    "particle/spark_2",
    "particle/spark_1",
    "particle/spark_0",
];
pub(super) const FLASH_SPRITE: &str = "particle/flash";

/// The most stars of a rocket, and colours of a star, that are read.
const MAX_STARS: usize = 64;
const MAX_COLORS: usize = 64;
/// `DyeColor.BLACK.getFireworkColor`, for a star without colours.
const BLACK: [f32; 3] = rgb(0x1E_1B1B);
/// Farther from the camera than this a burst sounds far.
const FAR: f64 = 16.0;

const STAR: [[f64; 2]; 6] = [
    [0.0, 1.0],
    [0.3455, 0.309],
    [0.9511, 0.309],
    [93.0 / 245.0, -31.0 / 245.0],
    [150.0 / 245.0, -197.0 / 245.0],
    [0.0, -88.0 / 245.0],
];
const CREEPER: [[f64; 2]; 12] = [
    [0.0, 0.2],
    [0.2, 0.2],
    [0.2, 0.6],
    [0.6, 0.6],
    [0.6, 0.2],
    [0.2, 0.2],
    [0.2, 0.0],
    [0.4, 0.0],
    [0.4, -0.6],
    [0.2, -0.6],
    [0.2, -0.4],
    [0.0, -0.4],
];

const fn rgb(color: i32) -> [f32; 3] {
    let [_, r, g, b] = color.to_be_bytes();
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Small,
    Large,
    Star,
    Creeper,
    Burst,
}

#[derive(Clone, Debug, PartialEq)]
struct Star {
    shape: Shape,
    colors: Vec<[f32; 3]>,
    fades: Vec<[f32; 3]>,
    trail: bool,
    twinkle: bool,
}

impl Star {
    fn read(tag: &NbtCompound) -> Self {
        let colors = |name: &str| -> Vec<_> {
            let colors = tag.int_array(name).unwrap_or_default();
            colors.iter().take(MAX_COLORS).copied().map(rgb).collect()
        };
        let flag = |name: &str| tag.byte(name).is_some_and(|flag| flag != 0);
        let mut own = colors("Colors");
        if own.is_empty() {
            own.push(BLACK);
        }
        Self {
            shape: match tag.byte("Type") {
                Some(1) => Shape::Large,
                Some(2) => Shape::Star,
                Some(3) => Shape::Creeper,
                Some(4) => Shape::Burst,
                _ => Shape::Small,
            },
            colors: own,
            fades: colors("FadeColors"),
            trail: flag("Trail"),
            twinkle: flag("Flicker"),
        }
    }

    /// The speeds its sparks fly off with.
    fn sparks(&self, vel: DVec3) -> Vec<DVec3> {
        match self.shape {
            Shape::Small => ball(0.25, 2),
            Shape::Large => ball(0.5, 4),
            Shape::Star => outline(0.5, &STAR, false),
            Shape::Creeper => outline(0.5, &CREEPER, true),
            Shape::Burst => {
                let lean = [next_gaussian() * 0.05, next_gaussian() * 0.05];
                let sparks = (0..70).map(|_| {
                    let side = |vel: f64, lean: f64| vel * 0.5 + next_gaussian() * 0.15 + lean;
                    let up = vel.y * 0.5 + fastrand::f64() * 0.5;
                    dvec3(side(vel.x, lean[0]), up, side(vel.z, lean[1]))
                });
                sparks.collect()
            }
        }
    }
}

/// `createParticleBall`: one for each cell on the outside of a cube.
fn ball(speed: f64, size: i32) -> Vec<DVec3> {
    let mut sparks = Vec::new();
    let edge = |at: i32| at.abs() == size;
    for y in -size..=size {
        for x in -size..=size {
            for z in (-size..=size).filter(|z| edge(y) || edge(x) || edge(*z)) {
                let off = || (fastrand::f64() - fastrand::f64()) * 0.5;
                let way = dvec3(x as f64 + off(), y as f64 + off(), z as f64 + off());
                sparks.push(way / (way.length() / speed + next_gaussian() * 0.05));
            }
        }
    }
    sparks
}

/// `createParticleShape`: along the lines between `points` and their mirror
/// image, three times over, turned a little or much.
fn outline(speed: f64, points: &[[f64; 2]], flat: bool) -> Vec<DVec3> {
    let turn = fastrand::f64() * std::f64::consts::PI;
    let step = if flat { 0.034 } else { 0.34 };
    let mut sparks = vec![dvec3(points[0][0], points[0][1], 0.0) * speed];
    for side in 0..3 {
        let (sin, cos) = (turn + side as f64 * std::f64::consts::PI * step).sin_cos();
        for line in points.windows(2) {
            for part in 0..=4 {
                let at = |axis: usize| {
                    let (from, to) = (line[0][axis], line[1][axis]);
                    (from + (to - from) * part as f64 / 4.0) * speed
                };
                let (across, up) = (at(0), at(1));
                for way in [-1.0, 1.0] {
                    sparks.push(dvec3(across * cos * way, up, across * sin * way));
                }
            }
        }
    }
    sparks
}

/// A rocket going off: a star every other tick.
pub(super) struct Burst {
    pos: DVec3,
    vel: DVec3,
    stars: Vec<Star>,
    life: usize,
}

impl Burst {
    fn lifetime(&self) -> usize {
        let twinkles = self.stars.iter().any(|star| star.twinkle);
        self.stars.len() * 2 - 1 + if twinkles { 15 } else { 0 }
    }

    /// The sound due now.
    fn sound(&self, camera: DVec3) -> Option<ParticleSound> {
        let far = camera.distance(self.pos) >= FAR;
        let pick = |near, away| if far { away } else { near };
        let (event, pitch, more) = if self.life == 0 {
            let large = self.stars.len() >= 3;
            let event = match large || self.stars.iter().any(|star| star.shape == Shape::Large) {
                true => pick(
                    "entity.firework_rocket.large_blast",
                    "entity.firework_rocket.large_blast_far",
                ),
                false => pick(
                    "entity.firework_rocket.blast",
                    "entity.firework_rocket.blast_far",
                ),
            };
            (event, 0.95, 0.1)
        } else if self.life > self.lifetime() && self.stars.iter().any(|star| star.twinkle) {
            let event = pick(
                "entity.firework_rocket.twinkle",
                "entity.firework_rocket.twinkle_far",
            );
            (event, 0.9, 0.15)
        } else {
            return None;
        };
        Some(ParticleSound {
            event,
            category: CATEGORY_AMBIENT,
            pos: self.pos,
            volume: 20.0,
            pitch: pitch + fastrand::f32() * more,
        })
    }
}

/// What a spark does besides flying.
#[derive(Clone, Copy, Default)]
pub(super) struct Spark {
    trail: bool,
    twinkle: bool,
    fade: Option<[f32; 3]>,
}

impl Particle {
    /// `FireworkParticles.SparkParticle`.
    fn spark(pos: DVec3, vel: DVec3, spark: Spark, frames: &[AtlasRegion; 8]) -> Self {
        let mut p = Self::base(Kind::Spark(Box::new(spark)), pos, vel);
        p.size *= 0.75;
        p.lifetime = 48 + fastrand::i32(0..12);
        p.gravity = f64::from(0.1_f32);
        p.friction = f64::from(0.91_f32);
        p.alpha = 0.99;
        p.set_sprite(&frames[0]);
        p
    }

    /// `FireworkParticles.OverlayParticle`.
    fn flash(pos: DVec3, color: [f32; 3], frame: &AtlasRegion) -> Self {
        let mut p = Self::base(Kind::Flash, pos, DVec3::ZERO);
        p.lifetime = 4;
        p.color = color;
        p.set_sprite(frame);
        p
    }

    /// The rest of a spark's tick, after it has moved.
    pub(super) fn age_spark(&mut self, spark: Spark, frames: &[AtlasRegion; 8]) {
        self.set_sprite(&frames[self.sprite_index(frames.len())]);
        let half = self.lifetime / 2;
        if self.age > half {
            self.alpha = 1.0 - (self.age - half) as f32 / self.lifetime as f32;
            if let Some(fade) = spark.fade {
                for (own, to) in self.color.iter_mut().zip(fade) {
                    *own += (to - *own) * 0.2;
                }
            }
        }
    }

    /// The spark that one with a trail leaves where it is.
    pub(super) fn trail(&self, frames: &[AtlasRegion; 8]) -> Option<Self> {
        let Kind::Spark(spark) = &self.kind else {
            return None;
        };
        let due = self.age < self.lifetime / 2 && (self.age + self.lifetime) % 2 == 0;
        (spark.trail && due).then(|| {
            let left = Spark {
                trail: false,
                ..**spark
            };
            let mut p = Self::spark(self.pos, DVec3::ZERO, left, frames);
            p.color = self.color;
            p.age = p.lifetime / 2;
            p
        })
    }

    /// How much of it shows in this frame.
    pub(super) fn shown(&self, partial_tick: f32) -> f32 {
        match &self.kind {
            Kind::Spark(spark) if spark.twinkle => {
                let third = self.lifetime / 3;
                let on = self.age < third || (self.age + self.lifetime) / 3 % 2 == 0;
                if on { self.alpha } else { 0.0 }
            }
            Kind::Flash => (0.6 - (self.age as f32 + partial_tick - 1.0) * 0.125).clamp(0.0, 1.0),
            _ => self.alpha,
        }
    }
}

/// `OverlayParticle.getQuadSize`. Before its first tick it is inside out.
pub(super) fn flash_size(age: f32) -> f32 {
    (7.1 * ((age - 1.0) * 0.25 * std::f32::consts::PI).sin()).abs()
}

impl ParticleStore {
    /// `ClientLevel.createFireworks`: what the rocket with that tag does at
    /// its end.
    pub fn burst_firework(&mut self, pos: DVec3, vel: DVec3, tag: Option<&NbtCompound>) {
        let stars = tag.and_then(|tag| tag.compound("Fireworks"));
        let stars = stars.and_then(|tag| tag.list("Explosions")?.compounds());
        let stars: Vec<_> = (stars.unwrap_or_default().iter())
            .take(MAX_STARS)
            .map(Star::read)
            .collect();
        if stars.is_empty() {
            for _ in 0..fastrand::i32(0..3) + 2 {
                let vel = dvec3(next_gaussian() * 0.05, 0.005, next_gaussian() * 0.05);
                self.push(Particle::poof(pos, vel, &self.sprites.generic));
            }
            return;
        }
        self.bursts.push(Burst {
            pos,
            vel,
            stars,
            life: 0,
        });
    }

    /// A spark that falls off a flying rocket.
    pub(super) fn add_spark(&mut self, pos: DVec3, vel: DVec3) {
        self.push(Particle::spark(
            pos,
            vel,
            Spark::default(),
            &self.sprites.spark,
        ));
    }

    /// `FireworkParticles.Starter.tick`.
    pub(super) fn tick_bursts(&mut self, camera: DVec3) {
        let mut bursts = std::mem::take(&mut self.bursts);
        bursts.retain_mut(|burst| {
            if let Some(sound) = burst.sound(camera) {
                self.add_sounds(vec![sound]);
            }
            if burst.life % 2 == 0
                && let Some(star) = burst.stars.get(burst.life / 2)
            {
                let ParticleSprites { spark, flash, .. } = self.sprites;
                let pick = |colors: &[[f32; 3]]| fastrand::choice(colors).copied();
                for vel in star.sparks(burst.vel) {
                    let own = Spark {
                        trail: star.trail,
                        twinkle: star.twinkle,
                        fade: pick(&star.fades),
                    };
                    let mut p = Particle::spark(burst.pos, vel, own, &spark);
                    p.color = pick(&star.colors).unwrap_or(BLACK);
                    self.push(p);
                }
                let color = star.colors.first().copied().unwrap_or(BLACK);
                self.push(Particle::flash(burst.pos, color, &flash));
            }
            burst.life += 1;
            burst.life <= burst.lifetime() + 1
        });
        self.bursts.append(&mut bursts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn star(text: &str) -> Star {
        Star::read(&crate::ui::snbt::read(text).unwrap())
    }

    #[test]
    fn a_star_reads() {
        let read = star("{Type:3b,Colors:[I;16711680],FadeColors:[I;255,0],Trail:1b}");
        assert_eq!(read.shape, Shape::Creeper);
        assert_eq!(read.colors, [[1.0, 0.0, 0.0]]);
        assert_eq!(read.fades, [[0.0, 0.0, 1.0], [0.0; 3]]);
        assert!(read.trail && !read.twinkle);
        // One without colours is black.
        assert_eq!(star("{}").colors, [BLACK]);
    }

    #[test]
    fn each_shape_has_its_sparks() {
        let count = |kind: i32| {
            let sparks = star(&format!("{{Type:{kind}b}}")).sparks(DVec3::ZERO);
            assert!(sparks.iter().all(|way| way.is_finite()));
            sparks.len()
        };
        // The outsides of cubes of 5 and 9, the lines, and 70 at once.
        assert_eq!([0, 1, 4].map(count), [98, 386, 70]);
        assert_eq!([2, 3].map(count), [1 + 3 * 5 * 10, 1 + 3 * 11 * 10]);
    }

    #[test]
    fn a_burst_bangs_first_and_twinkles_last() {
        let mut burst = Burst {
            pos: DVec3::ZERO,
            vel: DVec3::ZERO,
            stars: vec![star("{Flicker:1b}"), star("{Type:1b}")],
            life: 0,
        };
        assert_eq!(burst.lifetime(), 18);
        let sound = |burst: &Burst, away: f64| burst.sound(DVec3::X * away).map(|s| s.event);
        assert_eq!(
            sound(&burst, 2.0),
            Some("entity.firework_rocket.large_blast")
        );
        burst.life = 5;
        assert_eq!(sound(&burst, 2.0), None);
        burst.life = 19;
        assert_eq!(
            sound(&burst, 40.0),
            Some("entity.firework_rocket.twinkle_far")
        );
    }

    #[test]
    fn a_flash_swells_and_goes() {
        assert_eq!(flash_size(1.0), 0.0);
        assert!((flash_size(3.0) - 7.1).abs() < 1e-4);
        assert!(flash_size(5.0) < 1e-4);
    }
}
