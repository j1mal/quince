//! `Shulker` as the client runs it: the shell it opens to shoot, which grows
//! its box and pushes what is in the way, and the slide to where it teleports.

use glam::DVec3;

use super::LivingEntity;
use super::components::Position;
use crate::physics::aabb::Aabb;
use crate::physics::movement::mth_sin;
use crate::world::block::model::Direction;

/// `Shulker.TELEPORT_STEPS`.
const SLIDE_TICKS: u8 = 6;
/// `Shulker.PEEK_PER_TICK`.
const PEEK_PER_TICK: f32 = 0.05;
/// The colour of one that isn't dyed (`Shulker.NO_COLOR`).
const NO_COLOR: u8 = 16;

#[derive(Clone, Debug)]
pub struct ShulkerSim {
    /// The side of its block it holds on to.
    face: Direction,
    /// How far the server has it open, in percent.
    open: u8,
    color: u8,
    peek: f32,
    prev_peek: f32,
    /// How far off it was before it teleported, and the ticks it still
    /// slides.
    slide: Option<(DVec3, u8)>,
}

impl Default for ShulkerSim {
    fn default() -> Self {
        Self {
            face: Direction::Down,
            open: 0,
            color: NO_COLOR,
            peek: 0.0,
            prev_peek: 0.0,
            slide: None,
        }
    }
}

/// `Shulker.getPhysicalPeek`: how much of a block the lid stands out. By the
/// game's own table of sines: the server puts who stands on it at exactly
/// that height, and a hair lower would be inside the lid.
fn stands_out(peek: f32) -> f64 {
    f64::from(0.5 - mth_sin((0.5 + peek) * std::f32::consts::PI) * 0.5)
}

impl ShulkerSim {
    pub fn set_face(&mut self, face: Direction) {
        self.face = face;
    }

    pub fn set_open(&mut self, percent: i8) {
        self.open = percent.clamp(0, 100) as u8;
    }

    pub fn set_color(&mut self, color: i8) {
        self.color = u8::try_from(color).unwrap_or(NO_COLOR).min(NO_COLOR);
    }

    /// The dye's number, or 16.
    pub fn color(&self) -> u8 {
        self.color
    }

    pub fn face(&self) -> Direction {
        self.face
    }

    /// `getClientPeekAmount`.
    pub fn peek(&self, partial: f32) -> f32 {
        self.prev_peek + (self.peek - self.prev_peek) * partial
    }

    /// `getRenderPosition`: where it is drawn, from where it is.
    pub fn slid(&self, partial: f32) -> DVec3 {
        self.slide.map_or(DVec3::ZERO, |(from, ticks)| {
            let left = f64::from(f32::from(ticks) - partial) / f64::from(SLIDE_TICKS);
            from * left * left
        })
    }

    /// `updatePeekAmount` and the slide.
    pub(super) fn tick(&mut self) {
        self.prev_peek = self.peek;
        let open = f32::from(self.open) * 0.01;
        self.peek = if self.peek > open {
            (self.peek - PEEK_PER_TICK).max(open)
        } else {
            (self.peek + PEEK_PER_TICK).min(open)
        };
        self.slide = self
            .slide
            .and_then(|(from, ticks)| Some((from, ticks.checked_sub(1).filter(|left| *left > 0)?)));
    }

    /// The box of one at `feet` whose lid stands `out`.
    fn box_out(&self, feet: DVec3, out: f64) -> Aabb {
        let mut hull = Aabb::from_center(feet, 0.5, 0.5);
        let lid = self.face.opposite().step() * out;
        hull.min += lid.min(DVec3::ZERO);
        hull.max += lid.max(DVec3::ZERO);
        hull
    }

    /// `makeBoundingBox`.
    pub fn aabb(&self, feet: DVec3) -> Aabb {
        self.box_out(feet, stands_out(self.peek))
    }

