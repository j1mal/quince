//! The sky, fog and light of servers older than environment attributes
//! (1.21.11). They sync each biome's colours and name the dimension's effects;
//! the day and night cycle was client code, and is written out here as the
//! keyframes later versions sync.

use glam::{Vec3, Vec4};
use simdnbt::owned::NbtCompound;

use crate::world::environment::{
    Argument, AttributeValue, Ease, Environment, Modifier, ModifierOp, Skybox, Track,
    night_sky_light_color, rgb_hex,
};
use crate::world::old_light;

/// The clock older servers' `set_time` is translated onto.
pub(super) const CLOCK: &str = "minecraft:overworld";

const DAY: i64 = 24000;
/// The sun lingers at noon and midnight.
const SUN_EASE: Ease = Ease::CubicBezier([0.362, 0.241, 0.638, 0.759]);

/// Whether the server describes this dimension the old way.
pub(super) fn applies(dimension: &NbtCompound) -> bool {
    !dimension.contains("attributes") && dimension.string("effects").is_some()
}

/// Fills in `environment` for a dimension [`applies`] holds for. `biomes` are
/// the biome registry's entries by id.
pub(super) fn fill<'a>(
    environment: &mut Environment,
    dimension: &NbtCompound,
    biomes: impl Iterator<Item = &'a NbtCompound>,
) {
    let fixed = dimension.long("fixed_time");
    environment.fixed_time = fixed.and_then(|time| time.try_into().ok());
    let effects: Vec<Option<&NbtCompound>> = biomes.map(|b| b.compound("effects")).collect();
    let colours = |key: &str| -> Vec<Option<Modifier<Vec3>>> {
        effects
            .iter()
            .map(|effects| Some(set(rgb_hex((*effects)?.int(key)? as u32))))
            .collect()
    };
    environment.fog_color.biomes = colours("fog_color");
    environment.water_fog_color.biomes = colours("water_fog_color");
    match dimension.string("effects").map(ToString::to_string) {
        Some(name) if name == "minecraft:the_nether" => {
            environment.skybox = Skybox::None;
            environment.fog_start_distance.dimension = Some(set(10.0));
            environment.fog_end_distance.dimension = Some(set(96.0));
        }
        Some(name) if name == "minecraft:the_end" => {
            environment.skybox = Skybox::End;
            // The End drew its biomes' fog at 15%.
            environment.fog_color.tracks = constant(Vec3::splat(0.15));
        }
        _ => {
            environment.sky_color.dimension = Some(set(rgb_hex(0x78A7FF)));
            environment.sky_color.biomes = colours("sky_color");
            environment.fog_color.dimension = Some(set(rgb_hex(0xC0D8FF)));
            overworld_day(environment);
        }
    }
}

fn overworld_day(environment: &mut Environment) {
    let dim = |day: i64, dusk: i64| [day, 12000 - day, dusk, 36000 - dusk];
    let sky = dim(133, 13670);
    environment.sky_color.tracks = day_night(sky, Vec3::ONE, Vec3::ZERO);
    environment.fog_color.tracks = day_night(sky, Vec3::ONE, rgb_hex(0x0F0F16));
    environment.cloud_color.dimension = Some(set(Vec4::new(1.0, 1.0, 1.0, 0.8)));
    environment.cloud_color.tracks = day_night(sky, Vec4::ONE, rgb_hex(0x191926).extend(1.0));
    environment.sky_light_level.tracks = day_night(sky, 1.0, 4.0 / 15.0);
    if old_light::applies() {
        let day = |tint: Vec3| {
            // `f * (1 - tint) + tint`, f being how much of the day is left.
            let at = |ticks: u64| tint.lerp(Vec3::ONE, old_light::day_colors(ticks));
            curve(at)
        };
        environment.sky_color.tracks = day(Vec3::ZERO);
        environment.fog_color.tracks = day(Vec3::new(0.06, 0.06, 0.09));
        let cloud = Vec3::new(0.1, 0.1, 0.15);
        environment.cloud_color.tracks = curve(|ticks| {
            cloud
                .lerp(Vec3::ONE, old_light::day_colors(ticks))
                .extend(1.0)
        });
    }
    let light = dim(730, 13140);
    environment.sky_light_factor.tracks = day_night(light, 1.0, 0.24);
    environment.sky_light_color.tracks = day_night(light, Vec3::ONE, night_sky_light_color());
    environment.ambient_light_color.dimension = Some(set(rgb_hex(0x0A0A0A)));

    let turn = |offset: f32| {
        let frames = [(6000, 360.0 + offset), (6000, offset)];
        vec![(track(ModifierOp::Override, SUN_EASE, &frames), Some(DAY))]
    };
    environment.sun_angle.tracks = turn(0.0);
    environment.star_angle.tracks = turn(0.0);
    environment.moon_angle.tracks = turn(180.0);
    environment.moon_phase.tracks = {
        let phases: Vec<_> = (0..8).map(|i| (i * DAY, i as f32)).collect();
        let phases = track(ModifierOp::Override, Ease::Constant, &phases);
        vec![(phases, Some(8 * DAY))]
    };
    let stars = [(300, 0.0), (11700, 0.0), (13800, 0.5), (22200, 0.5)];
    environment.star_brightness.tracks =
        vec![(track(ModifierOp::Override, Ease::Linear, &stars), Some(DAY))];
    if old_light::applies() {
        let mut stars = curve(old_light::stars);
        stars
            .iter_mut()
            .for_each(|(track, _)| track.op = ModifierOp::Override);
        environment.star_brightness.tracks = stars;
    }
    let glow = Vec4::new(0.85, 0.45, 0.2, 0.0);
    let bright = glow.with_w(0.8);
    let glow = [
        (900, glow),
        (11100, glow),
        (12500, bright),
        (13700, glow),
        (22300, glow),
        (23500, bright),
    ];
    environment.sunrise_sunset_color.tracks =
        vec![(track(ModifierOp::Override, Ease::Linear, &glow), Some(DAY))];
}

