//! How 1.20.1 lights the world, for the packs made for it: later versions mix
//! the colours in another way, which is bluer at night and in rain.

use std::f32::consts::{PI, TAU};

use crate::renderer::pipelines::lightmap::LightmapInfo;
use crate::renderer::pipelines::sky::SkyState;

pub fn applies() -> bool {
    pomme_modpack::active().is_some()
}

/// `ClientLevel.getSkyDarken`, at most 1.
fn daylight(day_time: u64, rain: f32, thunder: f32) -> f32 {
    // `DimensionType.timeOfDay`
    let day = ((day_time % 24000) as f32 / 24000.0 + 0.75).fract();
    let turned = 0.5 - (day * PI).cos() / 2.0;
    let angle = (day * 2.0 + turned) / 3.0;
    let light = ((angle * TAU).cos() * 2.0 + 0.8).clamp(0.0, 1.0);
    let weather = (1.0 - rain * 5.0 / 16.0) * (1.0 - thunder * 5.0 / 16.0);
    light * weather * 0.8 + 0.2
}

/// `info` as `lightmap_1201.glsl` reads it. `constant` is for the
/// End, `flicker` the block light's and `ambient` the dimension's.
pub fn lightmap(
    info: LightmapInfo,
    sky: &SkyState,
    constant: bool,
    flashing: bool,
    flicker: f32,
    ambient: f32,
) -> LightmapInfo {
    let light = daylight(sky.day_time, sky.rain(), sky.thunder());
    let faded = light + (1.0 - light) * 0.35;
    let strength = if flashing { 1.0 } else { light * 0.95 + 0.05 };
    LightmapInfo {
        block_light_tint: [0.0, 0.0, 0.0, flicker + 1.5],
        sky_light_color: [faded, faded, 1.0, strength],
        ambient_color: [ambient, f32::from(constant), 0.0, info.ambient_color[3]],
        old: 1.0,
        ..info
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daylight_follows_the_time_and_the_weather() {
        assert_eq!(daylight(6000, 0.0, 0.0), 1.0);
        assert!((daylight(18000, 0.0, 0.0) - 0.2).abs() < 1e-4);
        assert!((daylight(6000, 1.0, 0.0) - 0.75).abs() < 1e-4);
        assert!((daylight(30000, 0.0, 0.0) - 1.0).abs() < 1e-4);
    }
}
