//! Skulls with candles on them, as Amendments keeps them: the skull and the
//! candle are in the block entity. `candle_skulls` in
//! `modded/compat/<mod>.json` says which blocks and how the wax looks.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::{Mat4, Vec3};
use pomme_block::BlockState;
use pomme_registry::builtin::BlockEntityKind;
use simdnbt::owned::NbtCompound;

use super::block::model::{BakedQuad, TextureId, nearest_cardinal_direction};
use super::block::render_assets::Tint;
use super::block::{BlockStateData, BlockStateTable};
use super::block_entity::SkullBlock;
use super::shown_items::y_rot;

#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CandleSkulls {
    entity: String,
    blocks: Vec<String>,
    /// The texture over the skull by candle.
    wax: HashMap<String, String>,
}

static TABLE: LazyLock<CandleSkulls> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        candle_skulls: Option<CandleSkulls>,
    }
    if pomme_modpack::active().is_none() && !cfg!(test) {
        return CandleSkulls::default();
    }
    let mut files = crate::compat::FILES.iter();
    files
        .find_map(|(_, json)| serde_json::from_str::<File>(json).ok()?.candle_skulls)
        .unwrap_or_default()
});

pub fn is_candle_skull(block: &str) -> bool {
    TABLE.blocks.iter().any(|own| own == block)
}

/// The wax's images, for the blocks atlas.
pub fn atlas_sprites<'a>() -> impl Iterator<Item = &'a str> {
    TABLE.wax.values().map(|texture| -> &'a str { texture })
}

/// A skull's for the entity of such a block, else `kind`, and the tag that
/// says whose head it is.
pub fn skull_in(kind: BlockEntityKind, nbt: &NbtCompound) -> (BlockEntityKind, &NbtCompound) {
    if TABLE.entity.is_empty() || kind.to_str() != TABLE.entity {
        return (kind, nbt);
    }
    (BlockEntityKind::Skull, nbt.compound("Skull").unwrap_or(nbt))
}

fn rotation(block: &BlockStateData) -> f32 {
    let steps = block.properties().get("rotation");
    steps.and_then(|steps| steps.parse().ok()).unwrap_or(0.0)
}

/// `SkullWithWaxTileRenderer.render`: where the skull `inner` goes, and where
/// what is on it.
fn poses(block: &BlockStateData, inner: Option<&BlockStateData>) -> [Mat4; 2] {
    let Some(inner) = inner else {
        return [Mat4::IDENTITY; 2];
    };
    let half = Mat4::from_translation(Vec3::splat(0.5));
    if let Some(facing) = block.properties().get("facing") {
        let lowered = Mat4::from_translation(Vec3::new(0.0, -0.25, 0.0));
        let turned = lowered
            * half
            * Mat4::from_rotation_y((180.0 - y_rot(Some(facing))).to_radians())
            * Mat4::from_translation(Vec3::new(-0.5, -0.25, -0.25));
        return [lowered, turned];
    }
    let steps = rotation(block) - rotation(inner);
    let turned = half * Mat4::from_rotation_y((-22.5 * steps).to_radians()) * half.inverse();
    [turned; 2]
}

fn inner(blocks: BlockStateTable, nbt: &NbtCompound) -> Option<BlockState> {
    super::piston::state_from_nbt(blocks, nbt.compound("SkullState")?)
}

/// The skull in `block`, and where it goes.
pub fn skull(
    blocks: BlockStateTable,
    block: &BlockStateData,
    nbt: &NbtCompound,
) -> Option<(SkullBlock, Mat4)> {
    if !is_candle_skull(block.id()) {
        return None;
    }
    let inner = blocks.block_state_data(inner(blocks, nbt)?);
    let skull = SkullBlock::of(inner.id(), inner.properties())?;
    let [pose, _] = poses(block, Some(inner));
    Some((skull, pose * skull.transformation()))
}

/// The candle of `block` and the wax under it: `CandleSkullBlockTileRenderer`.
pub fn candle(
    blocks: BlockStateTable,
    block: &BlockStateData,
    nbt: &NbtCompound,
) -> Option<(BlockState, Mat4, Vec<BakedQuad>)> {
    const WAX_SIZE: f32 = 1.077;
    let inner = inner(blocks, nbt).map(|inner| blocks.block_state_data(inner));
    let candle = super::piston::state_from_nbt(blocks, nbt.compound("Candle")?)?;
    if candle == BlockState::AIR || is_candle_skull(blocks.block_state_data(candle).id()) {
        return None;
    }
    let candle = like(blocks, candle, block);
    let [_, pose] = poses(block, inner);
    let yaw = match block.properties().get("facing") {
        Some(facing) => y_rot(Some(facing)),
        None => -22.5 * rotation(block),
    };
    let on_skull = pose
        * Mat4::from_translation(Vec3::new(0.5, 0.25, 0.5))
        * Mat4::from_scale(Vec3::new(-WAX_SIZE, -WAX_SIZE, WAX_SIZE))
        * Mat4::from_translation(Vec3::new(0.0, 0.25, 0.0))
        * Mat4::from_rotation_y((-yaw).to_radians());
    let texture = TABLE.wax.get(blocks.block_state_data(candle).id());
    let wax = texture.map(|texture| wax(TextureId::intern(texture), on_skull));
    let raised = pose * Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
    Some((candle, raised, wax.unwrap_or_default()))
}

/// A candle like the ones on `block`, for what they give off.
pub fn plain_candle(blocks: BlockStateTable, block: &BlockStateData) -> Option<BlockState> {
    Some(like(blocks, blocks.first_state_of("candle")?, block))
}

/// `candle` as many and as lit as `block` has them.
fn like(blocks: BlockStateTable, candle: BlockState, block: &BlockStateData) -> BlockState {
    ["candles", "lit"].into_iter().fold(candle, |candle, name| {
        let value = block.properties().get(name);
        value
            .and_then(|value| blocks.with_property(candle, name, value))
            .unwrap_or(candle)
    })
}

/// Where a candle's flames go on `block`: `getParticleOffsets`, which leaves a
/// standing one's rotation out.
pub fn flames(block: &BlockStateData) -> Mat4 {
    let pose = match block.properties().get("facing") {
        Some(_) => poses(block, Some(block))[1],
        None => Mat4::IDENTITY,
    };
    pose * Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0))
}

