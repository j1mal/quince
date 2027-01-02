//! Particles nobody wrote code for, played back from the export's
//! `particles.json`: the exporter let some of each kind live and noted every
//! tick where it was and how it looked. One of these lives is picked for each
//! particle, the one that set out most like it.

use std::sync::{LazyLock, OnceLock};

use pomme_protocol::registries::{ClientRegistry, RegistryTable};
use serde::Deserialize;

use super::*;
use crate::world::block::idle::{Given, Row};

/// A number every kept tick, or one for all of them.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Column {
    Same(f32),
    Each(Vec<f32>),
}

impl Default for Column {
    fn default() -> Self {
        Self::Same(0.0)
    }
}

impl Column {
    /// The value at `tick`, of which every `step`th was kept.
    fn at(&self, tick: i32, step: i32) -> f32 {
        match self {
            Self::Same(value) => *value,
            Self::Each(values) => {
                let at = tick.max(0) as f32 / step.max(1) as f32;
                let get = |i: usize| values.get(i).or(values.last()).copied().unwrap_or(0.0);
                let (from, to) = (get(at as usize), get(at as usize + 1));
                from + (to - from) * at.fract()
            }
        }
    }

    /// Without blending, for a sprite's number.
    fn step_at(&self, tick: i32, step: i32) -> usize {
        match self {
            Self::Same(value) => *value as usize,
            Self::Each(values) => {
                let at = (tick.max(0) / step.max(1)) as usize;
                values.get(at).or(values.last()).copied().unwrap_or(0.0) as usize
            }
        }
    }
}

/// A tick and what was given off on it.
#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum RawLeft {
    Particle(i32, String, f64, f64, f64, f64, f64, f64),
    Sound(i32, String, String, f64, f64, f64, f32, f32),
}

impl RawLeft {
    fn resolve(self) -> Option<(i32, Given)> {
        let (tick, row) = match self {
            Self::Particle(tick, name, x, y, z, vx, vy, vz) => {
                (tick, Row::Particle(name, x, y, z, vx, vy, vz))
            }
            Self::Sound(tick, name, category, x, y, z, volume, pitch) => {
                (tick, Row::Sound(name, category, x, y, z, volume, pitch))
            }
        };
        Some((tick, row.resolve()?))
    }
}

#[derive(Deserialize)]
struct Run {
    speed: [f64; 3],
    life: i32,
    step: i32,
    #[serde(default)]
    x: Column,
    #[serde(default)]
    y: Column,
    #[serde(default)]
    z: Column,
    #[serde(default)]
    size: Column,
    #[serde(default)]
    roll: Column,
    #[serde(default)]
    r: Column,
    #[serde(default)]
    g: Column,
    #[serde(default)]
    b: Column,
    #[serde(default)]
    a: Column,
    #[serde(default)]
    light: Column,
    #[serde(default)]
    sprite: Column,
    /// The part of the sprite it shows: `u` from and to, `v` from and to.
    part: Option<[f32; 4]>,
    #[serde(default)]
    leaves: Vec<RawLeft>,
    #[serde(skip)]
    given: OnceLock<Vec<(i32, Given)>>,
}

#[derive(Deserialize)]
pub struct Recording {
    #[serde(skip)]
    name: String,
    /// Whether it takes the colour of the block it comes from.
    #[serde(skip)]
    block_color: bool,
    sprites: Vec<String>,
    /// `ParticleType.getOverrideLimiter`.
    #[serde(default)]
    pub(super) always: bool,
    #[serde(default)]
    translucent: bool,
    /// Whether blocks stop it.
    #[serde(default)]
    physics: bool,
    #[serde(default)]
    gone_on_ground: bool,
    #[serde(default)]
    lands: Vec<RawLeft>,
    #[serde(skip)]
    given_landed: OnceLock<Vec<(i32, Given)>>,
    runs: Vec<Run>,
}

impl Recording {
    pub(super) fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn takes_block_color(&self) -> bool {
        self.block_color
    }
}

