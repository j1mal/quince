//! Mods' particles, and the vanilla ones their blocks need that pomme has no
//! other code for. `modded/compat` says for each which vanilla
//! particle it moves like and with what numbers; the sprites come from the
//! pack. A type nobody described isn't drawn.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_protocol::registries::{ClientRegistry, RegistryTable};
use serde::Deserialize;

use super::*;
use crate::compat::FILES;

/// The vanilla particle whose code a modded one shares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Like {
    /// `DripParticle.DripHangParticle`, `FallAndLandParticle` and
    /// `DripLandParticle`.
    DripHang,
    DripFall,
    DripLand,
    /// `LavaParticle`.
    Lava,
    /// `CherryParticle`.
    FallingLeaf,
    /// `CampfireSmokeParticle`.
    CampfireSmoke,
}

/// A sound at the particle, its volume picked from a range.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Sound {
    event: String,
    volume: [f32; 2],
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[serde(skip)]
    name: String,
    like: Like,
    /// The number the particle's own code uses; each behaviour has a usual
    /// one.
    gravity: Option<f32>,
    lifetime: Option<i32>,
    /// A lifetime of this over a random 0.2 to 1.
    lifetime_over: Option<f64>,
    #[serde(default = "white")]
    color: [f32; 3],
    #[serde(default = "opaque")]
    alpha: f32,
    /// Full block light.
    #[serde(default)]
    glow: bool,
    /// The quad sizes a leaf picks from.
    #[serde(default)]
    sizes: Vec<f32>,
    /// What a hanging drop falls as, or a falling one lands as.
    next: Option<String>,
    /// What it leaves behind, less and less with age.
    trail: Option<String>,
    /// Played when a falling drop lands.
    sound: Option<Sound>,
    /// Instead of the ones the pack's own particle file lists.
    textures: Option<Vec<String>>,
    /// `ParticleType.getOverrideLimiter`.
    #[serde(default)]
    pub(super) always_show: bool,
}

/// What a mod has particles leave behind in place of their usual, by the
/// particle's name: `trails` in `modded/compat/<mod>.json`.
static TRAILS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let mut trails: HashMap<String, String> =
        crate::ui::pack_tooltips::section("trails").unwrap_or_default();
    trails.retain(|_, trail| by_options(trail).is_some());
    trails
});

impl Definition {
    fn trail(&self) -> Option<&str> {
        let usual = self.trail.as_ref()?;
        Some(TRAILS.get(&self.name).unwrap_or(usual))
    }
}

fn white() -> [f32; 3] {
    [1.0; 3]
}

fn opaque() -> f32 {
    1.0
}

/// When a block gives off particles, by the event.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BlockParticles {
    /// `Block.animateTick`.
    pub animate: Vec<Emission>,
    /// `Block.attack`: a survival player starts to break it.
    pub attack: Vec<Emission>,
    /// `Block.entityInside`, for the local player walking into it.
    pub touch: Vec<Emission>,
}

/// Particles a block gives off around `center`, up to `spread` away on each
/// axis and likelier near it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Emission {
    pub particle: String,
    /// Once in this many times.
    #[serde(default = "one")]
    pub chance: u32,
    #[serde(default = "one")]
    pub count: u32,
    #[serde(default)]
    pub center: [f64; 3],
    #[serde(default)]
    pub spread: [f64; 3],
    #[serde(default)]
    pub velocity: [f64; 3],
    /// Only with air above.
    #[serde(default)]
    pub open_above: bool,
    /// Off the whole underside instead, unless the block below covers it
    /// (`ParticleUtils.spawnParticleBelow`).
    #[serde(default)]
    pub below: bool,
}

fn one() -> u32 {
    1
}

#[derive(Default, Deserialize)]
struct File {
    #[serde(default)]
    particles: HashMap<String, Definition>,
    #[serde(default)]
    block_particles: HashMap<String, BlockParticles>,
}

/// `modded/compat`'s particles together.
fn described() -> File {
    let mut all = File::default();
    for (_, json) in FILES {
        let file: File = serde_json::from_str(json).expect("embedded particle data is valid");
        all.particles.extend(file.particles);
        all.block_particles.extend(file.block_particles);
    }
    for (name, definition) in &mut all.particles {
        definition.name = name.clone();
    }
    all
}

