//! Blocks of mods that show other blocks inside them: a carpet over stairs,
//! a lantern on a wall, flowers in a box. The block entity says which:
//! `mimics` in `modded/compat/<mod>.json` says where in it, and where they
//! go.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::{Mat4, Vec3};
use pomme_block::BlockState;
use simdnbt::owned::NbtCompound;

use super::block::BlockStateTable;
use super::block::model::{BakedQuad, TextureId};
use super::shown_items::y_rot;
use crate::compat::FILES;
use crate::position::BlockPos;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Mimic {
    #[serde(default)]
    shows: Vec<Part>,
    /// Colours the block's own model.
    paint: Option<Paint>,
    /// Items shown by a model of their own rather than as their block, and
    /// where its centre goes.
    #[serde(default)]
    models: HashMap<String, String>,
    #[serde(default)]
    model_at: [f32; 3],
    /// What it shows is out of the middle only while it hangs on a wall.
    #[serde(default)]
    at_wall: bool,
    #[serde(default)]
    boards: Vec<Board>,
    form: Option<Form>,
}

/// Blocks drawn by rules of their own.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Form {
    /// [`super::book_piles`].
    Books,
    /// [`super::candle_skulls`].
    CandleSkull,
    /// The model of a head's item, turned as `SkullBlockRenderer` does.
    Head(String),
}

/// One of a sign post's arrows: `Active`, `Yaw`, `Left` and `WoodType` in the
/// compound under `key`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Board {
    key: String,
    /// How far it is raised, in sixteenths.
    up: f32,
    /// The folder of its models: `<name>` for the game's wood, else
    /// `<mod>/<name>`, each file's name after `prefix`.
    folder: String,
    prefix: String,
}

/// One block shown, named by one of the first three.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    /// The key of a block state.
    key: Option<String>,
    /// The slot of an item, shown as its block.
    slot: Option<i8>,
    /// Always this block, with the properties it shares with the one it is
    /// in, and these.
    block: Option<String>,
    #[serde(default)]
    with: HashMap<String, String>,
    /// Only while the block it is in has these.
    #[serde(default)]
    when: HashMap<String, String>,
    /// Where its centre goes from the block's, in sixteenths, for one that
    /// faces north, and how large it is. Without it, it fills the block. A
    /// `block` isn't turned: its properties do that.
    at: Option<[f32; 3]>,
    #[serde(default = "full_size")]
    size: f32,
}

fn full_size() -> f32 {
    1.0
}

/// A texture of the block's own model that gives way to that of the block
/// state under a key.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Paint {
    texture: String,
    key: String,
}

#[derive(Debug)]
pub struct LooseModel {
    pub id: String,
    pub pose: Mat4,
    /// Whether its sides are darker than its top.
    pub shaded: bool,
}

/// What to draw for one block, beside its own model.
#[derive(Default)]
pub struct Shown {
    /// Each with its place in the block, unless it fills it.
    pub blocks: Vec<(BlockState, Option<Mat4>)>,
    /// Models no block has, by [`loose_models`]' names.
    pub models: Vec<LooseModel>,
    pub quads: Vec<BakedQuad>,
    /// A texture of its own, and the block whose texture replaces it.
    pub paint: Option<(TextureId, BlockState)>,
}

static MIMICS: LazyLock<HashMap<String, Mimic>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        mimics: HashMap<String, Mimic>,
    }
    if pomme_modpack::active().is_none() && !cfg!(test) {
        return HashMap::new();
    }
    let files = FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok());
    files.flat_map(|file| file.mimics).collect()
});

pub fn any() -> bool {
    !MIMICS.is_empty()
}

pub fn is_mimic(block: &str) -> bool {
    MIMICS.contains_key(block)
}

/// The models that some block shows and no block has.
pub fn loose_models(files: impl Iterator<Item = String>) -> Vec<String> {
    let folders: Vec<_> = MIMICS
        .values()
        .flat_map(|mimic| &mimic.boards)
        .map(|board| (board.folder.as_str(), format!("/{}", board.prefix)))
        .collect();
    let boards = files.filter(|file| {
        folders
            .iter()
            .any(|(folder, prefix)| file.starts_with(folder) && file.contains(prefix))
    });
    let mut models: Vec<_> = MIMICS
        .values()
        .flat_map(|mimic| {
            let head = match &mimic.form {
                Some(Form::Head(model)) => Some(model),
                _ => None,
            };
            mimic.models.values().chain(head).cloned()
        })
        .chain(boards)
        .chain(super::book_piles::models().filter(|_| any()))
        .collect();
    models.sort();
    models.dedup();
    models
}

