//! The client-side level ticks a mod's content needs that vanilla has no
//! packet for: what its blocks do to the player's touch, the sounds its
//! particles make, and what its biomes sound like.

use std::collections::HashMap;
use std::sync::Arc;

use glam::{DVec3, Vec3};

use crate::app::phases::in_game::GameState;
use crate::audio::biome::{BiomeAudio, BiomeSounds, Surroundings};
use crate::audio::jukebox::Jukeboxes;
use crate::audio::music_choice::{self, Scene};
use crate::audio::{AudioEngine, SoundRef};
use crate::entity::components::Position;
use crate::net::registry_holder::RegistryHolder;
use crate::particle::ServerParticleKind;
use crate::position::BlockPos;
use crate::ui::text::TextSpan;
use crate::world::air_particles::BiomeAir;
use crate::world::block::FluidKind;
use crate::world::block::idle::Entities;
use crate::world::block::particles::{LevelParticle, on_touch};
use crate::world::chunk::HeightmapKind;
use crate::world::geysers::Geysers;
use crate::world::level::LevelContext;
use crate::world::shown_items::Around;

#[derive(Default)]
pub struct ModdedLevel {
    biome_audio: BiomeAudio,
    pub jukeboxes: Jukeboxes,
    /// Every biome's sounds and air by id, and the registries they were read
    /// from.
    biome_sounds: Vec<Option<BiomeSounds>>,
    biome_air: BiomeAir,
    geysers: Geysers,
    read_from: Option<Arc<RegistryHolder>>,
    dimension: String,
    /// The biomes of each tag.
    pub biome_tags: HashMap<String, Vec<u32>>,
    /// The dimension type's `has_skylight`.
    pub has_sky: bool,
    idle: Entities,
    pub totems: super::mob_signals::Totems,
    pub dive: super::own_sounds::Dive,
    pub end_flash: crate::world::end_flash::FlashSound,
    pub wet: super::splashes::Wet,
    /// The blocks the player is already inside of.
    touching: Vec<BlockPos>,
}

/// How far one sees in the water here, of the usual distance: shorter in
/// swamps, which 1.20.1 has a tag for.
pub fn water_sight(game: &GameState) -> f32 {
    let feet = game.player.position.floor().as_ivec3();
    let biome = game.chunk_store.biome_id(feet.x, feet.y, feet.z);
    let tag = game
        .modded_level
        .biome_tags
        .get("minecraft:has_closer_water_fog");
    if tag.is_some_and(|biomes| biomes.contains(&biome)) {
        0.85
    } else {
        1.0
    }
}

pub fn tick(audio: &mut AudioEngine, game: &mut GameState, camera_pos: DVec3) {
    tick_touch(game);
    tick_idle(game);
    tick_food(game, camera_pos);
    super::fireworks::tick(game, camera_pos);
    super::mob_signals::tick(game, camera_pos);
    super::own_sounds::tick(audio, game);
    crate::world::end_flash::tick(audio, game, camera_pos.into());
    super::splashes::tick(game, camera_pos);
    super::snowflakes::tick(game, camera_pos);
    crate::particle::options::tick(game, camera_pos);
    game.interaction.too_hot = game.dimension == "minecraft:the_nether";
    for event in std::mem::take(&mut game.interaction.world_events) {
        super::world_events::happened(audio, game, event, camera_pos);
    }
    for sound in game.particle_store.take_sounds(camera_pos) {
        audio.play_world_sound(
            &SoundRef::from_id(sound.event),
            sound.category,
            Position::from(sound.pos),
            sound.volume,
            sound.pitch,
            fastrand::u64(..),
        );
    }
    tick_biome(audio, game);
    if !game.deterministic {
        let drifting = game.modded_level.biome_air.tick(
            &game.chunk_store,
            game.block_registry.block_state_table(),
            *game.player.position,
            game.sky_state.rain() > 0.2,
            &mut fastrand::Rng::new(),
        );
        game.particle_store.add_level_particles(drifting);
    }
}