/// Nothing without a pack, so an unmodded game is as upstream has it.
static ACTIVE: LazyLock<File> = LazyLock::new(|| match pomme_modpack::active() {
    Some(_) => described(),
    None => File::default(),
});

/// The described particle of a native registry id.
pub(super) fn by_id(id: u32) -> Option<&'static Definition> {
    let name = RegistryTable::native().name_of(ClientRegistry::ParticleType, id)?;
    ACTIVE.particles.get(name)
}

/// The particle `name`, whoever draws it.
pub fn by_name(name: &str) -> Option<ServerParticleKind> {
    RegistryTable::native()
        .id_of(ClientRegistry::ParticleType, name)
        .and_then(ServerParticleKind::from_id)
}

/// The particle a command would write as `options`. With options that matter
/// to its looks it is always one of the export's.
pub fn by_options(options: &str) -> Option<ServerParticleKind> {
    let recorded = || recorded::by_options(options).map(ServerParticleKind::Recorded);
    if options.contains(' ') {
        return recorded();
    }
    by_name(options.strip_prefix("minecraft:").unwrap_or(options)).or_else(recorded)
}

pub fn of_block(name: &str) -> Option<&'static BlockParticles> {
    ACTIVE.block_particles.get(name)
}

/// A particle file's texture as the atlas names it.
fn atlas_name(texture: &str) -> String {
    match texture.split_once(':') {
        None | Some(("minecraft", _)) => {
            format!("particle/{}", texture.trim_start_matches("minecraft:"))
        }
        Some((namespace, path)) => format!("{namespace}:particle/{path}"),
    }
}

/// `assets/<namespace>/particles/<path>.json` of the pack.
fn pack_textures(name: &str) -> Option<Vec<String>> {
    #[derive(Deserialize)]
    struct Description {
        textures: Vec<String>,
    }
    let (namespace, path) = name.split_once(':')?;
    let read = pomme_modpack::active()?
        .resource(&format!("assets/{namespace}/particles/{path}.json"))
        .map_err(|e| e.to_string());
    let description: Result<Description, _> =
        read.and_then(|json| serde_json::from_slice(&json).map_err(|e| e.to_string()));
    description
        .inspect_err(|error| tracing::warn!("mod particle {name}: {error}"))
        .ok()
        .map(|description| description.textures)
}

/// Every described particle the pack registers, with its frames' atlas names.
fn frames() -> &'static HashMap<&'static str, Vec<String>> {
    static FRAMES: LazyLock<HashMap<&'static str, Vec<String>>> = LazyLock::new(|| {
        let native = RegistryTable::native();
        let registered = ACTIVE.particles.iter().filter(|(name, _)| {
            native
                .id_of(ClientRegistry::ParticleType, name.as_str())
                .is_some()
        });
        registered
            .filter_map(|(name, definition)| {
                let textures = definition.textures.clone();
                let textures = textures.or_else(|| pack_textures(name))?;
                let names: Vec<_> = textures.iter().map(|t| atlas_name(t)).collect();
                (!names.is_empty()).then_some((name.as_str(), names))
            })
            .collect()
    });
    &FRAMES
}

pub(super) fn atlas_sprites() -> impl Iterator<Item = &'static str> {
    frames().values().flatten().map(String::as_str)
}

/// A sound a particle made, for the level to play.
pub struct ParticleSound {
    pub event: &'static str,
    pub category: u8,
    pub pos: DVec3,
    pub volume: f32,
    pub pitch: f32,
}

/// What a particle left for the store to do.
pub(super) struct Left {
    /// The particle that follows, its place and velocity.
    next: Option<(&'static str, DVec3, DVec3)>,
    sound: Option<ParticleSound>,
}

/// The store's side of modded particles.
pub(super) struct Modded {
    sprites: HashMap<&'static str, Vec<AtlasRegion>>,
    pub(super) camera_pos: DVec3,
    sounds: Vec<ParticleSound>,
}

impl Modded {
    pub(super) fn new(uv_map: &AtlasUVMap) -> Self {
        let regions = |names: &Vec<String>| names.iter().map(|n| uv_map.get_region(n)).collect();
        Self {
            sprites: frames().iter().map(|(k, v)| (*k, regions(v))).collect(),
            camera_pos: DVec3::ZERO,
            sounds: Vec::new(),
        }
    }
}

impl ParticleStore {
    pub(super) fn add_modded(&mut self, definition: &'static Definition, pos: DVec3, vel: DVec3) {
        if let Some(frames) = self.modded.sprites.get(definition.name.as_str())
            && let Some(particle) = Particle::modded(definition, pos, vel, frames)
        {
            self.push(particle);
        }
    }