/// `SignPostBlockTileRenderer.renderSign`, beside a fence.
fn board(board: &Board, nbt: &NbtCompound) -> Option<LooseModel> {
    const OUT: Vec3 = Vec3::new(0.0, 0.0, -0.3125);
    let nbt = nbt.compound(&board.key)?;
    let flag = |key| nbt.byte(key).is_some_and(|on| on != 0);
    if !flag("Active") {
        return None;
    }
    let wood = nbt.string("WoodType")?.to_str();
    let (space, name) = wood.split_once(':').unwrap_or(("minecraft", &wood));
    let space = match space {
        "minecraft" => String::new(),
        space => format!("{space}/"),
    };
    let id = format!("{}/{space}{}{name}", board.folder, board.prefix);
    let yaw = nbt
        .float("Yaw")
        .filter(|yaw| yaw.is_finite())
        .unwrap_or(0.0);
    let side = if flag("Left") {
        Mat4::IDENTITY
    } else {
        Mat4::from_rotation_y(std::f32::consts::PI) * Mat4::from_translation(OUT)
    };
    let pose = Mat4::from_translation(Vec3::new(0.5, 0.5 + board.up / 16.0, 0.5))
        * Mat4::from_rotation_y((yaw - 90.0).to_radians())
        * side
        * Mat4::from_translation(Vec3::new(-0.5, -0.5, -0.25));
    Some(LooseModel {
        id,
        pose,
        shaded: true,
    })
}

/// What the block `state` shows, `nbt` being its block entity's.
pub fn shown(
    blocks: BlockStateTable,
    state: BlockState,
    pos: BlockPos,
    nbt: &NbtCompound,
) -> Option<Shown> {
    let data = blocks.block_state_data(state);
    let mimic = MIMICS.get(data.id())?;
    let state_at = |key: &str| {
        let shown = super::piston::state_from_nbt(blocks, nbt.compound(key)?)?;
        (shown != BlockState::AIR).then_some(shown)
    };
    let yaw: f32 = match data.properties().get("facing") {
        Some("east") => 90.0,
        Some("south") => 180.0,
        Some("west") => 270.0,
        _ => 0.0,
    };
    let mut result = Shown {
        paint: mimic
            .paint
            .as_ref()
            .and_then(|paint| Some((TextureId::intern(&paint.texture), state_at(&paint.key)?))),
        models: mimic
            .boards
            .iter()
            .filter_map(|side| board(side, nbt))
            .collect(),
        ..Shown::default()
    };
    match &mimic.form {
        Some(Form::Books) => {
            let books = data.properties().get("books");
            let books = books.and_then(|books| books.parse().ok()).unwrap_or(1);
            let facing = data.properties().get("facing");
            let yaw = facing.map(|facing| (180.0 - y_rot(Some(facing))).to_radians());
            result.models = super::book_piles::shown(nbt, pos, books, yaw);
        }
        Some(Form::CandleSkull) => {
            if let Some((candle, at, wax)) = super::candle_skulls::candle(blocks, data, nbt) {
                result.blocks.push((candle, Some(at)));
                result.quads = wax;
            }
        }
        Some(Form::Head(model)) => {
            let steps = data.properties().get("rotation");
            let steps: f32 = steps.and_then(|steps| steps.parse().ok()).unwrap_or(0.0);
            result.models.push(LooseModel {
                id: model.clone(),
                pose: head_pose(steps),
                shaded: true,
            });
        }
        None => {}
    }
    let middle = mimic.at_wall && data.properties().get("face") != Some("wall");
    // The block's centre moved and turned, for one that faces north.
    let pose = |[x, y, z]: [f32; 3], size: f32, turned: bool| {
        let z = if middle { 0.0 } else { z };
        let yaw = if turned { -yaw.to_radians() } else { 0.0 };
        Mat4::from_translation(Vec3::splat(0.5))
            * Mat4::from_rotation_y(yaw)
            * Mat4::from_translation(Vec3::new(x, y, z) / 16.0)
            * Mat4::from_scale(Vec3::splat(size))
            * Mat4::from_translation(Vec3::splat(-0.5))
    };
    let own = data.properties();
    for part in &mimic.shows {
        let mut when = part.when.iter();
        if !when.all(|(name, value)| own.get(name) == Some(value)) {
            continue;
        }
        let shown = if let Some(key) = &part.key {
            state_at(key)
        } else if let Some(slot) = part.slot {
            let Some(item) = item_in(nbt, slot) else {
                continue;
            };
            if let Some(model) = mimic.models.get(&item) {
                let [x, y, z] = mimic.model_at;
                let [across, ..] = part.at.unwrap_or_default();
                let pose = pose([across + x, y, z], 1.0, true);
                result.models.push(LooseModel {
                    id: model.clone(),
                    pose,
                    shaded: false,
                });
                continue;
            }
            let with = |shown, (name, value): (&String, &String)| {
                blocks.with_property(shown, name, value).unwrap_or(shown)
            };
            block_named(blocks, &item).map(|shown| part.with.iter().fold(shown, with))
        } else {
            part.block
                .as_deref()
                .and_then(|name| block_named(blocks, name))
                .map(|shown| {
                    let with = part.with.iter().map(|(name, value)| (&**name, &**value));
                    own.entries()
                        .chain(with)
                        .fold(shown, |shown, (name, value)| {
                            blocks.with_property(shown, name, value).unwrap_or(shown)
                        })
                })
        };
        let Some(shown) = shown else {
            continue;
        };
        let Some(at) = part.at else {
            result.blocks.push((shown, None));
            continue;
        };
        let raised = [at[0], at[1] + 16.0 * part.size, at[2]];
        let at = pose(at, part.size, part.block.is_none());
        let half = |half| blocks.with_property(shown, "half", half);
        // A plant two blocks high shows both.
        if let (Some(lower), Some(upper)) = (half("lower"), half("upper")) {
            result.blocks.push((lower, Some(at)));
            result
                .blocks
                .push((upper, Some(pose(raised, part.size, true))));
        } else {
            result.blocks.push((shown, Some(at)));
        }
    }
    Some(result)
}

