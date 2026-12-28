//! The skies mods draw in code, described by `skies` in `modded/compat`:
//! which of the game's own parts a dimension leaves out, and the layers of
//! stars and pictures it adds. Shapes follow 1.20.1's star maths.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::LazyLock;

use glam::{Mat4, Vec3, Vec4};

use super::sky::{JavaRandom, SkyDraw, SkyStage, SkyState, SkyVertex, celestial_pose};
use crate::renderer::{rhi, util};
use crate::resources::{ResourceId, ResourceManager};
use crate::world::environment::blend_to_gray;

/// The game's own day, in ticks.
const DAY: NonZeroU64 = NonZeroU64::new(24000).unwrap();

/// The most quads a layer of a data file may have.
const MAX_QUADS: u32 = 10_000;

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModSky {
    /// How many ticks a day has.
    #[serde(default = "day")]
    day: NonZeroU64,
    /// The parts of the game's own sky left out.
    #[serde(default)]
    hides: Vec<Part>,
    /// The sunrise's colour in place of the game's.
    glow: Option<[f32; 3]>,
    /// The sunrise's colour while the sun is under the horizon, and what it
    /// gains until it is up, green and blue by the square.
    pub sunrise: Option<[[f32; 3]; 2]>,
    /// How rain and then thunder change it, in place of the game's way.
    weather: Option<[Weather; 2]>,
    /// When sun and moon take turns by fading rather than by setting.
    fades: Option<Fades>,
    /// The height of its clouds.
    pub clouds: Option<f32>,
    /// How much brighter the world's fog is than the sky behind it.
    #[serde(default = "one")]
    pub fog: f32,
    /// Below this height the void shows as a black disc.
    pub horizon: Option<f64>,
    /// The most the brightness setting counts for.
    #[serde(default = "one")]
    pub brightness: f32,
    /// Whether the screen's corners darken with the light.
    #[serde(default = "yes")]
    pub corners: bool,
    /// The biomes full of thick fog, at any height or below the given one.
    #[serde(default)]
    pub thick_fog: HashMap<String, Option<f64>>,
    #[serde(default)]
    layers: Vec<Layer>,
}

/// Colours in bad weather: how bright the grey is that they turn to and how
/// far they do, and what the fog is multiplied by.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Weather {
    sky: (f32, f32),
    clouds: (f32, f32),
    fog: [f32; 3],
}

/// Ticks of its day.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Fades {
    sun_out: u64,
    sun_in: u64,
    /// How much of a fade a tick is.
    speed: f32,
}

