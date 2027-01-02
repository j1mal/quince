//! The particles a server sends with options: those of a block, and dust in a
//! colour. Only with a pack, whose export shows the dust. And the marks of
//! barriers and lights, which a client makes itself.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::DVec3;
use pomme_block::BlockState;
use pomme_protocol::codec::Reader;
use pomme_protocol::registries::{ClientRegistry, RegistryTable};
use pomme_registry::builtin::ItemKind;

use super::recorded::{self, Recording};
use super::{Particle, ParticleStore, ServerParticleKind, beyond_particle_range};
use crate::app::phases::in_game::GameState;
use crate::position::BlockPos;
use crate::world::block::BlockStateData;

/// How many may wait for the next tick.
const MAX_WAITING: usize = 4096;
/// How often a tick `ClientLevel.animateTick` looks at a block, near and far.
const LOOKS: usize = 667;

/// A particle of a block: where, how fast and what of.
pub type OfState = (DVec3, DVec3, ServerParticleKind);

const FALLING_DUST: &str = "minecraft:falling_dust ";

/// The recorded dusts, and how large each was asked for.
static DUSTS: LazyLock<Vec<(f32, &'static Recording)>> = LazyLock::new(|| {
    let size = |name: &str| {
        let options = name.strip_prefix("minecraft:dust ")?;
        options.rsplit(' ').next()?.parse::<f32>().ok()
    };
    recorded::all()
        .filter_map(|recording| Some((size(recording.name())?, recording)))
        .collect()
});

/// The recorded dust of blocks that fall, by [`state_key`].
static FALLING: LazyLock<HashMap<String, &'static Recording>> = LazyLock::new(|| {
    recorded::all()
        .filter_map(|recording| {
            let (block, properties) = split_state(recording.name().strip_prefix(FALLING_DUST)?);
            Some((state_key(block, properties), recording))
        })
        .collect()
});

/// A state as commands write it, in its block and its properties.
fn split_state(state: &str) -> (&str, impl Iterator<Item = (&str, &str)>) {
    let (block, properties) = state.split_once('[').unwrap_or((state, ""));
    let properties = properties.trim_end_matches(']').split(',');
    (block, properties.filter_map(|pair| pair.split_once('=')))
}

/// The same for a state whatever order its properties come in.
fn state_key<'a>(block: &str, properties: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let mut properties: Vec<_> = properties.collect();
    properties.sort_unstable();
    let mut key = block.strip_prefix("minecraft:").unwrap_or(block).to_owned();
    for (name, value) in properties {
        key.extend([" ", name, "=", value]);
    }
    key
}

/// The dust of `state`, and whether it has its own colours.
// TODO: 1.20.1 colours the others by the block's map colour, which we don't
// have: without a biome's tint they are white.
fn falling_dust(state: &BlockStateData) -> Option<(&'static Recording, bool)> {
    let own = FALLING.get(&state_key(state.id(), state.properties().entries()));
    own.map(|own| (*own, true))
        .or_else(|| Some((FALLING.get("sand")?, false)))
}

/// The particle of a native registry `id`, its options being next in `r`.
pub fn read(id: u32, r: &mut Reader) -> Option<ServerParticleKind> {
    pomme_modpack::active()?;
    match RegistryTable::native().name_of(ClientRegistry::ParticleType, id)? {
        name @ ("block" | "falling_dust" | "block_marker") => {
            let state = BlockState::try_from(r.varint().ok()?).ok()?;
            Some(match name {
                "block" => ServerParticleKind::Crumb(state),
                "falling_dust" => ServerParticleKind::FallingDust(state),
                _ => ServerParticleKind::Marker(state),
            })
        }
        "dust" => {
            let color = crate::renderer::chunk::mesher::int_to_rgb(r.i32().ok()?);
            let size = r.f32().ok().filter(|size| size.is_finite())?;
            let off = |dust: &&(f32, &Recording)| (dust.0 - size).abs();
            let dust = DUSTS.iter().min_by(|a, b| off(a).total_cmp(&off(b)))?;
            Some(ServerParticleKind::Colored(dust.1, color))
        }
        _ => None,
    }
}

impl ParticleStore {
    /// Keeps one until [`tick`], which knows what its block looks like.
    pub(super) fn add_of_state(&mut self, particle: OfState) {
        if self.of_states.len() < MAX_WAITING {
            self.of_states.push(particle);
        }
    }
}

pub fn tick(game: &mut GameState, camera_pos: DVec3) {
    mark_unseen(game);
    for (pos, velocity, kind) in std::mem::take(&mut game.particle_store.of_states) {
        let store = &mut game.particle_store;
        let registry = game.block_registry.render_view();
        let at = BlockPos::containing(pos);
        let near = !beyond_particle_range(camera_pos, pos);
        match kind {
            ServerParticleKind::Crumb(state) if near => {
                let (chunks, climate) = (&game.chunk_store, &game.biome_climate);
                let looks = store.terrain_appearance(at, state, registry, chunks, climate);
                if let Some((region, color)) = looks {
                    store.push(Particle::terrain(pos, velocity, region, color));
                }
            }
            ServerParticleKind::FallingDust(state) if near => {
                let data = registry.block_state_table().block_state_data(state);
                let Some((dust, own)) = falling_dust(data).filter(|_| !data.is_invisible()) else {
                    continue;
                };
                let (chunks, climate) = (&game.chunk_store, &game.biome_climate);
                let color = (!own).then(|| store.state_tint(at, state, registry, chunks, climate));
                store.add_recorded(dust, color, pos, velocity);
            }
            ServerParticleKind::Marker(state) => {
                // Block pictures are by block, but each level of light has its
                // own.
                let data = registry.block_state_table().block_state_data(state);
                let level = (data.id() == "light").then(|| data.properties().get("level"));
                let light = level
                    .flatten()
                    .and_then(|level| store.item_region(&format!("item/light_{level:0>2}")));
                if let Some(region) = light.or_else(|| store.block_picture(state, registry)) {
                    store.push(Particle::marker(pos, &region));
                }
            }
            _ => {}
        }
    }
}

/// `ClientLevel.animateTick`'s marks on the barriers or lights around a
/// creative player who holds one.
fn mark_unseen(game: &mut GameState) {
    let held = match game.held_kinds[0] {
        Some(ItemKind::Barrier) => "barrier",
        Some(ItemKind::Light) => "light",
        _ => return,
    };
    if game.deterministic || !crate::player::is_creative(game.player.game_mode) {
        return;
    }
    let player = BlockPos::containing(*game.player.position);
    let table = game.block_registry.block_state_table();
    for reach in [16, 32]
        .into_iter()
        .flat_map(|reach| std::iter::repeat_n(reach, LOOKS))
    {
        let off = || fastrand::i32(0..reach) - fastrand::i32(0..reach);
        let at = BlockPos::new(player.x + off(), player.y + off(), player.z + off());
        let state = game.chunk_store.get_block_state(at.x, at.y, at.z);
        if table.block_state_data(state).id() == held {
            let mark = (at.center(), DVec3::ZERO, ServerParticleKind::Marker(state));
            game.particle_store.add_of_state(mark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_is_found_in_any_order() {
        let (block, properties) = split_state("minecraft:anvil[facing=north,a=1]");
        let table = [("a", "1"), ("facing", "north")];
        assert_eq!(
            state_key(block, properties),
            state_key("anvil", table.into_iter())
        );
        let (block, properties) = split_state("mod:sand");
        assert_eq!(state_key(block, properties), "mod:sand");
    }
}
