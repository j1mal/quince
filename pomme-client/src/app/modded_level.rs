//! The client-side level ticks a mod's content needs that vanilla has no
//! packet for: what its blocks do to the player's touch, the sounds its
//! particles make, and what its biomes sound like.

use std::sync::Arc;

use glam::DVec3;

use crate::app::phases::in_game::GameState;
use crate::audio::biome::{BiomeAudio, BiomeSounds, Surroundings};
use crate::audio::jukebox::Jukeboxes;
use crate::audio::{AudioEngine, SoundRef};
use crate::entity::components::Position;
use crate::net::registry_holder::RegistryHolder;
use crate::position::BlockPos;
use crate::ui::text::TextSpan;
use crate::world::block::idle::Entities;
use crate::world::block::particles::on_touch;
use crate::world::level::LevelContext;

#[derive(Default)]
pub struct ModdedLevel {
    biome_audio: BiomeAudio,
    pub jukeboxes: Jukeboxes,
    /// Every biome's sounds by id, and the registries they were read from.
    biome_sounds: Vec<Option<BiomeSounds>>,
    read_from: Option<Arc<RegistryHolder>>,
    dimension: String,
    idle: Entities,
    /// The blocks the player is already inside of.
    touching: Vec<BlockPos>,
}

pub fn tick(audio: &mut AudioEngine, game: &mut GameState, camera_pos: DVec3) {
    tick_touch(game);
    tick_idle(game);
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
    let LevelContext {
        particles, sounds, ..
    } = level;
    game.particle_store.add_level_particles(particles);
    game.particle_store.add_sounds(sounds);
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
        let biomes = registry
            .into_iter()
            .flat_map(|registry| registry.map.values());
        level.biome_sounds = biomes.map(BiomeSounds::read).collect();
        level.read_from = Some(Arc::clone(&game.registries));
    }
    let feet = game.player.position;
    let [x, y, z] = [feet.x, feet.y, feet.z].map(|c| c.floor() as i32);
    let biome = game.chunk_store.biome_id(x, y, z);
    let Some(Some(sounds)) = level.biome_sounds.get(biome as usize) else {
        return;
    };
    // `BiomeTags.PLAYS_UNDERWATER_MUSIC` is the oceans and rivers.
    // TODO: read the tag, which the client doesn't keep for biomes.
    let wet = registry
        .and_then(|registry| registry.map.get_index(biome as usize))
        .is_some_and(|(name, _)| name.path().contains("ocean") || name.path().contains("river"));
    let chunks = &game.chunk_store;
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
