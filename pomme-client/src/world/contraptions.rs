//! Blocks that move together (`AbstractContraptionEntity`): Create's
//! windmills, pistons and lifts. Such an entity's spawn message holds all its
//! blocks. What it hangs on turns it, a block entity that says how far.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::OnceLock;

use glam::{DVec3, IVec3, Mat4, Vec3};
use pomme_block::BlockState;
use pomme_registry::builtin::EntityKind;
use simdnbt::owned::{Nbt, NbtCompound, NbtList};

use super::block::model::BakedQuad;
use super::block::render_assets::{BlockRenderView, ModelSeed};
use super::kinetics;
use crate::entity::non_living::NonLivingStore;
use crate::position::BlockPos;
use crate::renderer::chunk::atlas::AtlasUVMap;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::pipelines::custom_geometry::CustomQuad;
use crate::world::block_entity::StoredBlockEntity;

/// How far one is drawn.
const VIEW_DISTANCE: f64 = 128.0;
const MOST_BLOCKS: usize = 1 << 15;

/// A block of one: where it is in there, its state and its block entity.
#[derive(Clone, Debug)]
struct Part {
    at: IVec3,
    state: NbtCompound,
    nbt: NbtCompound,
}

/// The blocks of one that are drawn.
struct Meshed {
    at: IVec3,
    state: BlockState,
    /// Which of the parts it is.
    part: usize,
    quads: Vec<(BakedQuad, [u8; 3])>,
}

#[derive(Debug)]
pub struct Contraption {
    parts: Vec<Part>,
    /// Where what moves it is from its own block.
    controller: Option<IVec3>,
    /// `OrientedContraptionEntity`, whose place is the middle of a block.
    // TODO: which way one turns, on a cart or a train.
    oriented: bool,
    mesh: OnceLock<Mesh>,
}

struct Mesh(Vec<Meshed>);

impl std::fmt::Debug for Mesh {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Mesh({})", self.0.len())
    }
}

/// `BlockPos.of`.
fn unpacked(at: i64) -> IVec3 {
    IVec3::new(
        (at >> 38) as i32,
        (at << 52 >> 52) as i32,
        (at << 26 >> 38) as i32,
    )
}

fn compounds(nbt: &NbtCompound, key: &str) -> Vec<NbtCompound> {
    match nbt.list(key) {
        Some(NbtList::Compound(all)) => all.clone(),
        _ => Vec::new(),
    }
}

impl Contraption {
    /// What the data at the end of an entity's spawn message holds, if that
    /// is blocks.
    pub fn read(data: &[u8]) -> Option<Self> {
        let Ok(Nbt::Some(nbt)) = simdnbt::owned::read(&mut Cursor::new(data)) else {
            return None;
        };
        Self::of(&nbt.as_compound())
    }

    /// `Contraption.readBlocksCompound`.
    fn of(nbt: &NbtCompound) -> Option<Self> {
        let blocks = nbt.compound("Contraption")?.compound("Blocks")?;
        let palette = compounds(blocks, "Palette");
        let parts = compounds(blocks, "BlockList").into_iter().take(MOST_BLOCKS);
        let parts = parts.filter_map(|block| {
            let state = usize::try_from(block.int("State")?).ok()?;
            let tag = block
                .compound("UpdateTag")
                .or_else(|| block.compound("Data"));
            Some(Part {
                at: unpacked(block.long("Pos")?),
                state: palette.get(state)?.clone(),
                nbt: tag.cloned().unwrap_or_default(),
            })
        });
        let controller = nbt
            .compound("ControllerRelative")
            .and_then(|at| Some(IVec3::new(at.int("X")?, at.int("Y")?, at.int("Z")?)));
        Some(Self {
            parts: parts.collect(),
            controller,
            oriented: nbt.string("InitialOrientation").is_some(),
            mesh: OnceLock::new(),
        })
    }

    /// Its blocks' faces, without those its own blocks hide.
    fn mesh(&self, view: BlockRenderView<'_>) -> &[Meshed] {
        let build = || {
            let table = view.block_state_table();
            let states: Vec<_> = self
                .parts
                .iter()
                .enumerate()
                .filter_map(|(i, part)| {
                    Some((
                        i,
                        part.at,
                        super::piston::state_from_nbt(table, &part.state)?,
                    ))
                })
                .collect();
            let solid: std::collections::HashSet<_> = states
                .iter()
                .filter(|(.., state)| view.occludes_neighbor(*state))
                .map(|(_, at, _)| *at)
                .collect();
            let meshed = states.iter().map(|&(part, at, state)| {
                let all = view
                    .model_quads(state, ModelSeed::First)
                    .unwrap_or_default();
                let tints = view.display_tints(state, &all);
                let hidden = |quad: &BakedQuad| {
                    let side = quad.cullface.map(|side| IVec3::from(side.offset()));
                    side.is_some_and(|side| solid.contains(&(at + side)))
                };
                let quads = all.into_iter().filter(|quad| !hidden(quad)).map(|quad| {
                    let tint = quad.tint_index.and_then(|index| tints.get(index as usize));
                    let [_, r, g, b] = tint.copied().unwrap_or(u32::MAX).to_be_bytes();
                    (quad.clone(), [r, g, b])
                });
                Meshed {
                    at,
                    state,
                    part,
                    quads: quads.collect(),
                }
            });
            Mesh(meshed.collect())
        };
        &self.mesh.get_or_init(build).0
    }