    /// `onPeekAmountChange`: what an opening lid swept this tick, and how far
    /// it takes along what it met.
    pub fn sweep(&self, feet: DVec3) -> Option<(Aabb, DVec3)> {
        let (before, now) = (stands_out(self.prev_peek), stands_out(self.peek));
        if now <= before {
            return None;
        }
        let way = self.face.opposite().step();
        let mut swept = self.box_out(feet, now);
        // All but the closed block and what stood out already.
        let behind = way * (1.0 + before);
        swept.min += behind.max(DVec3::ZERO);
        swept.max += behind.min(DVec3::ZERO);
        Some((swept, way * (now - before)))
    }
}

impl LivingEntity {
    /// `Shulker.setPos` on its way to `to`: it stands in the middle of a
    /// block, and shuts and slides when that changes.
    pub(super) fn move_shulker(&mut self, to: Position) {
        let at = DVec3::new(to.x.floor() + 0.5, (to.y + 0.5).floor(), to.z.floor() + 0.5);
        let from = *self.position - at;
        self.position_base = to;
        self.position = at.into();
        self.interp_target = self.position;
        self.interp_steps = 0;
        if from != DVec3::ZERO && self.age_in_ticks > 0 {
            self.prev_position = self.position;
            self.shulker.open = 0;
            self.shulker.slide = Some((from, SLIDE_TICKS));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

    fn opened(face: Direction, ticks: u32) -> ShulkerSim {
        let mut shulker = ShulkerSim::default();
        shulker.set_face(face);
        shulker.set_open(100);
        for _ in 0..ticks {
            shulker.tick();
        }
        shulker
    }

    #[test]
    fn an_open_shell_is_two_blocks_long_away_from_its_wall() {
        let hull = ShulkerSim::default().aabb(FEET);
        assert_eq!(
            (hull.min, hull.max),
            (DVec3::new(0.0, 64.0, 0.0), DVec3::new(1.0, 65.0, 1.0))
        );
        let up = opened(Direction::Down, 20).aabb(FEET);
        assert!((up.max.y - 66.0).abs() < 1.0e-6 && up.min.y == 64.0);
        let north = opened(Direction::South, 20).aabb(FEET);
        assert!((north.min.z + 1.0).abs() < 1.0e-6 && north.max.z == 1.0);
    }

    /// Where a 1.20.1 server put a player on a lid, tick by tick.
    #[test]
    fn the_lid_is_as_high_as_the_server_has_it() {
        let server = [
            (2, 0.02445989847183),
            (4, 0.09547460079193),
            (7, 0.27297058701515),
            (12, 0.65447199344635),
            (20, 1.0),
        ];
        for (ticks, height) in server {
            let out = stands_out(opened(Direction::Down, ticks).peek);
            assert!((out - height).abs() < 1.0e-9, "{ticks}: {out}");
        }
    }

    /// The lid takes along what stands on it by as much as it rises.
    #[test]
    fn an_opening_lid_sweeps_what_it_gains() {
        let shulker = opened(Direction::Up, 10);
        let (swept, by) = shulker.sweep(FEET).unwrap();
        let hull = shulker.aabb(FEET);
        assert_eq!(swept.min.y, hull.min.y);
        assert!((swept.max.y - swept.min.y + by.y).abs() < 1.0e-6 && by.y < 0.0);
        assert!(opened(Direction::Up, 40).sweep(FEET).is_none());
    }

    #[test]
    fn a_teleport_is_slid_over_six_ticks() {
        let mut shulker = ShulkerSim {
            slide: Some((DVec3::X * 4.0, SLIDE_TICKS)),
            ..Default::default()
        };
        assert_eq!(shulker.slid(0.0), DVec3::X * 4.0);
        for _ in 0..3 {
            shulker.tick();
        }
        assert_eq!(shulker.slid(0.0), DVec3::X);
        for _ in 0..3 {
            shulker.tick();
        }
        assert_eq!(shulker.slid(0.5), DVec3::ZERO);
    }

    #[test]
    fn a_servers_nonsense_stays_in_bounds() {
        let mut shulker = ShulkerSim::default();
        shulker.set_open(-128);
        shulker.set_color(-1);
        assert_eq!((shulker.open, shulker.color()), (0, 16));
        shulker.set_open(127);
        shulker.set_color(99);
        assert_eq!((shulker.open, shulker.color()), (100, 16));
    }
}