impl std::fmt::Debug for Recording {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

/// There is one of each.
impl PartialEq for Recording {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

static RECORDINGS: LazyLock<HashMap<String, Recording>> = LazyLock::new(|| {
    let mut all: HashMap<String, Recording> = pomme_modpack::active()
        .and_then(|pack| pack.optional_table("particles"))
        .unwrap_or_default();
    all.retain(|_, recording| !recording.runs.is_empty());
    for (name, recording) in &mut all {
        recording.name = name.clone();
        recording.block_color = super::block_colors::takes_color(name);
    }
    all
});

impl Run {
    fn region(&self, mut sprite: AtlasRegion) -> AtlasRegion {
        if let Some([u0, u1, v0, v1]) = self.part {
            let (width, height) = (sprite.u_max - sprite.u_min, sprite.v_max - sprite.v_min);
            (sprite.u_min, sprite.u_max) = (sprite.u_min + width * u0, sprite.u_min + width * u1);
            (sprite.v_min, sprite.v_max) = (sprite.v_min + height * v0, sprite.v_min + height * v1);
        }
        sprite
    }
}

pub(super) fn all() -> impl Iterator<Item = &'static Recording> {
    RECORDINGS.values()
}

/// By the particle's name with its options as commands write them.
pub(super) fn by_options(options: &str) -> Option<&'static Recording> {
    RECORDINGS.get(options)
}

/// The simple particle of a native registry id.
pub(super) fn by_id(id: u32) -> Option<&'static Recording> {
    let name = RegistryTable::native().name_of(ClientRegistry::ParticleType, id)?;
    by_options(name).or_else(|| by_options(&format!("minecraft:{name}")))
}

/// A recording's sprite as the atlas names it.
fn atlas_name(sprite: &str) -> &str {
    sprite.strip_prefix("minecraft:").unwrap_or(sprite)
}

pub(super) fn atlas_sprites() -> impl Iterator<Item = &'static str> {
    let sprites = RECORDINGS.values().flat_map(|recording| &recording.sprites);
    sprites.map(|sprite| atlas_name(sprite))
}

/// Resolved once asked for, as they may name any recording.
fn given<'a>(cell: &'a OnceLock<Vec<(i32, Given)>>, raw: &[RawLeft]) -> &'a [(i32, Given)] {
    cell.get_or_init(|| raw.iter().cloned().filter_map(RawLeft::resolve).collect())
}

/// A particle being played back.
pub(super) struct Playing {
    recording: &'static Recording,
    run: &'static Run,
    /// In place of its recording's.
    color: Option<[f32; 3]>,
    sprites: Vec<AtlasRegion>,
    prev_roll: f32,
    roll: f32,
    /// The block light it has of its own, up to 15.
    light: f32,
    /// How many ticks it has been on the ground.
    landed: u32,
    /// How much further than its recording it sets out, for one that is drawn
    /// back to where it was asked for.
    further: DVec3,
    /// How far its way is turned about the vertical, in radians.
    turn: f64,
    /// `Particle.setPower`: how many times its speed it was given.
    power: f64,
    /// How strong it is since it was close to the eyes.
    faded: Option<f32>,
    /// The rule it rises by instead of its recording, and whether it drifts.
    rises: Option<(&'static rising::Rule, bool)>,
}

/// The one simple particle whose speed is how far off it starts. There are
/// only so many recordings of it.
const PORTAL: &str = "minecraft:portal";

/// How much of its way out a `PortalParticle` is on `tick`: it is made where
/// it was asked for, and starts from its way's end on its first tick.
fn drawn_back(tick: i32, life: i32) -> f32 {
    if tick <= 0 {
        return 0.0;
    }
    let lived = (tick as f32 / (life - 1).max(1) as f32).min(1.0);
    1.0 + lived - lived * lived * 2.0
}

/// The `SpellParticle`s that aren't asked for in a colour. Without speed they
/// drift off any way.
const DRIFTING: [&str; 3] = [
    "minecraft:effect",
    "minecraft:instant_effect",
    "minecraft:witch",
];

/// How much of its speed a `SpellParticle` keeps every tick.
const SWIRL_FRICTION: f64 = 0.96;

/// Where a swirl whose recording has it at `way` on `tick`, and went up `first`
/// on its first, would be with `power` times the speed.
fn thrown(way: DVec3, tick: i32, first: f64, power: f64) -> DVec3 {
    // Of its way up, only what it began with is stronger, and not the 0.1 that
    // all particles have.
    let began = (power - 1.0) * (first - 0.1);
    let lasts = (1.0 - SWIRL_FRICTION.powi(tick.max(0))) / (1.0 - SWIRL_FRICTION);
    dvec3(way.x * power, way.y + began * lasts, way.z * power)
}

impl Playing {
    pub(super) fn translucent(&self) -> bool {
        self.recording.translucent
    }

