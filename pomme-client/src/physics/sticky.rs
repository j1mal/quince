//! Blocks that hold back whoever is in them (`Entity.makeStuckInBlock`):
//! cobwebs, berry bushes, powder snow, and mods' from `sticky_blocks` in
//! `modded/compat/<mod>.json` (docs/modded/blocks.md).

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::{DVec3, dvec3};
use serde::Deserialize;

use super::aabb::Aabb;
use super::block_shape::outline_shape;
use super::collision::CollisionWorld;
use crate::position::BlockPos;
use crate::world::block::BlockStateData;

/// How a mod's block holds.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sticky {
    /// What the next move is multiplied by.
    speed: [f64; 3],
    /// The states that hold, by property; all without.
    #[serde(default)]
    when: HashMap<String, Vec<String>>,
    /// Only holds one whose feet are in it.
    #[serde(default)]
    feet: bool,
    /// Only holds one that touches its outline.
    #[serde(default)]
    touch: bool,
}

static MODS: LazyLock<HashMap<String, Sticky>> = LazyLock::new(|| {
    let sections = crate::ui::pack_tooltips::sections::<HashMap<String, Sticky>>("sticky_blocks");
    sections.flatten().collect()
});

impl Sticky {
    fn holds(&self, block: &BlockStateData, pos: BlockPos, feet: BlockPos, body: &Aabb) -> bool {
        let states = |(property, values): (&String, &Vec<String>)| {
            let value = block.properties().get(property);
            value.is_some_and(|value| values.iter().any(|known| known == value))
        };
        let touches = || {
            let corner = dvec3(f64::from(pos.x), f64::from(pos.y), f64::from(pos.z));
            outline_shape(block)
                .iter()
                .any(|&[x0, y0, z0, x1, y1, z1]| {
                    let (from, to) = (dvec3(x0, y0, z0) + corner, dvec3(x1, y1, z1) + corner);
                    body.min.cmplt(to).all() && body.max.cmpgt(from).all()
                })
        };
        self.when.iter().all(states) && (!self.feet || pos == feet) && (!self.touch || touches())
    }
}

/// What the next move of a player or mount with `body`, standing at `feet`, is
/// multiplied by.
// TODO: weaving, with which a cobweb holds less.
pub fn speed(world: CollisionWorld<'_>, body: &Aabb, feet: DVec3) -> Option<DVec3> {
    speed_among(world, body, feet, &MODS)
}

fn speed_among(
    world: CollisionWorld<'_>,
    body: &Aabb,
    feet: DVec3,
    mods: &HashMap<String, Sticky>,
) -> Option<DVec3> {
    let feet = BlockPos::containing(feet);
    let inside = body.deflate(1.0e-7);
    let (from, to) = (
        BlockPos::containing(inside.min),
        BlockPos::containing(inside.max),
    );
    let mut speed = None;
    // The last block has the say, in `BlockPos.betweenClosed`'s order.
    for x in from.x..=to.x {
        for y in from.y..=to.y {
            for z in from.z..=to.z {
                let pos = BlockPos::new(x, y, z);
                let block = world.block_data(pos);
                let id = block.id();
                let held = match id {
                    "cobweb" => dvec3(0.25, f64::from(0.05_f32), 0.25),
                    "sweet_berry_bush" => dvec3(f64::from(0.8_f32), 0.75, f64::from(0.8_f32)),
                    "powder_snow" if pos == feet => {
                        dvec3(f64::from(0.9_f32), 1.5, f64::from(0.9_f32))
                    }
                    _ if id.contains(':') => match mods.get(id) {
                        Some(sticky) if sticky.holds(block, pos, feet, body) => {
                            DVec3::from(sticky.speed)
                        }
                        _ => continue,
                    },
                    _ => continue,
                };
                speed = Some(held);
            }
        }
    }
    speed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::BlockStateTable;
    use crate::world::chunk::ChunkStore;

    fn held(block: &str, feet: DVec3) -> Option<DVec3> {
        let table = BlockStateTable::native();
        let state = table.find_state(block, &[]);
        let chunks = ChunkStore::with_origin_chunk();
        chunks.set_block_state(8, 65, 8, state, table);
        let body = Aabb::from_center(feet, 0.3, 0.9);
        speed(CollisionWorld::new(&chunks, table), &body, feet)
    }

    #[test]
    fn a_cobweb_holds_whoever_is_in_it() {
        let web = Some(dvec3(0.25, f64::from(0.05_f32), 0.25));
        assert_eq!(held("cobweb", dvec3(8.5, 65.0, 8.5)), web);
        // By the head, and by one side.
        assert_eq!(held("cobweb", dvec3(8.5, 64.0, 8.5)), web);
        assert_eq!(held("cobweb", dvec3(7.8, 65.0, 8.5)), web);
        assert_eq!(held("cobweb", dvec3(7.7, 65.0, 8.5)), None);
        assert_eq!(held("cobweb", dvec3(8.5, 66.0, 8.5)), None);
        assert_eq!(held("stone", dvec3(8.5, 65.0, 8.5)), None);
    }

    #[test]
    fn powder_snow_holds_only_by_the_feet() {
        assert!(held("powder_snow", dvec3(8.5, 65.5, 8.5)).is_some());
        assert_eq!(held("powder_snow", dvec3(8.5, 64.0, 8.5)), None);
    }

    /// Each mod's part reads, and names its blocks in full.
    #[test]
    fn mods_blocks_are_well_formed() {
        let mut count = 0;
        for (name, json) in crate::compat::FILES {
            let mut file: serde_json::Value = serde_json::from_str(json).unwrap();
            let Some(part) = file.get_mut("sticky_blocks") else {
                continue;
            };
            let part: HashMap<String, Sticky> = serde_json::from_value(part.take()).unwrap();
            assert!(part.keys().all(|id| id.starts_with(&format!("{name}:"))));
            count += part.len();
        }
        assert!(count >= 20);
    }
}