fn set<T: AttributeValue>(value: T) -> Modifier<T> {
    Modifier {
        op: ModifierOp::Override,
        argument: Argument::opaque(value),
    }
}

fn track<T: AttributeValue>(op: ModifierOp, ease: Ease, frames: &[(i64, T)]) -> Track<T> {
    Track {
        op,
        ease,
        keyframes: frames
            .iter()
            .map(|&(ticks, value)| (ticks, Argument::opaque(value)))
            .collect(),
    }
}

/// Multiplies by `at` over the day, in steps too small to see.
fn curve<T: AttributeValue>(at: impl Fn(u64) -> T) -> Tracks<T> {
    let frames: Vec<_> = (0..DAY as u64)
        .step_by(200)
        .map(|ticks| (ticks as i64, at(ticks)))
        .collect();
    vec![(
        track(ModifierOp::Multiply, Ease::Linear, &frames),
        Some(DAY),
    )]
}

/// Multiplies by `day` between the first two times and by `night` between the
/// last two.
fn day_night<T: AttributeValue>(at: [i64; 4], day: T, night: T) -> Tracks<T> {
    let frames = [(at[0], day), (at[1], day), (at[2], night), (at[3], night)];
    vec![(
        track(ModifierOp::Multiply, Ease::Linear, &frames),
        Some(DAY),
    )]
}

fn constant<T: AttributeValue>(value: T) -> Tracks<T> {
    vec![(
        track(ModifierOp::Multiply, Ease::Linear, &[(0, value)]),
        None,
    )]
}

type Tracks<T> = Vec<(Track<T>, Option<i64>)>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::environment::BiomeWeights;

    fn filled(effects: &str) -> Environment {
        let mut dimension = NbtCompound::new();
        dimension.insert("effects", effects);
        assert!(applies(&dimension));
        let mut environment = Environment::default();
        fill(&mut environment, &dimension, std::iter::empty());
        environment
    }

    #[test]
    fn the_overworld_has_a_blue_day_and_a_black_night() {
        let environment = filled("minecraft:overworld");
        let at = |ticks| environment.resolve(ticks, &BiomeWeights::default(), 0.0, 0.0, false);
        assert_eq!(at(6000).sky_color, rgb_hex(0x78A7FF));
        assert_eq!(at(6000).star_brightness, 0.0);
        assert_eq!(at(18000).sky_color, Vec3::ZERO);
        assert_eq!(at(18000).star_brightness, 0.5);
        assert_eq!(at(18000).sky_light_factor, 0.24);
    }

    #[test]
    fn only_the_overworld_has_a_sky() {
        assert_eq!(filled("minecraft:the_nether").skybox, Skybox::None);
        assert_eq!(filled("minecraft:the_end").skybox, Skybox::End);
        assert_eq!(filled("examplemod:moon").skybox, Skybox::Overworld);
    }

    #[test]
    fn a_dimension_may_stop_its_time() {
        assert_eq!(filled("minecraft:overworld").fixed_time, None);
        let mut dimension = NbtCompound::new();
        dimension.insert("effects", "examplemod:dusk");
        dimension.insert("fixed_time", 13000_i64);
        let mut environment = Environment::default();
        fill(&mut environment, &dimension, std::iter::empty());
        assert_eq!(environment.fixed_time, Some(13000));
    }

    #[test]
    fn synced_attributes_are_left_alone() {
        let mut dimension = NbtCompound::new();
        dimension.insert("attributes", NbtCompound::new());
        dimension.insert("effects", "minecraft:overworld");
        assert!(!applies(&dimension));
    }
}
