//! The record on a playing jukebox (`JukeboxTileRenderer`): Amendments'.
//! `records` in `modded/compat/<mod>.json` says which blocks show one and
//! where the records' textures lie.

use std::sync::LazyLock;

use glam::{Mat4, Vec3, vec3};
use serde::Deserialize;
use simdnbt::owned::NbtCompound;

use super::bell::Face;
use super::block::BlockStateData;
use crate::renderer::pipelines::custom_geometry::CustomTexture;
use crate::resources::{ResourceId, ResourceManager};

pub const VIEW_DISTANCE: f64 = 64.0;

#[derive(Deserialize)]
struct Records {
    blocks: Vec<String>,
    /// The folder with a texture for each item, a mod's in its own folder.
    textures: String,
    /// The one for an item without.
    default: String,
    /// How high the record lies, in texels.
    height: f32,
}

static RECORDS: LazyLock<Vec<Records>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        records: Option<Records>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return Vec::new();
    }
    crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok()?.records)
        .collect()
});

/// The records' textures that the packs have.
pub fn textures(resources: &dyn ResourceManager) -> Vec<(CustomTexture, Vec<ResourceId>)> {
    let mut found = Vec::new();
    for (namespace, folder) in RECORDS.iter().filter_map(|r| r.textures.split_once(':')) {
        let of_mod = |id: &ResourceId| id.namespace() == namespace && id.path().ends_with(".png");
        match resources.list_resources(&format!("textures/{folder}"), &of_mod) {
            Ok(entries) => found.extend(entries.into_keys().filter_map(|id| {
                let path = id.path().strip_prefix("textures/")?.strip_suffix(".png")?;
                let name = format!("{namespace}:{path}");
                Some((CustomTexture::Record(name), vec![id]))
            })),
            Err(error) => tracing::warn!("Failed to list record textures: {error}"),
        }
    }
    found
}

/// The texture for `item` in `folder`.
fn texture(folder: &str, item: &str) -> String {
    let item = item.strip_prefix("minecraft:").unwrap_or(item);
    format!("{folder}/{}", item.replace(':', "/"))
}

/// Whether `block` is a block for records: the lid is off, so what is beside it
/// shows (`JukeboxBlockMixin.getOcclusionShape`).
pub fn is_open(block: &str) -> bool {
    of(block).is_some()
}

fn of(block: &str) -> Option<&'static Records> {
    let named = |records: &&Records| records.blocks.iter().any(|name| name == block);
    RECORDS.iter().find(named)
}

/// The texture and the face of the record on `block`, from its corner;
/// `known` says which textures there are.
pub fn record(
    block: &BlockStateData,
    nbt: &NbtCompound,
    known: impl Fn(&CustomTexture) -> bool,
    (time, partial): (i64, f32),
) -> Option<(CustomTexture, Face)> {
    let records = of(block.id())?;
    if block.properties().get("has_record") != Some("true") {
        return None;
    }
    let item = nbt.compound("RecordItem")?.string("id")?.to_string();
    let texture = Some(CustomTexture::Record(texture(&records.textures, &item)))
        .filter(&known)
        .unwrap_or_else(|| CustomTexture::Record(records.default.clone()));
    // The mod counts from the start of the song, by a degree a tick.
    let playing = nbt.byte("IsPlaying").is_some_and(|playing| playing != 0);
    let degrees = match playing {
        true => time.rem_euclid(360) as f32 + partial,
        false => 0.0,
    };
    Some((texture, face(records.height / 16.0, degrees)))
}

fn face(height: f32, degrees: f32) -> Face {
    let pose = Mat4::from_translation(vec3(0.5, height, 0.5))
        * Mat4::from_rotation_y(degrees.to_radians());
    let corner = |x, z, uv| (pose.transform_point3(vec3(x, 0.0, z)), uv);
    Face {
        corners: [
            corner(-0.5, 0.5, [0.0, 0.0]),
            corner(0.5, 0.5, [1.0, 0.0]),
            corner(0.5, -0.5, [1.0, 1.0]),
            corner(-0.5, -0.5, [0.0, 1.0]),
        ],
        normal: Vec3::Y,
    }
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    #[test]
    fn a_records_texture_is_named_after_its_item() {
        let of = |item| texture("a:block/discs", item);
        assert_eq!(of("music_disc_cat"), "a:block/discs/music_disc_cat");
        assert_eq!(
            of("minecraft:music_disc_cat"),
            "a:block/discs/music_disc_cat"
        );
        assert_eq!(
            of("quark:music_disc_rain"),
            "a:block/discs/quark/music_disc_rain"
        );
    }

    #[test]
    fn a_disc_without_a_texture_shows_the_default() {
        let table = crate::world::block::BlockStateTable::native();
        let jukebox =
            |has| table.block_state_data(table.find_state("jukebox", &[("has_record", has)]));
        let item = NbtCompound::from_values(vec![("id".into(), NbtTag::String("m:disc".into()))]);
        let nbt = NbtCompound::from_values(vec![("RecordItem".into(), item.into())]);
        let shown = |has, known: bool| {
            let shown = record(jukebox(has), &nbt, |_| known, (0, 0.0));
            shown.map(|(texture, _)| texture)
        };
        let texture = |name: &str| {
            let name = format!("amendments:block/music_discs/{name}");
            Some(CustomTexture::Record(name))
        };
        assert_eq!(shown("true", true), texture("m/disc"));
        assert_eq!(shown("true", false), texture("music_disc_template"));
        assert_eq!(shown("false", true), None);
        assert!(record(jukebox("true"), &NbtCompound::new(), |_| true, (0, 0.0)).is_none());
    }

    #[test]
    fn a_record_turns_about_the_blocks_middle() {
        let still = face(0.5, 0.0);
        assert!(still.corners[0].0.abs_diff_eq(vec3(0.0, 0.5, 1.0), 1e-5));
        let turned = face(0.5, 90.0);
        assert!(turned.corners[0].0.abs_diff_eq(vec3(1.0, 0.5, 1.0), 1e-5));
    }
}