    pub(super) fn light(&self) -> f32 {
        self.light
    }

    pub(super) fn roll(&self, partial_tick: f32) -> f32 {
        let turn = self.roll - self.prev_roll;
        // The recording's angles jump by a whole turn.
        if turn.abs() > std::f32::consts::PI {
            return self.roll;
        }
        self.prev_roll + turn * partial_tick
    }

    /// Where it is on `tick`, from where it set out.
    fn at(&self, tick: i32) -> DVec3 {
        let run = self.run;
        let [x, y, z] = [&run.x, &run.y, &run.z].map(|c| f64::from(c.at(tick, run.step)));
        let (sin, cos) = self.turn.sin_cos();
        let turned = dvec3(x * cos + z * sin, y, z * cos - x * sin);
        let turned = if self.power == 1.0 {
            turned
        } else {
            thrown(turned, tick, f64::from(run.y.at(1, run.step)), self.power)
        };
        turned + self.further * f64::from(drawn_back(tick, run.life))
    }
}

impl Particle {
    /// Makes it fainter close to the eyes, if it is one of those.
    pub(super) fn fade_near(&mut self, eyes: DVec3) {
        if let Kind::Recorded(playing) = &mut self.kind
            && let Some(rule) = super::near_eyes::of(&playing.recording.name)
        {
            playing.faded = rule.alpha(playing.faded, self.pos.distance(eyes));
            self.alpha = playing.faded.unwrap_or(self.alpha);
        }
    }

    /// Takes its looks from tick `age` of its recording.
    fn look(&mut self) {
        let Kind::Recorded(playing) = &mut self.kind else {
            return;
        };
        let (run, age) = (playing.run, self.age);
        let get = |column: &Column| column.at(age, run.step);
        self.size = get(&run.size);
        self.color = playing
            .color
            .unwrap_or_else(|| [get(&run.r), get(&run.g), get(&run.b)]);
        self.alpha = playing.faded.unwrap_or_else(|| get(&run.a));
        playing.prev_roll = std::mem::replace(&mut playing.roll, get(&run.roll));
        playing.light = get(&run.light);
        if let Some((rule, _)) = playing.rises {
            self.alpha = rule.alpha(self.lifetime - age);
            self.size = rule.grown(run.size.at(0, run.step), age);
        }
        let sprite = playing
            .sprites
            .get(run.sprite.step_at(age, run.step))
            .copied();
        if let Some(sprite) = sprite {
            self.set_sprite(&sprite);
        }
    }

    /// `ParticleGeyser.tick`: false once something stops it.
    fn rise(&mut self, chunks: &ChunkStore, block_state_table: BlockStateTable) -> bool {
        let in_water = self.in_water(chunks, block_state_table);
        if let Kind::Recorded(playing) = &mut self.kind
            && let Some((rule, drifts)) = &mut playing.rises
        {
            self.vel = rule.way(self.vel, in_water, drifts);
        }
        self.age += 1;
        self.move_with_collision(chunks, block_state_table);
        self.look();
        !self.stopped_by_collision
    }

