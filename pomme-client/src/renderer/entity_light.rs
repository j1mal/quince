//! The light on the sides of what isn't terrain: entities, block entities and
//! items in the world or a hand. A library mod can make it that of blocks;
//! `entity_light` in `modded/compat/<mod>.json` tells.

use std::sync::LazyLock;

use crate::ui::pack_tooltips;
use crate::world::block::model::CardinalLightType;

#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct EntityLight {
    /// 1 from above, 0.8 north and south, 0.6 east and west and 0.5 from below,
    /// in every dimension. GUIs keep vanilla's.
    like_blocks: bool,
}

static LIGHT: LazyLock<EntityLight> =
    LazyLock::new(|| pack_tooltips::section("entity_light").unwrap_or_default());

/// `light.glsl`'s `light_mode` in the world.
pub fn mode(cardinal_light: CardinalLightType) -> i32 {
    mode_in(&LIGHT, cardinal_light)
}

fn mode_in(light: &EntityLight, cardinal_light: CardinalLightType) -> i32 {
    match cardinal_light {
        _ if light.like_blocks => 3,
        CardinalLightType::Default => 0,
        CardinalLightType::Nether => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_lights_every_dimension_alike() {
        let file = include_str!("../../../modded/compat/moonlight.json");
        let mut file: serde_json::Value = serde_json::from_str(file).unwrap();
        let blocks: EntityLight = serde_json::from_value(file["entity_light"].take()).unwrap();
        let modes = |light: &EntityLight| {
            [CardinalLightType::Default, CardinalLightType::Nether].map(|of| mode_in(light, of))
        };
        assert_eq!(modes(&blocks), [3, 3]);
        assert_eq!(modes(&EntityLight::default()), [0, 1]);
    }
}