impl Fades {
    /// How much of the sun and of the moon there is.
    fn shown(&self, time: u64) -> (f32, f32) {
        let done = |since: u64| ((time - since) as f32 * self.speed).min(1.0);
        if time > self.sun_in {
            let sun = done(self.sun_in);
            (sun, 1.0 - sun)
        } else if time > self.sun_out {
            let moon = done(self.sun_out);
            (1.0 - moon, moon)
        } else {
            (1.0, 0.0)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Part {
    Glow,
    Sun,
    Moon,
    Stars,
    End,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    shape: Shape,
    /// Without one the layer is plain and adds its light to the sky.
    texture: Option<String>,
    #[serde(default = "white")]
    color: [f32; 4],
    /// Whether it turns with the sun.
    #[serde(default)]
    with_sun: bool,
    /// Whether rain hides it.
    #[serde(default)]
    rain: bool,
    #[serde(default)]
    turns: Vec<Turn>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    axis: [f32; 3],
    /// Degrees per tick.
    speed: f64,
    /// Whether it follows the day's time, not the world's age.
    #[serde(default)]
    daytime: bool,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Shape {
    Cylinder {
        sides: u32,
        height: f32,
        radius: f32,
    },
    /// Quads at random places of a sphere, facing its middle.
    Scatter {
        seed: i64,
        count: u32,
        size: [f64; 2],
        #[serde(default = "hundred")]
        distance: f64,
        /// How far from the horizon they reach.
        #[serde(default = "one_f64")]
        spread: f64,
        /// How many pictures the texture has below each other.
        #[serde(default = "one_row")]
        rows: u32,
        /// Whether the places come from `nextFloat`, as the game's stars.
        #[serde(default)]
        floats: bool,
    },
}

fn day() -> NonZeroU64 {
    DAY
}

fn yes() -> bool {
    true
}

fn one() -> f32 {
    1.0
}

fn one_f64() -> f64 {
    1.0
}

fn one_row() -> u32 {
    1
}

fn hundred() -> f64 {
    100.0
}

fn white() -> [f32; 4] {
    [1.0; 4]
}

/// Each dimension's sky with the mod it belongs to.
static SKIES: LazyLock<HashMap<String, (&str, ModSky)>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        skies: HashMap<String, ModSky>,
    }
    crate::compat::FILES
        .iter()
        .filter_map(|&(id, json)| Some((id, serde_json::from_str::<File>(json).ok()?)))
        .flat_map(|(id, file)| file.skies.into_iter().map(move |(d, sky)| (d, (id, sky))))
        .collect()
});

/// The sky a mod of the pack draws in `dimension`.
pub fn of(dimension: &str) -> Option<&'static ModSky> {
    let pack = pomme_modpack::active()?;
    let (id, sky) = SKIES.get(dimension)?;
    pack.has_mod(id).then_some(sky)
}

impl ModSky {
    /// The time of the game's own day at which its sky looks as this one does
    /// at `ticks`.
    pub fn day_time(&self, ticks: u64) -> u64 {
        let (days, rest) = (ticks / self.day, ticks % self.day);
        let rest = u128::from(rest) * u128::from(DAY.get()) / u128::from(self.day.get());
        (days.wrapping_mul(DAY.get())).wrapping_add(rest as u64)
    }

    /// `colors`, the sky's, the fog's and the clouds' in clear weather, in
    /// rain and thunder, if they aren't the game's own.
    pub fn in_weather(&self, colors: [Vec3; 3], rain: f32, thunder: f32) -> Option<[Vec3; 3]> {
        let levels = self.weather?.into_iter().zip([rain, thunder]);
        Some(levels.fold(colors, |[sky, fog, clouds], (weather, level)| {
            let toward = |color: Vec3, how| color.lerp(blend_to_gray(color, how), level);
            [
                toward(sky, weather.sky),
                fog.lerp(fog * Vec3::from(weather.fog), level),
                toward(clouds, weather.clouds),
            ]
        }))
    }

    /// The game's own elements as this sky has them at `time`.
    pub fn adjust(&self, elements: &mut Vec<(SkyStage, Mat4, Vec4)>, time: u64, rain: f32) {
        if let Some(fades) = self.fades {
            let (sun, moon) = fades.shown(time % self.day);
            for (stage, _, color) in elements.iter_mut() {
                match stage {
                    SkyStage::Sun => color.w = (sun - rain).max(0.0),
                    SkyStage::Moon => color.w = (moon - rain).max(0.0),
                    _ => {}
                }
            }
        }
        elements.retain(|(stage, ..)| {
            let part = match stage {
                SkyStage::Sunset => Part::Glow,
                SkyStage::Sun => Part::Sun,
                SkyStage::Moon => Part::Moon,
                SkyStage::Stars => Part::Stars,
                SkyStage::CustomSky => Part::End,
                SkyStage::Sky | SkyStage::Void => return true,
            };
            !self.hides.contains(&part)
        });
        if let Some(glow) = self.glow {
            for (stage, _, color) in elements {
                if *stage == SkyStage::Sunset {
                    *color = Vec3::from(glow).extend(color.w);
                }
            }
        }
    }

    pub fn has_glow(&self) -> bool {
        !self.hides.contains(&Part::Glow)
    }
}

