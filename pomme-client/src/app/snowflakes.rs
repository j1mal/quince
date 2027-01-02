//! The flakes that fly up from whoever wades through powder snow, from
//! 1.20.1's `PowderSnowBlock.entityInside`.

use glam::{DVec3, dvec3};

use crate::app::phases::in_game::GameState;
use crate::entity::living_entity_dimensions;
use crate::particle::ServerParticleKind;
use crate::physics::aabb::Aabb;
use crate::position::BlockPos;

/// The most blocks looked at for one, for a size a server made up.
const MOST_BLOCKS: usize = 256;

/// The blocks a body touches (`Entity.checkInsideBlocks`).
fn touched(body: &Aabb) -> impl Iterator<Item = [i32; 3]> {
    let low = (body.min + 1.0e-7).floor().as_ivec3();
    let high = (body.max - 1.0e-7).floor().as_ivec3();
    let blocks = (low.x..=high.x).flat_map(move |x| {
        (low.y..=high.y).flat_map(move |y| (low.z..=high.z).map(move |z| [x, y, z]))
    });
    blocks.take(MOST_BLOCKS)
}

pub fn tick(game: &mut GameState, camera_pos: DVec3) {
    if game.deterministic || pomme_modpack::active().is_none() {
        return;
    }
    let Some(flake) = ServerParticleKind::named("minecraft:snowflake") else {
        return;
    };
    let table = game.block_registry.block_state_table();
    let is_snow = |[x, y, z]: [i32; 3]| {
        let state = game.chunk_store.get_block_state(x, y, z);
        table.block_state_data(state).id() == "powder_snow"
    };
    let player = &game.player;
    let own = (!crate::player::is_spectator(player.game_mode)).then(|| {
        let (now, before) = (player.position.into(), player.prev_position.into());
        (now, before, player.bounding_box())
    });
    let others = game.entity_store.living.values().map(|entity| {
        let now = DVec3::from(entity.position);
        let body = living_entity_dimensions(entity).make_bounding_box(now);
        (now, entity.prev_position.into(), body)
    });
    let mut flakes = Vec::new();
    for (now, before, body) in own.into_iter().chain(others) {
        let (now, before): (DVec3, DVec3) = (now, before);
        let feet = BlockPos::containing(now);
        let moved = now.x != before.x || now.z != before.z;
        if !moved || !is_snow([feet.x, feet.y, feet.z]) {
            continue;
        }
        let snow = touched(&body).filter(|at| is_snow(*at));
        flakes.extend(
            snow.filter(|_| fastrand::bool())
                .map(|[_, y, _]| dvec3(now.x, f64::from(y) + 1.0, now.z)),
        );
    }
    let aside = || (fastrand::f64() * 2.0 - 1.0) / 12.0;
    for at in flakes {
        let velocity = dvec3(aside(), 0.05, aside());
        game.particle_store
            .add_server_particle(flake, false, at, velocity, camera_pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_touches_the_blocks_it_is_in() {
        let player = Aabb::from_center(dvec3(0.5, 64.0, 0.5), 0.3, 0.9);
        let blocks: Vec<_> = touched(&player).collect();
        assert_eq!(blocks, [[0, 64, 0], [0, 65, 0]]);
        let huge = Aabb::from_center(DVec3::ZERO, 1.0e9, 1.0e9);
        assert_eq!(touched(&huge).count(), MOST_BLOCKS);
    }
}