    pub(super) fn tick_recorded(
        &mut self,
        chunks: &ChunkStore,
        block_state_table: BlockStateTable,
    ) -> bool {
        let Kind::Recorded(playing) = &self.kind else {
            return false;
        };
        if playing.rises.is_some() {
            return self.rise(chunks, block_state_table);
        }
        let recording = playing.recording;
        self.vel = playing.at(self.age + 1) - playing.at(self.age);
        self.age += 1;
        if recording.physics {
            self.move_with_collision(chunks, block_state_table);
        } else {
            self.pos += self.vel;
        }
        self.look();
        if self.on_ground
            && let Kind::Recorded(playing) = &mut self.kind
        {
            playing.landed += 1;
            return !recording.gone_on_ground;
        }
        true
    }
}

impl Particle {
    /// Adds what it gave off on its last tick, and from where.
    pub(super) fn gives(&self, all: &mut Vec<(DVec3, Given)>) {
        let Kind::Recorded(playing) = &self.kind else {
            return;
        };
        let middle = DVec3::splat(0.5);
        if playing.landed == 1 {
            let landed = given(&playing.recording.given_landed, &playing.recording.lands);
            for (_, given) in landed {
                all.push((self.pos, given.clone().placed(DVec3::ZERO)));
            }
        }
        // The recording sets out in the middle of a block.
        let from = middle + playing.at(self.age);
        for (tick, given) in given(&playing.run.given, &playing.run.leaves) {
            if tick + 1 == self.age {
                let off = given.place() - from;
                all.push((self.pos, given.clone().placed(off)));
            }
        }
    }
}

impl ParticleStore {
    pub(super) fn add_recorded(
        &mut self,
        recording: &'static Recording,
        color: Option<[f32; 3]>,
        pos: DVec3,
        vel: DVec3,
    ) {
        // Of the lives that began most alike, any.
        let away = |run: &Run| DVec3::from(run.speed).distance_squared(vel);
        let nearest = recording.runs.iter().map(away).fold(f64::MAX, f64::min);
        let alike: Vec<&Run> = recording
            .runs
            .iter()
            .filter(|run| away(run) <= nearest + 1.0e-4)
            .collect();
        let Some(&run) = fastrand::choice(&alike) else {
            return;
        };
        let further = if recording.name == PORTAL {
            vel - DVec3::from(run.speed)
        } else {
            DVec3::ZERO
        };
        // The few without speed would all go one way.
        let drifts = DRIFTING.contains(&recording.name.as_str()) && vel.x == 0.0 && vel.z == 0.0;
        let (turn, power) = if drifts {
            (
                fastrand::f64() * std::f64::consts::TAU,
                0.5 + fastrand::f64(),
            )
        } else {
            (0.0, 1.0)
        };
        self.play(recording, run, color, pos, (further, turn, power));
    }

    /// An effect's swirl. Its speed is its colour, which only slows one of
    /// green alone, so its recordings are of all kinds of speeds.
    pub(super) fn add_swirl(&mut self, recording: &'static Recording, color: [f32; 3], pos: DVec3) {
        let slow = |speed: [f64; 3]| speed[0] == 0.0 && speed[2] == 0.0;
        let wanted = color[0] == 0.0 && color[2] == 0.0;
        let (alike, others): (Vec<&Run>, Vec<&Run>) = recording
            .runs
            .iter()
            .partition(|run| slow(run.speed) == wanted);
        let of = if alike.is_empty() { others } else { alike };
        if let Some(&run) = fastrand::choice(&of) {
            let turn = fastrand::f64() * std::f64::consts::TAU;
            self.play(recording, run, Some(color), pos, (DVec3::ZERO, turn, 1.0));
        }
    }

    /// One of a broken potion's: the pack's `name` in `color`, thrown `power`
    /// times as fast.
    pub fn add_thrown_swirl(
        &mut self,
        name: &str,
        color: [f32; 3],
        pos: DVec3,
        power: f64,
        camera_pos: DVec3,
    ) {
        if beyond_particle_range(camera_pos, pos) {
            return;
        }
        let Some(recording) = by_options(name) else {
            return;
        };
        // One that is asked for without any speed sets out slower.
        let fast = |run: &&Run| run.speed[0] != 0.0 || run.speed[2] != 0.0;
        let runs: Vec<&Run> = recording.runs.iter().filter(fast).collect();
        if let Some(&run) = fastrand::choice(&runs) {
            let turn = fastrand::f64() * std::f64::consts::TAU;
            self.play(recording, run, Some(color), pos, (DVec3::ZERO, turn, power));
        }
    }

    fn play(
        &mut self,
        recording: &'static Recording,
        run: &'static Run,
        color: Option<[f32; 3]>,
        pos: DVec3,
        (further, turn, power): (DVec3, f64, f64),
    ) {
        let sprites = recording
            .sprites
            .iter()
            .map(|name| run.region(self.uv_map.get_region(atlas_name(name))))
            .collect();
        let playing = Playing {
            recording,
            run,
            color,
            sprites,
            prev_roll: 0.0,
            roll: 0.0,
            light: 0.0,
            landed: 0,
            further,
            turn,
            power,
            faded: None,
            rises: rising::of(&recording.name).map(|rule| (rule, false)),
        };
        let life = (playing.rises).map_or(run.life, |(rule, _)| fastrand::i32(rule.lives()));
        let at = playing.at(0);
        let mut particle = Particle::base(Kind::Recorded(Box::new(playing)), pos + at, DVec3::ZERO);
        particle.lifetime = life;
        particle.look();
        if let Kind::Recorded(playing) = &mut particle.kind {
            playing.prev_roll = playing.roll;
        }
        particle.fade_near(self.modded.camera_pos);
        self.push(particle);
    }