impl Layer {
    fn pose(&self, sky: &SkyState, tilt: f32) -> Mat4 {
        let start = if self.with_sun {
            celestial_pose(sky.attributes.star_angle, tilt)
        } else {
            Mat4::IDENTITY
        };
        self.turns.iter().fold(start, |pose, turn| {
            let ticks = if turn.daytime {
                sky.world_day_time
            } else {
                sky.game_time
            };
            let time = ticks as f64 + f64::from(sky.partial_tick);
            let angle = (time * turn.speed % 360.0).to_radians() as f32;
            let axis = Vec3::from(turn.axis).normalize_or(Vec3::Y);
            pose * Mat4::from_axis_angle(axis, angle)
        })
    }

    fn color(&self, sky: &SkyState) -> Vec4 {
        let shown = if self.rain { 1.0 - sky.rain() } else { 1.0 };
        Vec4::from(self.color) * shown
    }

    fn build(&self, verts: &mut Vec<SkyVertex>) {
        match self.shape {
            Shape::Cylinder {
                sides,
                height,
                radius,
            } => cylinder(verts, sides, height, radius),
            Shape::Scatter { .. } => self.shape.scatter(verts),
        }
    }
}

fn quad(verts: &mut Vec<SkyVertex>, corners: [([f32; 3], [f32; 2]); 4]) {
    for i in [0, 1, 2, 0, 2, 3] {
        let (position, uv) = corners[i];
        verts.push(SkyVertex { position, uv });
    }
}

fn cylinder(verts: &mut Vec<SkyVertex>, sides: u32, height: f32, radius: f32) {
    let sides = sides.min(MAX_QUADS);
    for i in 0..sides {
        let edge = |i: u32| {
            let u = i as f32 / sides as f32;
            let (sin, cos) = (u * std::f32::consts::TAU).sin_cos();
            (sin * radius, cos * radius, u)
        };
        let ((x1, z1, u1), (x2, z2, u2)) = (edge(i), edge(i + 1));
        quad(
            verts,
            [
                ([x1, -height, z1], [u1, 0.0]),
                ([x1, height, z1], [u1, 1.0]),
                ([x2, height, z2], [u2, 1.0]),
                ([x2, -height, z2], [u2, 0.0]),
            ],
        );
    }
}

impl Shape {
    fn scatter(&self, verts: &mut Vec<SkyVertex>) {
        let &Self::Scatter {
            seed,
            count,
            size: [least, most],
            distance,
            spread,
            rows,
            floats,
        } = self
        else {
            return;
        };
        let mut random = JavaRandom::new(seed);
        let hole = if floats { 0.01 } else { 0.001 };
        for _ in 0..count.min(MAX_QUADS) {
            let mut next = || {
                if floats {
                    f64::from(random.next_float())
                } else {
                    random.next_double()
                }
            };
            let x = next() * 2.0 - 1.0;
            let y = (next() * 2.0 - 1.0) * spread;
            let z = next() * 2.0 - 1.0;
            let size = least + next() * (most - least);
            let length = x * x + y * y + z * z;
            if length >= 1.0 || length <= hole {
                continue;
            }
            let [x, y, z] = [x, y, z].map(|v| v / length.sqrt());
            let (sin_yaw, cos_yaw) = x.atan2(z).sin_cos();
            let (sin_pitch, cos_pitch) = x.hypot(z).atan2(y).sin_cos();
            let (sin, cos) = (random.next_double() * std::f64::consts::TAU).sin_cos();
            let row = if rows > 1 {
                random.next_below_power_of_two(rows)
            } else {
                0
            };
            let corner = |i: i32| {
                let a = f64::from((i & 2) - 1) * size;
                let b = f64::from(((i + 1) & 2) - 1) * size;
                let (across, along) = (a * cos - b * sin, b * cos + a * sin);
                let (up, out) = (across * sin_pitch, -across * cos_pitch);
                let position = [
                    x * distance + out * sin_yaw - along * cos_yaw,
                    y * distance + up,
                    z * distance + along * sin_yaw + out * cos_yaw,
                ];
                let u = ((i >> 1) & 1) as f32;
                let v = ((((i + 1) >> 1) & 1) as f32 + row as f32) / rows.max(1) as f32;
                (position.map(|v| v as f32), [u, v])
            };
            quad(verts, [corner(0), corner(1), corner(2), corner(3)]);
        }
    }
}