    /// `ClientLevel.addParticle` from inside the particle tick.
    pub(super) fn finish_modded(&mut self, left: Vec<Left>) {
        for Left { next, sound } in left {
            if let Some((name, pos, vel)) = next
                && let Some(kind) = by_options(name)
            {
                self.add_server_particle(kind, false, pos, vel, self.modded.camera_pos);
            }
            self.modded.sounds.extend(sound);
        }
    }

    /// Sounds blocks made by themselves, to play with the particles' own.
    pub fn add_sounds(&mut self, sounds: Vec<ParticleSound>) {
        self.modded.sounds.extend(sounds);
    }

    /// The sounds particles made since the last call. `camera_pos` is where
    /// the next ones are seen from.
    pub fn take_sounds(&mut self, camera_pos: DVec3) -> Vec<ParticleSound> {
        self.modded.camera_pos = camera_pos;
        std::mem::take(&mut self.modded.sounds)
    }
}

/// A living modded particle's own state.
pub(super) struct Motion {
    definition: &'static Definition,
    pub(super) half_width: f64,
    /// `Particle.oRoll` and `roll`, in radians.
    prev_roll: f32,
    roll: f32,
    roll_speed: f32,
    roll_acceleration: f32,
    /// The way a leaf drifts.
    drift: DVec3,
}

impl Motion {
    pub(super) fn translucent(&self) -> bool {
        self.definition.like == Like::CampfireSmoke
    }

    pub(super) fn glows(&self) -> bool {
        self.definition.glow
    }

    pub(super) fn roll(&self, partial_tick: f32) -> f32 {
        self.prev_roll + (self.roll - self.prev_roll) * partial_tick
    }

    /// Whether `Particle.tick` moves it, rather than code of its own.
    pub(super) fn plain(&self) -> bool {
        self.definition.like == Like::Lava
    }

    pub(super) fn shrink(&self, progress: f32) -> f32 {
        match self.definition.like {
            Like::Lava => 1.0 - progress * progress,
            _ => 1.0,
        }
    }
}

/// `n / (Math.random() * 0.8 + 0.2)`, as an int.
fn lifetime_over(n: f64) -> i32 {
    (n / (fastrand::f64() * 0.8 + 0.2)) as i32
}

/// `CherryParticle`'s lifetime.
const LEAF_LIFETIME: i32 = 300;

impl Particle {
    /// The particle's constructor and what its provider sets after.
    fn modded(
        definition: &'static Definition,
        pos: DVec3,
        vel: DVec3,
        frames: &[AtlasRegion],
    ) -> Option<Self> {
        let motion = Motion {
            definition,
            half_width: HALF_WIDTH,
            prev_roll: 0.0,
            roll: 0.0,
            roll_speed: 0.0,
            roll_acceleration: 0.0,
            drift: DVec3::ZERO,
        };
        let mut frame = fastrand::usize(..frames.len().max(1));
        let mut p = Self::base(Kind::Modded(Box::new(motion)), pos, DVec3::ZERO);
        let Kind::Modded(motion) = &mut p.kind else {
            return None;
        };
        let (gravity, lifetime) = match definition.like {
            Like::DripHang | Like::DripFall | Like::DripLand => {
                motion.half_width = 0.005;
                match definition.like {
                    Like::DripHang => (0.06 * 0.02, 40),
                    Like::DripFall => (0.06, lifetime_over(64.0)),
                    _ => (0.06, lifetime_over(16.0)),
                }
            }
            Like::Lava => {
                p.vel = Self::jittered_velocity(DVec3::ZERO) * f64::from(0.8_f32);
                p.vel.y = f64::from(fastrand::f32() * 0.4 + 0.05);
                p.friction = f64::from(0.999_f32);
                p.size *= fastrand::f32() * 2.0 + 0.2;
                (0.75, lifetime_over(16.0))
            }
            Like::FallingLeaf => {
                let either = |value: f32| if fastrand::bool() { -value } else { value };
                motion.roll_speed = either(30.0_f32.to_radians());
                motion.roll_acceleration = either(5.0_f32.to_radians());
                let angle = f64::from(fastrand::f32() * 60.0).to_radians();
                motion.drift = dvec3(angle.cos(), 0.0, angle.sin()) * 2.0;
                p.size = fastrand::choice(&definition.sizes).copied().unwrap_or(0.05);
                motion.half_width = f64::from(p.size) / 2.0;
                p.friction = 1.0;
                // `SpriteSet.get(nextInt(n), n)`, which never picks the last.
                frame = frame * frames.len().saturating_sub(1) / frames.len().max(1);
                (7.5e-4, LEAF_LIFETIME)
            }
            Like::CampfireSmoke => {
                motion.half_width = 0.125;
                p.vel = vel + DVec3::Y * f64::from(fastrand::f32() / 500.0);
                p.size *= 3.0;
                let lifetime = definition.lifetime.unwrap_or(80);
                (3.0e-6, lifetime + fastrand::i32(0..50))
            }
        };
        p.gravity = f64::from(definition.gravity.unwrap_or(gravity));
        p.lifetime = match (definition.lifetime_over, definition.lifetime) {
            (Some(over), _) => lifetime_over(over),
            (None, Some(ticks)) if definition.like != Like::CampfireSmoke => ticks,
            _ => lifetime,
        };
        p.color = definition.color;
        p.alpha = definition.alpha;
        p.set_sprite(frames.get(frame)?);
        Some(p)
    }