/// `SkullCandleOverlayModel`.
fn wax(texture: TextureId, pose: Mat4) -> Vec<BakedQuad> {
    let head = super::bell::cube(
        [32.0, 16.0],
        [0.0; 2],
        Vec3::new(-4.0, -8.0, -4.0),
        [8.0; 3],
    );
    let quads = head.into_iter().map(|face| BakedQuad {
        positions: face
            .corners
            .map(|(at, _)| pose.transform_point3(at / 16.0).into()),
        uvs: face.corners.map(|(_, uv)| uv),
        texture,
        cullface: None,
        tint: Tint::None,
        tint_index: None,
        shade_light: 1.0,
        shade_face: nearest_cardinal_direction(pose.transform_vector3(face.normal)),
        emission: 0,
        ambient_occlusion: true,
    });
    quads.collect()
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    fn state(name: &str, properties: &[(&str, &str)]) -> NbtTag {
        let mut nbt = NbtCompound::new();
        nbt.insert("Name", NbtTag::String(name.into()));
        let properties = properties
            .iter()
            .map(|&(name, value)| (name.into(), NbtTag::String(value.into())));
        nbt.insert(
            "Properties",
            NbtTag::Compound(NbtCompound::from_values(properties.collect())),
        );
        NbtTag::Compound(nbt)
    }

    #[test]
    fn the_wax_lies_around_the_skull() {
        let blocks = BlockStateTable::native();
        // Any block with the property does for one without a mod pack.
        let block = blocks.first_state_of("skeleton_skull").unwrap();
        let block = blocks.with_property(block, "rotation", "4").unwrap();
        let mut nbt = NbtCompound::new();
        assert!(candle(blocks, blocks.block_state_data(block), &nbt).is_none());
        nbt.insert(
            "SkullState",
            state("minecraft:creeper_head", &[("rotation", "4")]),
        );
        nbt.insert("Candle", state("minecraft:red_candle", &[("candles", "1")]));
        let (shown, at, wax) = candle(blocks, blocks.block_state_data(block), &nbt).unwrap();
        assert_eq!(blocks.block_state_data(shown).id(), "red_candle");
        assert_eq!(at.transform_point3(Vec3::ZERO), Vec3::new(0.0, 0.5, 0.0));
        let corners = || wax.iter().flat_map(|quad| quad.positions);
        let high = corners().map(|at| at[1]).fold(f32::MIN, f32::max);
        let low = corners().map(|at| at[1]).fold(f32::MAX, f32::min);
        assert!((high - 0.51925).abs() < 1e-4 && (low + 0.01925).abs() < 1e-4);
    }

    #[test]
    fn a_wall_skull_hangs_lower_than_its_own_block() {
        let blocks = BlockStateTable::native();
        let wall = blocks.first_state_of("skeleton_wall_skull").unwrap();
        let wall = blocks.block_state_data(wall);
        assert_eq!(wall.properties().get("facing"), Some("north"));
        let [skull, candle] = poses(wall, Some(wall));
        assert_eq!(skull.transform_point3(Vec3::ZERO).y, -0.25);
        // On top of the skull, which is against the south side.
        let at = candle.transform_point3(Vec3::new(0.5, 0.5, 0.5));
        assert!((at - Vec3::new(0.5, 0.5, 0.75)).length() < 1e-5, "{at}");
        let flame = flames(wall).transform_point3(Vec3::new(0.5, 0.5, 0.5));
        assert!(
            (flame - Vec3::new(0.5, 1.0, 0.75)).length() < 1e-5,
            "{flame}"
        );
    }

    #[test]
    fn the_table_reads() {
        assert!(is_candle_skull("amendments:skull_candle_wall"));
        assert_eq!(TABLE.wax.len(), 17);
    }
}