/// What the sky pipeline keeps of every sky of the pack.
#[derive(Default)]
pub struct ModSkies {
    layers: Vec<Loaded>,
    textures: Vec<rhi::backend::Texture>,
    sampler: rhi::backend::Sampler,
}

struct Loaded {
    layer: &'static Layer,
    /// `None` for a plain one.
    texture: Option<rhi::backend::BindGroup>,
    vertices: (u32, u32),
}

impl ModSkies {
    /// Appends the shapes to `verts`.
    pub fn new(
        device: &rhi::backend::Device,
        resources: &dyn ResourceManager,
        tex_layout: rhi::backend::BindGroupLayout,
        verts: &mut Vec<SkyVertex>,
    ) -> Self {
        let mut skies = Self {
            sampler: rhi::backend::create_sampler(device, &rhi::SamplerDesc::NEAREST_REPEAT),
            ..Self::default()
        };
        for layer in SKIES
            .keys()
            .filter_map(|dimension| of(dimension))
            .flat_map(|sky| &sky.layers)
        {
            let texture = match &layer.texture {
                None => None,
                Some(name) => {
                    let Some(Ok(id)) = name
                        .split_once(':')
                        .map(|(namespace, path)| ResourceId::from_parts(namespace, path))
                    else {
                        continue;
                    };
                    // An export without the picture: better no layer than a
                    // white one.
                    let Some((pixels, width, height)) = util::load_asset_png(resources, &id) else {
                        continue;
                    };
                    let texture =
                        util::create_sampled_texture(device, name, &pixels, width, height);
                    let handle = texture.handle();
                    skies.textures.push(texture);
                    let sampler = skies.sampler;
                    Some(util::create_texture_group(
                        device, tex_layout, handle, sampler,
                    ))
                }
            };
            let first = verts.len() as u32;
            layer.build(verts);
            skies.layers.push(Loaded {
                layer,
                texture,
                vertices: (first, verts.len() as u32 - first),
            });
        }
        skies
    }

    /// `sky`'s layers in the order they are drawn; `plain` is any texture.
    pub fn draws(
        &self,
        sky: &SkyState,
        tilt: f32,
        plain: rhi::backend::BindGroup,
    ) -> impl Iterator<Item = SkyDraw> {
        let layers = sky.mod_sky.map_or(&[][..], |sky| &sky.layers);
        layers.iter().filter_map(move |layer| {
            let loaded = self
                .layers
                .iter()
                .find(|loaded| std::ptr::eq(loaded.layer, layer))?;
            let stage = match loaded.texture {
                Some(_) => SkyStage::CustomSky,
                None => SkyStage::Stars,
            };
            Some(SkyDraw::new(
                stage,
                layer.pose(sky, tilt),
                layer.color(sky),
                loaded.texture.unwrap_or(plain),
                loaded.vertices,
            ))
        })
    }