    /// The tick of a particle whose code doesn't go through
    /// `Particle.tick`. False once it is gone.
    pub(super) fn tick_modded(
        &mut self,
        chunks: &ChunkStore,
        block_state_table: BlockStateTable,
    ) -> bool {
        self.age += 1;
        let Kind::Modded(motion) = &mut self.kind else {
            return false;
        };
        let like = motion.definition.like;
        match like {
            Like::FallingLeaf => {
                let progress = (self.age as f32 / LEAF_LIFETIME as f32).min(1.0);
                self.vel += motion.drift * f64::from(progress).powf(1.25) * f64::from(0.0025_f32);
                motion.roll_speed += motion.roll_acceleration / 20.0;
                motion.prev_roll = motion.roll;
                motion.roll += motion.roll_speed / 20.0;
            }
            Like::CampfireSmoke => {
                if self.alpha <= 0.0 {
                    return false;
                }
                let sway = || {
                    f64::from(fastrand::f32() / 5000.0 * if fastrand::bool() { 1.0 } else { -1.0 })
                };
                self.vel.x += sway();
                self.vel.z += sway();
            }
            _ => {}
        }
        self.vel.y -= self.gravity;
        self.move_with_collision(chunks, block_state_table);
        match like {
            Like::DripFall if self.on_ground => return false,
            Like::FallingLeaf => {
                let blocked = self.age > 1 && (self.vel.x == 0.0 || self.vel.z == 0.0);
                return !(self.on_ground || blocked);
            }
            Like::CampfireSmoke => {
                if self.age >= self.lifetime - 60 && self.alpha > 0.01 {
                    self.alpha -= 0.015;
                }
                return true;
            }
            Like::DripHang => self.vel *= 0.02,
            _ => {}
        }
        self.vel *= self.friction;
        true
    }