/// What the block entities around the player give off by themselves.
fn tick_idle(game: &mut GameState) {
    if game.deterministic || pomme_modpack::active().is_none() {
        return;
    }
    let registry = &game.block_registry;
    let mut level = LevelContext::new(&game.chunk_store, registry.block_state_table());
    let idle = &mut game.modded_level.idle;
    let mut random = fastrand::Rng::new();
    idle.tick(registry, *game.player.position, &mut level, &mut random);
    let biomes = crate::net::connection::biome_registry(&game.registries);
    let biome_at = |pos: BlockPos| {
        let biome = game.chunk_store.biome_id(pos.x, pos.y, pos.z) as usize;
        let found = biomes.and_then(|biomes| biomes.map.get_index(biome));
        found.map_or_else(String::new, |(name, _)| name.to_string())
    };
    let (geysers, player) = (&mut game.modded_level.geysers, *game.player.position);
    geysers.tick(&mut level, &game.dimension, player, biome_at);
    let LevelContext {
        particles,
        mut sounds,
        ..
    } = level;
    // Those too far off to hear would take the audible ones' channels.
    sounds.retain(|sound| {
        let reach = 16.0 * f64::from(sound.volume.max(1.0));
        sound.pos.distance(*game.player.position) <= reach
    });
    game.particle_store.add_level_particles(particles);
    game.particle_store.add_sounds(sounds);
}

/// The smoke over what lies on a fire, as `CampfireBlockEntity.particleTick`
/// makes it.
fn tick_food(game: &mut GameState, camera_pos: DVec3) {
    /// As far as such small particles show.
    const FAR: f64 = 32.0;
    if game.deterministic {
        return;
    }
    let mut smoke = Vec::new();
    for (pos, entity) in game.chunk_store.block_entities.near(camera_pos, FAR) {
        if entity.shown.is_empty() {
            continue;
        }
        let state = game.chunk_store.get_block_state(pos.x, pos.y, pos.z);
        let properties = game.block_registry.block_state_data(state).properties();
        let around = Around::new(entity, properties, *pos, game.recipe_book.item_tags());
        for shown in &entity.shown {
            let Some(rule) = shown.smoke(properties).filter(|_| fastrand::f32() < 0.2) else {
                continue;
            };
            for pose in shown.poses(&around) {
                let mut at = pose.transform_point3(Vec3::ZERO).as_dvec3();
                at.y = rule.up;
                let puff = LevelParticle {
                    kind: ServerParticleKind::Smoke,
                    pos: pos.corner() + at,
                    velocity: DVec3::new(0.0, 5.0e-4, 0.0),
                };
                smoke.extend(std::iter::repeat_n(puff, rule.puffs));
            }
        }
    }
    game.particle_store.add_level_particles(smoke);
}

/// `Entity.checkInsideBlocks` for the blocks that give off particles. The
/// game clears such a block on the first touch, which the server's answer
/// does here, so each counts once.
fn tick_touch(game: &mut GameState) {
    if pomme_modpack::active().is_none() {
        return;
    }
    let aabb = game.player.bounding_box();
    let low = (aabb.min + DVec3::splat(1.0e-7)).floor().as_ivec3();
    let high = (aabb.max - DVec3::splat(1.0e-7)).floor().as_ivec3();
    let mut touching = Vec::new();
    for x in low.x..=high.x {
        for y in low.y..=high.y {
            for z in low.z..=high.z {
                let pos = BlockPos::new(x, y, z);
                let state = game.chunk_store.get_block_state(x, y, z);
                let block = game.block_registry.block_state_data(state).id();
                let spawned = on_touch(block, pos);
                if spawned.is_empty() {
                    continue;
                }
                touching.push(pos);
                if !game.modded_level.touching.contains(&pos) {
                    game.particle_store.add_level_particles(spawned);
                }
            }
        }
    }
    game.modded_level.touching = touching;
}

