//! What the export's meshes of blocks that code draws leave out.
//! `modded/compat/<mod>.json` says it: `glowing` lists the textures of layers
//! drawn at full light, like a mob's eyes, each with the one it is added to.
//! `christmas_chests` are those that look festive at Christmas, as the game's
//! own do, and so were recorded the way they looked on the export's day.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::pipelines::block_entity::is_christmas;

const CHRISTMAS: &str = "vanilla-1.20.1:entity/chest/christmas";
const SIDES: [&str; 3] = ["", "_left", "_right"];

/// The usual texture by the block's path.
static CHESTS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        christmas_chests: HashMap<String, String>,
    }
    let files = crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok());
    files.flat_map(|file| file.christmas_chests).collect()
});

/// A layer of light over a picture.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Glow {
    /// Added to this picture.
    Added(String),
    /// Drawn over it by so much, on average if that changes.
    Mixed(String, f32),
}

impl Glow {
    fn under(&self) -> (&str, Option<f32>) {
        match self {
            Self::Added(under) => (under, None),
            Self::Mixed(under, part) => (under, Some(part.clamp(0.0, 1.0))),
        }
    }
}

static GLOWING: LazyLock<HashMap<String, Glow>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        glowing: HashMap<String, Glow>,
    }
    let files = crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok());
    files.flat_map(|file| file.glowing).collect()
});

/// The least light a mesh's faces in `texture` show, and the picture they do,
/// which [`sum`] makes.
pub(super) fn glow(texture: String) -> (LightLevels, String) {
    match GLOWING.get(&texture) {
        Some(glow) => {
            let name = format!("{texture}{PLUS}{}", glow.under().0);
            (LightLevels::new(15, 15), name)
        }
        None => (LightLevels::new(0, 0), texture),
    }
}

const PLUS: char = '+';

/// A picture's pixels, width and height.
type Image = (Vec<u8>, u32, u32);

/// The sprite `<glow>+<under>`: `RenderType.eyes` adds a layer to what is
/// under it, so where the glow has a colour this has both.
pub(crate) fn sum(name: &str, picture: impl Fn(&str) -> Option<Image>) -> Option<Image> {
    let (glow, under) = name.split_once(PLUS)?;
    let (mut pixels, width, height) = picture(glow)?;
    let (below, below_width, _) = picture(under)?;
    let part = GLOWING.get(glow).and_then(|glow| glow.under().1);
    // One may be drawn for a larger sheet, but both cover the same faces.
    if below_width != width {
        return Some((pixels, width, height));
    }
    let (pixel_rows, _) = pixels.as_chunks_mut::<4>();
    for (pixel, below) in pixel_rows.iter_mut().zip(below.as_chunks::<4>().0) {
        if pixel[3] == 0 {
            // From afar the ones beside it mix with it.
            pixel[..3].copy_from_slice(&below[..3]);
            continue;
        }
        for (own, below) in pixel[..3].iter_mut().zip(below) {
            *own = match part {
                Some(part) => {
                    let (own, below) = (f32::from(*own), f32::from(*below));
                    (below + (own - below) * part) as u8
                }
                None => own.saturating_add(*below),
            };
        }
    }
    Some((pixels, width, height))
}

/// Whether the recorded mesh at `path` is what a block entity's renderer drew:
/// it has pictures of its own, where a model built in code has a block's.
pub(super) fn is_renderers<'a>(path: &str, mut textures: impl Iterator<Item = &'a String>) -> bool {
    let of_block = |name: &String| {
        let path = name.split_once(':').map_or(&**name, |(_, path)| path);
        path.starts_with("block/")
    };
    path.contains("/pomme_export/") && !textures.all(of_block)
}

/// The texture today for `texture` in the recorded mesh at `path`.
pub(super) fn dated(path: &str, texture: String) -> String {
    on(is_christmas(), path, texture)
}

fn on(christmas: bool, path: &str, texture: String) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let usual = name
        .rsplit_once('_')
        .and_then(|(block, _number)| CHESTS.get(block));
    let Some(usual) = usual else {
        return texture;
    };
    let (from, to) = match christmas {
        true => (usual.as_str(), CHRISTMAS),
        false => (CHRISTMAS, usual.as_str()),
    };
    let side = texture
        .strip_prefix(from)
        .filter(|side| SIDES.contains(side));
    match side {
        Some(side) => format!("{to}{side}"),
        None => texture,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glowing_layer_adds_to_the_one_below() {
        let picture = |name: &str| match name {
            "glow" => Some((vec![200, 10, 0, 255, 0, 0, 0, 0], 2, 1)),
            "under" => Some((vec![100, 10, 5, 255, 9, 9, 9, 255], 2, 1)),
            _ => None,
        };
        let (pixels, ..) = sum("glow+under", picture).unwrap();
        assert_eq!(pixels, [255, 20, 5, 255, 9, 9, 9, 0]);
        assert!(sum("glow", picture).is_none() && sum("glow+none", picture).is_none());
        let (light, name) = glow("supplementaries:entity/enderman_head_eyes".into());
        assert_eq!(light, LightLevels::new(15, 15));
        assert!(name.ends_with("+supplementaries:entity/enderman_head"));
    }

    #[test]
    fn a_layer_can_be_mixed_with_the_picture_below() {
        let table = "alexsmobs:entity/farseer/transmutation_table";
        let picture = |name: &str| {
            let pixel = if name == table {
                [100, 0, 50, 255]
            } else {
                [200, 100, 50, 255]
            };
            Some((pixel.to_vec(), 1, 1))
        };
        let (_, name) = glow(format!("{table}_glow"));
        let (pixels, ..) = sum(&name, picture).unwrap();
        assert_eq!(pixels, [150, 50, 50, 255]);
    }

    #[test]
    fn a_renderers_mesh_is_known_by_its_pictures() {
        let is = |path, names: &[&str]| {
            let names: Vec<_> = names.iter().map(|name| name.to_string()).collect();
            is_renderers(path, names.iter())
        };
        let mesh = "models/block/pomme_export/dusk_chest_11.obj";
        assert!(is(mesh, &["blue_skies:entity/chest/dusk"]));
        assert!(is(
            mesh,
            &["m:block/base", "quark:quark_variant_chests/oak"]
        ));
        assert!(!is(mesh, &["betterend:block/pedestal"]));
        assert!(!is("models/block/a.obj", &["m:entity/a"]));
    }

    #[test]
    fn a_chest_is_festive_only_at_christmas() {
        let usual = "blue_skies:entity/chest/dusk_left";
        let festive = "vanilla-1.20.1:entity/chest/christmas_left";
        let mesh = "models/block/pomme_export/dusk_chest_11.obj";
        assert_eq!(on(false, mesh, festive.into()), usual);
        assert_eq!(on(false, mesh, usual.into()), usual);
        assert_eq!(on(true, mesh, usual.into()), festive);
        let other = "models/block/pomme_export/other_chest_1.obj";
        assert_eq!(on(false, other, festive.into()), festive);
    }
}