    /// What the particle's last tick leaves behind, `alive` being whether it
    /// goes on.
    pub(super) fn leaves(&self, alive: bool) -> Option<Left> {
        let Kind::Modded(motion) = &self.kind else {
            return None;
        };
        let definition = motion.definition;
        if alive {
            let faded = self.age as f32 / self.lifetime as f32;
            let trail = definition.trail();
            let next = trail.filter(|_| fastrand::f32() > faded)?;
            return Some(Left {
                next: Some((next, self.pos, self.vel)),
                sound: None,
            });
        }
        let ended = match definition.like {
            Like::DripHang => true,
            Like::DripFall => self.on_ground,
            _ => false,
        };
        ended.then(|| Left {
            next: definition
                .next
                .as_deref()
                .map(|next| (next, self.pos, DVec3::ZERO)),
            sound: definition.sound.as_ref().map(|sound| {
                let [low, high] = sound.volume;
                ParticleSound {
                    event: &sound.event,
                    category: crate::audio::CATEGORY_BLOCKS,
                    pos: self.pos,
                    volume: fastrand::f32() * (high - low) + low,
                    pitch: 1.0,
                }
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::particle::tests::sprites;

    fn definition(name: &str) -> &'static Definition {
        static ALL: LazyLock<File> = LazyLock::new(described);
        &ALL.particles[name]
    }

    fn spawn(name: &str) -> Particle {
        Particle::modded(
            definition(name),
            DVec3::Y * 80.0,
            DVec3::ZERO,
            &[AtlasRegion::UNIT],
        )
        .unwrap()
    }

    /// Ticks in the air until the particle is gone, or `limit` ticks.
    fn live(p: &mut Particle, limit: i32) -> i32 {
        let chunks = ChunkStore::new(2);
        let table = BlockStateTable::native();
        (0..limit)
            .find(|_| !p.tick(&chunks, table, &sprites()))
            .unwrap_or(limit)
    }

    /// Every name a file mentions is described in one or drawn by pomme.
    #[test]
    fn the_files_name_particles_that_exist() {
        let all = described();
        let known = |name: &str| all.particles.contains_key(name) || by_name(name).is_some();
        for definition in all.particles.values() {
            for name in definition.next.iter().chain(&definition.trail) {
                assert!(known(name), "{name}");
            }
        }
        for (block, particles) in &all.block_particles {
            let BlockParticles {
                animate,
                attack,
                touch,
            } = particles;
            for emission in animate.iter().chain(attack).chain(touch) {
                assert!(known(&emission.particle), "{block}: {}", emission.particle);
                assert!(emission.chance > 0, "{block}");
            }
        }
    }

    #[test]
    fn a_hanging_drop_falls_when_its_time_is_up() {
        let mut drop = spawn("biomesoplenty:dripping_blood");
        assert_eq!(live(&mut drop, 1000), 100);
        assert!((80.0 - drop.pos.y) < 0.01, "it hangs: {}", drop.pos.y);
        let left = drop.leaves(false).unwrap();
        assert_eq!(left.next.unwrap().0, "biomesoplenty:falling_blood");
        assert!(left.sound.is_none());
    }

    #[test]
    fn a_falling_drop_lands_only_on_ground() {
        let mut drop = spawn("biomesoplenty:falling_blood");
        live(&mut drop, 10);
        assert!(drop.pos.y < 80.0);
        assert!(drop.leaves(false).is_none());
        drop.on_ground = true;
        let left = drop.leaves(false).unwrap();
        assert_eq!(left.next.unwrap().0, "biomesoplenty:landing_blood");
        let sound = left.sound.unwrap();
        assert_eq!(sound.event, "biomesoplenty:block.flesh_tendon.drip");
        assert!((0.3..=1.0).contains(&sound.volume));
    }

    #[test]
    fn a_leaf_turns_and_drifts_down_for_its_fifteen_seconds() {
        let mut leaf = spawn("biomesoplenty:maple_leaves");
        assert!([0.1, 0.125].contains(&leaf.size));
        live(&mut leaf, 100);
        assert!(leaf.vel.y < 0.0 && leaf.vel.x > 0.0 && leaf.vel.z >= 0.0);
        let Kind::Modded(motion) = &leaf.kind else {
            panic!();
        };
        assert_ne!(motion.roll(0.0), motion.roll(1.0));
        assert_eq!(live(&mut leaf, 1000), LEAF_LIFETIME - 100);
        assert!(leaf.leaves(false).is_none());
    }

    #[test]
    fn pus_pops_up_and_shrinks_without_a_trail() {
        let mut pus = spawn("biomesoplenty:pus");
        assert!(pus.vel.y >= 0.05);
        let size = pus.quad_size(0.0);
        live(&mut pus, 5);
        assert!(pus.quad_size(0.0) < size);
        assert!(pus.leaves(true).is_none());
    }

    #[test]
    fn signal_smoke_rises_until_it_has_faded() {
        let mut smoke = spawn("campfire_signal_smoke");
        smoke.vel.y = 0.02;
        assert!(smoke.kind.translucent() && definition("campfire_signal_smoke").always_show);
        let lived = live(&mut smoke, 1000);
        assert!((280..330).contains(&lived), "{lived}");
        assert!(smoke.pos.y > 84.0 && smoke.alpha < 0.1);
    }

    #[test]
    fn textures_are_named_as_the_atlas_names_them() {
        assert_eq!(atlas_name("minecraft:drip_hang"), "particle/drip_hang");
        assert_eq!(atlas_name("lava"), "particle/lava");
        assert_eq!(atlas_name("mod:leaf_0"), "mod:particle/leaf_0");
    }
}