    pub fn destroy(&mut self, device: &rhi::backend::Device) {
        for texture in self.textures.drain(..) {
            texture.destroy(device);
        }
        let groups = self.layers.drain(..).filter_map(|layer| layer.texture);
        util::destroy_bind_groups(device, groups);
        self.sampler.destroy(device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_longer_day_has_its_noon_later() {
        let time = |dimension: &str, ticks| SKIES[dimension].1.day_time(ticks);
        assert_eq!(time("aether:the_aether", 18000), 6000);
        // The second day, for the moon.
        assert_eq!(time("aether:the_aether", 72000 + 36000), 24000 + 12000);
        assert_eq!(time("minecraft:the_end", 18000), 18000);
    }

    #[test]
    fn every_data_file_with_skies_reads() {
        for dimension in [
            "minecraft:the_end",
            "twilightforest:twilight_forest",
            "blue_skies:everdawn",
            "blue_skies:everbright",
        ] {
            assert!(SKIES.contains_key(dimension), "{dimension}");
        }
        for (_, sky) in SKIES.values() {
            for layer in &sky.layers {
                let mut verts = Vec::new();
                layer.build(&mut verts);
                assert!(!verts.is_empty());
                assert!(
                    verts
                        .iter()
                        .all(|v| v.position.iter().all(|p| p.is_finite()))
                );
            }
        }
    }

    #[test]
    fn scattered_quads_lie_on_their_sphere() {
        let shape = Shape::Scatter {
            seed: 7,
            count: 50,
            size: [1.0, 2.0],
            distance: 100.0,
            spread: 1.0,
            rows: 4,
            floats: false,
        };
        let mut verts = Vec::new();
        shape.scatter(&mut verts);
        for quad in verts.chunks(6) {
            let corner = |i: usize| Vec3::from_array(quad[i].position);
            let middle = (corner(0) + corner(2)) / 2.0;
            assert!((middle.length() - 100.0).abs() < 1e-2);
            // It faces the middle of the sphere.
            assert!(
                (corner(1) - corner(0))
                    .normalize()
                    .dot(middle.normalize())
                    .abs()
                    < 1e-3
            );
            assert!(quad.iter().all(|v| (0.0..=1.0).contains(&v.uv[1])));
        }
    }

    #[test]
    fn a_mods_sky_leaves_parts_out() {
        let sky: ModSky =
            serde_json::from_str(r#"{"hides": ["sun", "stars"], "glow": [1, 0, 0]}"#).unwrap();
        let mut elements: Vec<_> = [
            SkyStage::Sky,
            SkyStage::Sunset,
            SkyStage::Sun,
            SkyStage::Moon,
            SkyStage::Stars,
        ]
        .map(|stage| (stage, Mat4::IDENTITY, Vec4::splat(0.5)))
        .into();
        sky.adjust(&mut elements, 0, 0.0);
        let stages: Vec<_> = elements.iter().map(|e| e.0).collect();
        assert_eq!(stages, [SkyStage::Sky, SkyStage::Sunset, SkyStage::Moon]);
        assert_eq!(elements[1].2, Vec4::new(1.0, 0.0, 0.0, 0.5));
    }

    #[test]
    fn the_aethers_sun_and_moon_take_turns() {
        let (_, sky) = SKIES.get("aether:the_aether").unwrap();
        let fades = sky.fades.unwrap();
        assert_eq!(fades.shown(18000), (1.0, 0.0));
        assert_eq!(fades.shown(54000), (0.0, 1.0));
        let (sun, moon) = fades.shown(71700);
        assert!((sun - 0.501).abs() < 1e-3 && (sun + moon - 1.0).abs() < 1e-6);
        let mut elements = vec![(SkyStage::Sun, Mat4::IDENTITY, Vec4::ONE)];
        sky.adjust(&mut elements, u64::MAX, 1.0);
        assert_eq!(elements[0].2.w, 0.0);
    }

    #[test]
    fn rain_hardly_darkens_the_aether() {
        let (_, sky) = SKIES.get("aether:the_aether").unwrap();
        let clear = [Vec3::new(0.6, 0.6, 0.9); 3];
        assert_eq!(sky.in_weather(clear, 0.0, 0.0), Some(clear));
        let [rain, fog, _] = sky.in_weather(clear, 1.0, 0.0).unwrap();
        assert!(rain.x > 0.55 && rain.z < 0.9 && fog.x > 0.5);
        let [thunder, ..] = sky.in_weather(clear, 1.0, 1.0).unwrap();
        assert!(thunder.x < rain.x);
    }
}
