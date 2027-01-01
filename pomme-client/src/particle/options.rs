//! The particles a server sends with options: the crumbs of a block, and dust
//! in a colour. Only with a pack, whose export shows the dust.

use std::sync::LazyLock;

use glam::DVec3;
use pomme_block::BlockState;
use pomme_protocol::codec::Reader;
use pomme_protocol::registries::{ClientRegistry, RegistryTable};

use super::recorded::{self, Recording};
use super::{Particle, ParticleStore, ServerParticleKind, beyond_particle_range};
use crate::app::phases::in_game::GameState;

/// How many crumbs may wait for the next tick.
const MAX_CRUMBS: usize = 4096;

/// A crumb of a block: where, how fast and of what.
pub type Crumb = (DVec3, DVec3, BlockState);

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

/// The particle of a native registry `id`, its options being next in `r`.
pub fn read(id: u32, r: &mut Reader) -> Option<ServerParticleKind> {
    pomme_modpack::active()?;
    match RegistryTable::native().name_of(ClientRegistry::ParticleType, id)? {
        "block" => {
            let state = r.varint().ok()?;
            Some(ServerParticleKind::Crumb(BlockState::try_from(state).ok()?))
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
    /// Keeps a crumb until [`tick`], which knows what its block looks like.
    pub(super) fn add_crumb(&mut self, crumb: Crumb) {
        if self.crumbs.len() < MAX_CRUMBS {
            self.crumbs.push(crumb);
        }
    }
}

pub fn tick(game: &mut GameState, camera_pos: DVec3) {
    for (pos, velocity, state) in std::mem::take(&mut game.particle_store.crumbs) {
        if beyond_particle_range(camera_pos, pos) {
            continue;
        }
        let store = &mut game.particle_store;
        let looks = store.terrain_appearance(
            crate::position::BlockPos::containing(pos),
            state,
            game.block_registry.render_view(),
            &game.chunk_store,
            &game.biome_climate,
        );
        if let Some((region, color)) = looks {
            store.push(Particle::terrain(pos, velocity, region, color));
        }
    }
}