fn tick_biome(audio: &mut AudioEngine, game: &mut GameState) {
    let level = &mut game.modded_level;
    let registry = crate::net::connection::biome_registry(&game.registries);
    let same_registries =
        matches!(&level.read_from, Some(read) if Arc::ptr_eq(read, &game.registries));
    if !same_registries || level.dimension != game.dimension {
        level.dimension.clone_from(&game.dimension);
        level.biome_audio.leave_level(audio);
        level.jukeboxes.stop_all(audio);
    }
    if !same_registries {
        let biomes = || registry.into_iter().flat_map(|registry| &registry.map);
        level.biome_sounds = biomes()
            .map(|(_, biome)| BiomeSounds::read(biome))
            .collect();
        level.biome_air = BiomeAir::read(biomes().map(|(name, biome)| (name.to_string(), biome)));
        level.read_from = Some(Arc::clone(&game.registries));
    }
    let feet = game.player.position;
    let [x, y, z] = [feet.x, feet.y, feet.z].map(|c| c.floor() as i32);
    let biome = game.chunk_store.biome_id(x, y, z);
    let Some(Some(sounds)) = level.biome_sounds.get(biome as usize) else {
        return;
    };
    let tags = &level.biome_tags;
    let tagged = |tag: &str| tags.get(tag).is_some_and(|biomes| biomes.contains(&biome));
    let wet = tagged("minecraft:plays_underwater_music");
    let chunks = &game.chunk_store;
    let blocks = &game.block_registry;
    let closes = |[x, y, z]: [i32; 3]| {
        let state = chunks.get_block_state(x, y, z);
        let block = blocks.block_state_data(state);
        !state.is_air()
            && block.fluid().kind == FluidKind::Empty
            && (block.has_collision() || block.light_props().dampening >= 15)
    };
    let scene = music_choice::is_on().then(|| Scene {
        biome_name: registry
            .and_then(|registry| registry.map.get_index(biome as usize))
            .map_or("", |(name, _)| name.path()),
        biome_tag: &tagged,
        closes: &closes,
        feet: [x, y, z],
        surface: chunks.heightmap_y(HeightmapKind::WorldSurface, x, z),
        has_sky: level.has_sky,
        fixed_time: game.environment.fixed_time.is_some(),
        day_time: game.sky_state.world_day_time,
        spectator: crate::player::is_spectator(game.player.game_mode),
        record: level.jukeboxes.any_plays(),
    });
    let surroundings = Surroundings {
        biome,
        sounds: Some(sounds),
        eyes: game.player.eye_pos(),
        dimension: &game.dimension,
        under_water: wet && game.player.eyes_in_water,
        creative: crate::player::is_creative(game.player.game_mode),
        light: &|[x, y, z]| {
            (
                chunks.get_sky_light(x, y, z),
                chunks.get_block_light(x, y, z),
            )
        },
        scene: scene.as_ref(),
    };
    level.biome_audio.tick(audio, &surroundings);
}

/// The jukebox level events, 1010 to start the record `item` and 1011 to stop.
pub fn jukebox_event(audio: &AudioEngine, game: &mut GameState, pos: BlockPos, item: Option<u32>) {
    let jukeboxes = &mut game.modded_level.jukeboxes;
    let Some(item) = item else {
        jukeboxes.stop(audio, pos);
        return;
    };
    let protocol = game.block_registry.protocol();
    if let Some(key) = jukeboxes.play(audio, pos, protocol, item) {
        // `Gui.setNowPlaying`.
        // TODO: its colour, which cycles.
        let name = crate::lang::translate(&key).unwrap_or(&key);
        let text = crate::lang::translate("record.nowPlaying")
            .unwrap_or("Now Playing: %s")
            .replace("%s", name);
        game.action_bar = Some((vec![TextSpan::new(text, [1.0; 4])], game.tick_count));
    }
}