    /// How it is turned, about the middle of its first block.
    fn turn<'a>(
        &self,
        position: DVec3,
        block_at: &impl Fn(BlockPos) -> BlockState,
        entity_at: &impl Fn(BlockPos) -> Option<&'a StoredBlockEntity>,
        view: BlockRenderView<'_>,
        (time, partial): (i64, f32),
    ) -> Option<Mat4> {
        let at = position.floor().as_ivec3().saturating_add(self.controller?);
        let at = BlockPos::new(at.x, at.y, at.z);
        let entity = entity_at(at)?;
        entity.nbt.float("Angle")?;
        let block = view.block_state_table().block_state_data(block_at(at));
        let axis = kinetics::facing_axis(block.properties())?;
        let since = time.saturating_sub(*entity.since.get_or_init(|| time)) as f32 + partial;
        let angle = kinetics::bearing_angle(&entity.nbt, since);
        Some(kinetics::centred(Mat4::from_axis_angle(
            axis.as_vec3(),
            angle.to_radians(),
        )))
    }
}

/// Draws every contraption near `eye`, from `anchor`.
#[allow(clippy::too_many_arguments)]
pub fn push<'a>(
    quads: &mut Vec<CustomQuad>,
    all: &HashMap<i32, Contraption>,
    entities: &NonLivingStore,
    (view, atlas): (BlockRenderView<'_>, &AtlasUVMap),
    (eye, anchor): (DVec3, DVec3),
    block_at: impl Fn(BlockPos) -> BlockState,
    entity_at: impl Fn(BlockPos) -> Option<&'a StoredBlockEntity>,
    light_at: impl Fn([i32; 3]) -> LightLevels,
    now: (i64, f32),
) {
    for (id, contraption) in all {
        let entity = entities.get(*id);
        let Some(entity) = entity.filter(|entity| entity.kind == EntityKind::Interaction) else {
            continue;
        };
        let position = *entity.lerped_position(now.1);
        if position.distance_squared(eye) > VIEW_DISTANCE * VIEW_DISTANCE {
            continue;
        }
        let corner = match contraption.oriented {
            true => position - DVec3::new(0.5, 0.0, 0.5),
            false => position,
        };
        let turn = contraption.turn(position, &block_at, &entity_at, view, now);
        let place = Mat4::from_translation((corner - anchor).as_vec3()) * turn.unwrap_or_default();
        for block in contraption.mesh(view) {
            let place = place * Mat4::from_translation(block.at.as_vec3());
            let middle = place.transform_point3(Vec3::splat(0.5)).as_dvec3() + anchor;
            let middle = middle.floor().as_ivec3();
            let light = light_at(middle.to_array());
            quads.extend(block.quads.iter().map(|(quad, tint)| {
                kinetics::placed(quad, place, atlas.region(quad.texture), None, *tint, light)
            }));
            let data = view.block_state_table().block_state_data(block.state);
            if kinetics::is_machine(data.id()) {
                let at = BlockPos::new(block.at.x, block.at.y, block.at.z);
                let time = now.0 as f64 + f64::from(now.1);
                let nbt = &contraption.parts[block.part].nbt;
                let what = (data, at, nbt);
                kinetics::push(
                    quads,
                    view.assets(),
                    atlas,
                    what,
                    (time, 0.0),
                    (place, light),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    fn tag(of: Vec<(&str, NbtTag)>) -> NbtCompound {
        NbtCompound::from_values(of.into_iter().map(|(key, tag)| (key.into(), tag)).collect())
    }

    #[test]
    fn positions_are_unpacked() {
        let packed =
            |x: i64, y: i64, z: i64| (x & 0x3FF_FFFF) << 38 | (z & 0x3FF_FFFF) << 12 | y & 0xFFF;
        assert_eq!(unpacked(packed(3, -2, -700)), IVec3::new(3, -2, -700));
        assert_eq!(unpacked(packed(-1, 5, 0)), IVec3::new(-1, 5, 0));
    }

    #[test]
    fn its_blocks_come_from_the_palette() {
        let stone = tag(vec![("Name", NbtTag::String("minecraft:stone".into()))]);
        let block = |state| {
            tag(vec![
                ("Pos", NbtTag::Long(0)),
                ("State", NbtTag::Int(state)),
            ])
        };
        let list = [0, 7, -1].map(block).to_vec();
        let blocks = tag(vec![
            ("Palette", NbtTag::List(NbtList::Compound(vec![stone]))),
            ("BlockList", NbtTag::List(NbtList::Compound(list))),
        ]);
        let inner = tag(vec![("Blocks", NbtTag::Compound(blocks))]);
        let all = tag(vec![("Contraption", NbtTag::Compound(inner))]);
        let read = Contraption::of(&all).unwrap();
        assert_eq!(read.parts.len(), 1);
        assert!(read.controller.is_none() && !read.oriented);
        assert!(Contraption::of(&NbtCompound::new()).is_none());
        assert!(Contraption::read(&[10, 0]).is_none());
    }
}