/// A standing head's, of the `steps` out of 16 it is turned by. Its item's
/// model is that of one turned by eight.
fn head_pose(steps: f32) -> Mat4 {
    let middle = Vec3::new(0.5, 0.0, 0.5);
    Mat4::from_translation(middle)
        * Mat4::from_rotation_y((180.0 - 22.5 * steps).to_radians())
        * Mat4::from_translation(-middle)
}

fn block_named(blocks: BlockStateTable, name: &str) -> Option<BlockState> {
    blocks.first_state_of(name.strip_prefix("minecraft:").unwrap_or(name))
}

/// The item in `slot` of a container's `Items`.
pub(super) fn item_in(nbt: &NbtCompound, slot: i8) -> Option<String> {
    let items = nbt.list("Items")?.compounds()?;
    let item = items.iter().find(|item| item.byte("Slot") == Some(slot))?;
    Some(item.string("id")?.to_str().into_owned())
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::{NbtList, NbtTag};

    use super::*;

    #[test]
    fn a_plants_box_holds_its_items() {
        let mut item = NbtCompound::new();
        item.insert("Slot", NbtTag::Byte(1));
        item.insert("id", NbtTag::String("minecraft:peony".into()));
        let mut nbt = NbtCompound::new();
        nbt.insert("Items", NbtTag::List(NbtList::Compound(vec![item])));
        assert_eq!(item_in(&nbt, 1).as_deref(), Some("minecraft:peony"));
        assert_eq!(item_in(&nbt, 0), None);
    }

    #[test]
    fn the_table_reads() {
        assert!(is_mimic("amendments:carpet_stairs"));
        assert!(!is_mimic("stone"));
        // Each part says one thing to show.
        for part in MIMICS.values().flat_map(|mimic| &mimic.shows) {
            let named = [
                part.key.is_some(),
                part.slot.is_some(),
                part.block.is_some(),
            ];
            assert_eq!(named.iter().filter(|named| **named).count(), 1);
        }
    }

    #[test]
    fn a_sign_posts_arrow_lies_against_the_post() {
        let mut sign = NbtCompound::new();
        sign.insert("Active", NbtTag::Byte(1));
        sign.insert("Yaw", NbtTag::Float(90.0));
        sign.insert("WoodType", NbtTag::String("aether:skyroot".into()));
        let mut nbt = NbtCompound::new();
        nbt.insert("SignUp", NbtTag::Compound(sign));
        let up = Board {
            key: "SignUp".into(),
            up: 8.0,
            folder: "s:signs".into(),
            prefix: "sign_".into(),
        };
        let LooseModel { id, pose, .. } = board(&up, &nbt).unwrap();
        assert_eq!(id, "s:signs/aether/sign_skyroot");
        // The model's board is 6 to 7 sixteenths deep, the post 6 to 10 wide.
        let at = pose.transform_point3(Vec3::new(0.0, 2.0, 7.0) / 16.0) * 16.0;
        assert!((at - Vec3::new(16.0, 10.0, 10.0)).length() < 0.01, "{at}");
        let none = Board {
            key: "SignDown".into(),
            ..up
        };
        assert!(board(&none, &nbt).is_none());
    }

    #[test]
    fn a_block_without_a_table_entry_shows_nothing() {
        let blocks = BlockStateTable::native();
        let stone = blocks.first_state_of("stone").unwrap();
        assert!(shown(blocks, stone, BlockPos::new(0, 0, 0), &NbtCompound::new()).is_none());
    }
}
