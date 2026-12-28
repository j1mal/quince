//! Banners that hang from a ceiling (`CeilingBannerBlockTileRenderer`):
//! Amendments'. They are the banner of a wall in another place.
//! `ceiling_banners` in `modded/compat/<mod>.json` says which blocks.

use std::sync::LazyLock;

use glam::{Mat4, Vec3, vec3};
use pomme_registry::builtin::BlockEntityKind;
use serde::Deserialize;

use super::block::PropMap;
use super::block_entity::{BannerBlock, DYE_COLOR_NAMES};
use super::shown_items::y_rot;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ceiling {
    entity: String,
    /// The blocks' names, without the colour.
    blocks: String,
}

static CEILING: LazyLock<Option<Ceiling>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        ceiling_banners: Option<Ceiling>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return None;
    }
    let read = |json| serde_json::from_str::<File>(json).ok()?.ceiling_banners;
    crate::compat::FILES.iter().find_map(|(_, json)| read(json))
});

/// The colour of the block `name`, if it is such a banner.
fn color(name: &str) -> Option<u8> {
    let dye = name.strip_prefix(CEILING.as_ref()?.blocks.as_str())?;
    Some(DYE_COLOR_NAMES.iter().position(|name| *name == dye)? as u8)
}

pub fn is_ceiling_banner(name: &str) -> bool {
    color(name).is_some()
}

/// A banner's entity for `kind`, if it is one of these.
pub fn vanilla_kind(kind: BlockEntityKind) -> BlockEntityKind {
    let Some(ceiling) = CEILING.as_ref() else {
        return kind;
    };
    match ceiling.entity.parse() == Ok(kind) {
        true => BlockEntityKind::Banner,
        false => kind,
    }
}

/// The banner that the block `name` is.
pub fn of(name: &str, props: &PropMap) -> Option<BannerBlock> {
    let color = color(name)?;
    let angle = y_rot(props.get("facing"));
    // Under a banner or a sign with something to hang from.
    let raised = match props.get("attached") {
        Some("true") => 0.625,
        _ => 0.0,
    };
    // 1.20.1's own model has the bar 11.5 higher than that of a wall now, and
    // in the middle.
    let hung = Mat4::from_translation(vec3(0.5, raised - 1.0 / 3.0, 0.5))
        * Mat4::from_rotation_y((180.0 - angle).to_radians())
        * Mat4::from_scale(vec3(-1.0, -1.0, 1.0) * (2.0 / 3.0))
        * Mat4::from_translation(Vec3::new(0.0, -11.5, -10.5) / 16.0);
    Some(BannerBlock {
        wall: true,
        color,
        angle,
        hung: Some(hung),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ceiling_banner_hangs_from_the_top_of_its_block() {
        let name = "amendments:ceiling_banner_light_blue";
        let banner = |attached| {
            let props = PropMap::from_pairs(vec![("facing", "north"), ("attached", attached)]);
            of(name, &props).unwrap()
        };
        assert_eq!(banner("false").color, 3);
        // The middle of the wall model's bar.
        let bar = Vec3::new(0.0, -20.5, 10.5) / 16.0;
        let top = banner("false").transformation().transform_point3(bar);
        assert!((top - vec3(0.5, 1.0, 0.5)).length() < 1e-4, "{top}");
        let raised = banner("true").transformation().transform_point3(bar);
        assert!((raised.y - 1.625).abs() < 1e-4);
        assert!(!is_ceiling_banner("amendments:ceiling_banner_nothing"));
        assert!(!is_ceiling_banner("minecraft:red_banner"));
    }
}
