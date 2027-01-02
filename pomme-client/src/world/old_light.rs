//! How 1.20.1 lights the world, for the packs made for it: later versions mix
//! the colours in another way, which is bluer at night and in rain.

use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

use glam::{Vec3, Vec4, vec3};

use crate::pack_features::Feature;
use crate::renderer::pipelines::lightmap::LightmapInfo;
use crate::renderer::pipelines::mod_sky::ModSky;
use crate::renderer::pipelines::sky::SkyState;
use crate::world::environment::{EnvAttributes, Skybox};

pub fn applies() -> bool {
    pomme_modpack::active().is_some()
}

/// The chunks the fog and the sky reckon with: the player's own setting where
/// Farsight has the game ignore the server's.
pub fn fog_chunks(server: u32, own: u32) -> u32 {
    if Feature::Farsight.is_on() {
        own
    } else {
        server
    }
}

/// 1 with the sun overhead and -1 with it right below: the cosine of
/// `DimensionType.timeOfDay`.
fn sun_height(day_time: u64) -> f32 {
    let day = ((day_time % 24000) as f32 / 24000.0 + 0.75).fract();
    let turned = 0.5 - (day * PI).cos() / 2.0;
    ((day * 2.0 + turned) / 3.0 * TAU).cos()
}

/// How much of the day's colours the sky has.
pub fn day_colors(day_time: u64) -> f32 {
    (sun_height(day_time) * 2.0 + 0.5).clamp(0.0, 1.0)
}

/// `ClientLevel.getStarBrightness`.
pub fn stars(day_time: u64) -> f32 {
    (0.75 - sun_height(day_time) * 2.0).clamp(0.0, 1.0).powi(2) * 0.5
}

/// `Level.updateSkyBrightness`, which the client calls once, on entering a
/// dimension, before it knows the time: only a stopped one counts.
pub fn sky_darken(fixed_time: Option<u64>) -> u8 {
    let light = 0.5 + 2.0 * sun_height(fixed_time.unwrap_or(0)).clamp(-0.25, 0.25);
    ((1.0 - light) * 11.0) as u8
}

/// `ClientLevel.getSkyDarken`, at most 1.
fn daylight(day_time: u64, rain: f32, thunder: f32) -> f32 {
    let light = (sun_height(day_time) * 2.0 + 0.2).clamp(0.0, 1.0);
    let weather = (1.0 - rain * 5.0 / 16.0) * (1.0 - thunder * 5.0 / 16.0);
    light * weather * 0.8 + 0.2
}

/// `DimensionSpecialEffects.getSunriseColor` for the sun at `degrees`, its
/// strength in `w`.
fn sunrise(degrees: f32, colors: Option<[[f32; 3]; 2]>) -> Vec4 {
    let height = degrees.to_radians().cos();
    if height.abs() > 0.4 {
        return Vec4::ZERO;
    }
    let t = height / 0.4 * 0.5 + 0.5;
    let strength = 1.0 - (1.0 - (t * PI).sin()) * 0.99;
    let [base, gain] = colors.unwrap_or([[0.7, 0.2, 0.2], [0.3, 0.7, 0.0]]);
    let color = Vec3::from(base) + Vec3::from(gain) * vec3(t, t * t, t * t);
    color.extend(strength * strength)
}

/// Only the edge of what is loaded fades; far enough away to never show.
const NO_HAZE: f32 = 1.0e6;

/// Where a mod has the Nether's haze start and end, in render distances:
/// `nether_fog` in its compat file, which is the pack's own setting.
static NETHER_FOG: LazyLock<Option<[f32; 2]>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("nether_fog"));

/// Where `FogRenderer.setupFog`'s haze starts and ends.
fn fog(thick: bool, nether: Option<[f32; 2]>, render_distance: u32) -> (f32, f32) {
    let blocks = (render_distance * 16) as f32;
    if let Some([start, end]) = nether {
        (blocks * start, blocks * end)
    } else if thick {
        (blocks * 0.05, blocks.min(192.0) * 0.5)
    } else {
        (NO_HAZE, NO_HAZE * 2.0)
    }
}

/// `attributes` with a pack's sunrise, if `mod_sky` has one, and its fog.
pub fn sky(
    mut attributes: EnvAttributes,
    skybox: Skybox,
    mod_sky: Option<&ModSky>,
    thick_fog: bool,
    render_distance: u32,
) -> EnvAttributes {
    if !applies() {
        return attributes;
    }
    // `NetherEffects.isFoggyAt` holds everywhere, and only the Nether has no
    // sky.
    let nether = skybox == Skybox::None;
    (attributes.fog_start_distance, attributes.fog_end_distance) = fog(
        thick_fog || nether,
        NETHER_FOG.filter(|_| nether),
        render_distance,
    );
    if let Some(clouds) = mod_sky.and_then(|sky| sky.clouds) {
        // As `LevelRenderer.renderClouds` lifts them.
        attributes.cloud_height = clouds + 0.33;
    }
    if skybox == Skybox::Overworld {
        attributes.sunrise_sunset_color = match mod_sky {
            Some(sky) if !sky.has_glow() => Vec4::ZERO,
            _ => sunrise(attributes.sun_angle, mod_sky.and_then(|sky| sky.sunrise)),
        };
    }
    attributes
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
    end_flash: f32,
) -> LightmapInfo {
    let light = daylight(sky.day_time, sky.rain(), sky.thunder());
    let faded = light + (1.0 - light) * 0.35;
    let strength = if flashing { 1.0 } else { light * 0.95 + 0.05 };
    LightmapInfo {
        block_light_tint: [0.0, 0.0, 0.0, flicker + 1.5],
        sky_light_color: [faded, faded, 1.0, strength],
        ambient_color: [
            ambient,
            f32::from(constant),
            0.0,
            info.ambient_color[3].min(sky.mod_sky.map_or(1.0, |sky| sky.brightness)),
        ],
        old: 1.0,
        end_flash,
        ..info
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_dusk_darkens_the_sky_for_good() {
        assert_eq!(sky_darken(None), 0);
        assert_eq!(sky_darken(Some(6000)), 0);
        assert_eq!(sky_darken(Some(13000)), 6);
        assert_eq!(sky_darken(Some(18000)), 11);
    }

    #[test]
    fn thick_fog_follows_the_render_distance() {
        assert_eq!(fog(true, None, 8), (6.4, 64.0));
        assert_eq!(fog(true, None, 32), (25.6, 96.0));
        assert!(fog(false, None, 32).0 > 1000.0);
        assert_eq!(fog(true, Some([0.0, 1.0]), 10), (0.0, 160.0));
    }

    #[test]
    fn the_sunrise_glows_while_the_sun_is_low() {
        assert_eq!(sunrise(0.0, None), Vec4::ZERO);
        let low = sunrise(90.0, None);
        assert!(
            low.abs_diff_eq(Vec4::new(0.85, 0.375, 0.2, 1.0), 1e-4),
            "{low}"
        );
    }

    #[test]
    fn daylight_follows_the_time_and_the_weather() {
        assert_eq!(daylight(6000, 0.0, 0.0), 1.0);
        assert!((daylight(18000, 0.0, 0.0) - 0.2).abs() < 1e-4);
        assert!((daylight(6000, 1.0, 0.0) - 0.75).abs() < 1e-4);
        // Half a minute into the night it is nearly as dark as at midnight.
        assert!((daylight(13000, 0.0, 0.0) - 0.263).abs() < 1e-2);
        assert!((daylight(30000, 0.0, 0.0) - 1.0).abs() < 1e-4);
    }
}