    /// Adds what the recorded particles left on their last tick.
    pub(super) fn finish_recorded(&mut self, left: Vec<(DVec3, Given)>) {
        for (from, given) in left {
            match given {
                Given::Particle { kind, at, velocity } => {
                    let camera = self.modded.camera_pos;
                    self.add_server_particle(kind, false, from + at, velocity, camera);
                }
                Given::Sound {
                    event,
                    category,
                    at,
                    volume,
                    pitch,
                } => self.add_sounds(vec![ParticleSound {
                    event,
                    category,
                    pos: from + at,
                    volume,
                    pitch,
                }]),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recording(json: &str) -> &'static Recording {
        Box::leak(Box::new(serde_json::from_str(json).unwrap()))
    }

    /// Against the exporter's recording of one 1.3633 off.
    #[test]
    fn portal_dust_is_drawn_back() {
        let x = |tick| 1.3633 * drawn_back(tick, 41);
        assert_eq!(x(0), 0.0);
        for (tick, at) in [(6, 1.506), (18, 1.425), (36, 0.382), (40, 0.0)] {
            assert!((x(tick) - at).abs() < 2.0e-3, "{tick}: {}", x(tick));
        }
    }

    #[test]
    fn columns_blend_between_the_ticks_kept() {
        let column: Column = serde_json::from_str("[0, 1, 3]").unwrap();
        assert_eq!(column.at(1, 2), 0.5);
        assert_eq!(column.at(4, 2), 3.0);
        assert_eq!(column.at(90, 2), 3.0);
        assert_eq!(column.step_at(3, 2), 1);
        assert_eq!(serde_json::from_str::<Column>("4").unwrap().at(9, 1), 4.0);
    }

    #[test]
    fn a_thrown_swirl_goes_further_but_falls_alike() {
        let way = dvec3(1.0, 0.3, 2.0);
        assert_eq!(thrown(way, 4, 0.2, 1.0), way);
        let far = thrown(way, 1, 0.3, 2.0);
        assert_eq!((far.x, far.z), (2.0, 4.0));
        // Twice what it had over the 0.1 that all have.
        assert!((far.y - 0.5).abs() < 1.0e-9);
    }

    #[test]
    fn a_particle_follows_its_recording_and_leaves_what_it_left() {
        let recording = recording(
            r#"{"sprites": ["minecraft:flame"], "runs": [{
                "speed": [0, 0, 0], "life": 3, "step": 1, "y": [0, 1, 2], "size": 0.1,
                "a": 1, "leaves": [[1, "minecraft:flame", 0.5, 2.5, 0.5, 0, 0, 0]]
            }]}"#,
        );
        let playing = Playing {
            recording,
            run: &recording.runs[0],
            color: None,
            sprites: vec![AtlasRegion::UNIT],
            prev_roll: 0.0,
            roll: 0.0,
            light: 0.0,
            landed: 0,
            further: DVec3::ZERO,
            turn: 0.0,
            power: 1.0,
            faded: None,
            rises: None,
        };
        let mut particle = Particle::base(
            Kind::Recorded(Box::new(playing)),
            DVec3::Y * 80.0,
            DVec3::ZERO,
        );
        particle.lifetime = 3;
        let chunks = ChunkStore::new(2);
        let table = BlockStateTable::native();
        let mut given = Vec::new();
        assert!(particle.tick_recorded(&chunks, table));
        particle.gives(&mut given);
        assert_eq!(particle.pos.y, 81.0);
        assert!(given.is_empty());
        particle.tick_recorded(&chunks, table);
        particle.gives(&mut given);
        assert_eq!(given.len(), 1);
        assert_eq!(given[0].0 + given[0].1.place(), DVec3::Y * 82.0);
    }
}
