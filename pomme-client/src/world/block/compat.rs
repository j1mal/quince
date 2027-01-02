//! What a mod decides in its client code, which no server or export knows:
//! block and item colours, glowing blocks and how its fluids look. One data
//! file per mod in `modded/compat`, described in `docs/modded/blocks.md`;
//! mods without one get a guess at their colours.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{LazyLock, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use super::model::ItemTintSource;
use super::place_colours::{Cycle, NoiseColour, Ripple, Stages};
use super::render_assets::Tint;
use super::{FluidKind, FluidModel};
use crate::compat::FILES;

/// `FoliageColor.getDefaultColor` in 1.20.1.
const DEFAULT_FOLIAGE: u32 = 0x48_B518;
/// Mods' item colours ignore the layer; no model has more tinted ones.
const ITEM_LAYERS: usize = 5;

/// A hue that runs with x and bends with z, as a rainbow of leaves does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HueWave {
    /// Blocks per turn of the hue.
    period: u16,
    bend: u16,
    /// Percent.
    saturation: u8,
}

impl HueWave {
    pub(crate) fn rgb(self, x: i32, z: i32) -> [f32; 3] {
        let (period, bend) = (f32::from(self.period.max(1)), f32::from(self.bend.max(1)));
        let shifted = x as f32 + ((z as f32 + x as f32) / bend).sin() * bend;
        let hue = (shifted % period / period).rem_euclid(1.0) * 6.0;
        let saturation = f32::from(self.saturation) / 100.0;
        // `java.awt.Color.HSBtoRGB` at full brightness.
        [5.0, 3.0, 1.0].map(|offset| {
            let k = (offset + hue) % 6.0;
            1.0 - saturation * k.min(4.0 - k).clamp(0.0, 1.0)
        })
    }
}

/// A mod's fluid, by its place among all the compat files'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModFluid(u8);

impl ModFluid {
    fn data(self) -> &'static FluidData {
        &COMPAT.fluids[usize::from(self.0)]
    }

    pub(super) fn model(self) -> &'static FluidModel {
        &self.data().model
    }

    /// The fluid's block.
    pub(super) fn block(self) -> &'static str {
        &self.data().block
    }

    pub(crate) fn fog(self) -> FluidFog {
        self.data().fog
    }
}

/// What the camera sees inside a fluid.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct FluidFog {
    pub color: [f32; 3],
    pub start: f32,
    pub end: f32,
}

struct FluidData {
    block: String,
    model: FluidModel,
    fog: FluidFog,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Color {
    Grass,
    Foliage,
    #[serde(deserialize_with = "hex_color")]
    Constant(u32),
    HueWave(HueWave),
    Ripple(Ripple),
    Noise(NoiseColour),
    Cycle(Cycle),
    Stages(Stages),
}

impl Color {
    fn tint(self) -> Tint {
        match self {
            Self::Grass => Tint::Grass,
            Self::Foliage => Tint::Foliage,
            Self::Constant(rgb) => Tint::Constant(rgb),
            Self::HueWave(wave) => Tint::HueWave(wave),
            Self::Ripple(ripple) => Tint::Ripple(ripple),
            Self::Noise(noise) => Tint::Noise(noise),
            Self::Cycle(cycle) => Tint::Cycle(cycle),
            Self::Stages(stages) => Tint::Stages(stages),
        }
    }

    /// The colour away from the world.
    fn item(self, default_grass: u32) -> u32 {
        0xFF00_0000
            | match self {
                Self::Grass => default_grass,
                Self::Foliage | Self::HueWave(_) => DEFAULT_FOLIAGE,
                Self::Constant(rgb) => rgb,
                Self::Ripple(ripple) => ripple.anywhere(),
                Self::Noise(noise) => noise.anywhere(),
                Self::Cycle(cycle) => cycle.anywhere(),
                Self::Stages(stages) => stages.anywhere(),
            }
    }
}

fn hex_color<'de, D: serde::Deserializer<'de>>(de: D) -> Result<u32, D::Error> {
    let text = String::deserialize(de)?;
    u32::from_str_radix(text.trim_start_matches('#'), 16).map_err(serde::de::Error::custom)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TintRule {
    color: Color,
    /// The first `tintindex` it colours.
    #[serde(default)]
    from_index: u32,
    #[serde(default)]
    blocks: Vec<String>,
    #[serde(default)]
    items: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FluidEntry {
    still: String,
    flowing: String,
    fog: FluidFog,
}

#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
struct ModFile {
    tints: Vec<TintRule>,
    emissive: Vec<String>,
    step_speed: HashMap<String, f64>,
    fluids: BTreeMap<String, FluidEntry>,
}

#[derive(Default)]
struct Compat {
    mods: HashSet<&'static str>,
    /// Colour and first `tintindex`.
    blocks: HashMap<String, (Color, u32)>,
    items: HashMap<String, Color>,
    emissive: HashSet<String>,
    step_speed: HashMap<String, f64>,
    fluids: Vec<FluidData>,
}

impl Compat {
    fn add(&mut self, namespace: &'static str, file: ModFile) {
        // Another mod's copies come with their namespace.
        let name = |path: String| match path.contains(':') {
            true => path,
            false => format!("{namespace}:{path}"),
        };
        let sprite = |path| -> &'static str { name(path).leak() };
        self.mods.insert(namespace);
        for rule in file.tints {
            let block = (rule.color, rule.from_index);
            self.blocks
                .extend(rule.blocks.into_iter().map(|path| (name(path), block)));
            self.items
                .extend(rule.items.into_iter().map(|path| (name(path), rule.color)));
        }
        self.emissive.extend(file.emissive.into_iter().map(name));
        self.step_speed
            .extend(file.step_speed.into_iter().map(|(k, v)| (name(k), v)));
        self.fluids
            .extend(file.fluids.into_iter().map(|(block, fluid)| FluidData {
                block: name(block),
                model: FluidModel {
                    still: sprite(fluid.still),
                    flowing: sprite(fluid.flowing),
                    overlay: None,
                    water_tint: false,
                },
                fog: fluid.fog,
            }));
    }
}

static COMPAT: LazyLock<Compat> = LazyLock::new(|| {
    let mut compat = Compat::default();
    for &(namespace, json) in FILES {
        match serde_json::from_str(json) {
            Ok(file) => compat.add(namespace, file),
            Err(error) => tracing::error!("compat file of {namespace}: {error}"),
        }
    }
    compat
});

/// The mod `name` is from, `None` for vanilla.
fn mod_of(name: &str) -> Option<&str> {
    name.split_once(':')
        .map(|(namespace, _)| namespace)
        .filter(|&namespace| namespace != "minecraft")
}

/// The tint of a modded block's quad with a `tintindex`. `texture` is the
/// quad's, by atlas name.
pub(super) fn tint(block: &str, index: u32, texture: Option<&str>) -> Tint {
    let Some(namespace) = mod_of(block) else {
        return Tint::None;
    };
    match COMPAT.blocks.get(block) {
        Some(&(color, from)) if index >= from => color.tint(),
        None if let Some(tint) = super::modded::exported_tint(block, index) => tint,
        None if !COMPAT.mods.contains(namespace) && texture.is_some_and(drawn_gray) => {
            guess(block).tint()
        }
        _ => Tint::None,
    }
}

/// The tint layers of a modded item whose definition has none, as no 1.20.1
/// mod's does. `textures` are its model's.
pub(super) fn item_tints<'a>(
    item: &str,
    textures: impl IntoIterator<Item = &'a String>,
    default_grass: u32,
) -> Vec<ItemTintSource> {
    // The markings' old picture is white; `MapItem.getColor`'s default.
    // TODO: the `MapColor` of a treasure map.
    if item == "filled_map" && pomme_modpack::active().is_some() {
        return [0xFFFF_FFFF, 0xFF46_402E]
            .map(ItemTintSource::Constant)
            .into();
    }
    let Some(namespace) = mod_of(item) else {
        return Vec::new();
    };
    // A client export has written the colours into the definitions.
    if super::modded::exported_tint(item, 0).is_some() {
        return Vec::new();
    }
    // Every generated sprite has a tintindex, so gray alone says nothing.
    let plant = ["leaves", "vine", "grass", "fern", "bush"]
        .iter()
        .any(|word| item.contains(word));
    let color = match COMPAT.items.get(item) {
        Some(&color) => color,
        None if plant
            && !COMPAT.mods.contains(namespace)
            && textures.into_iter().any(|texture| drawn_gray(texture)) =>
        {
            guess(item)
        }
        None => return Vec::new(),
    };
    vec![ItemTintSource::Constant(color.item(default_grass)); ITEM_LAYERS]
}

fn guess(name: &str) -> Color {
    if name.contains("leaves") || name.contains("vine") {
        Color::Foliage
    } else {
        Color::Grass
    }
}

/// Whether the active pack's `texture` is gray, which is how one meant to be
/// tinted is drawn.
fn drawn_gray(texture: &str) -> bool {
    static SEEN: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Mutex::default);
    let (Some(pack), Some((namespace, path))) = (pomme_modpack::active(), texture.split_once(':'))
    else {
        return false;
    };
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(&gray) = seen.get(texture) {
        return gray;
    }
    let gray = pack
        .resource(&format!("assets/{namespace}/textures/{path}.png"))
        .is_ok_and(|png| {
            image::load_from_memory(&png).is_ok_and(|image| is_gray(&image.to_rgba8()))
        });
    seen.insert(texture.to_owned(), gray);
    gray
}

fn is_gray(image: &image::RgbaImage) -> bool {
    let (mut drawn, mut gray) = (0u32, 0u32);
    for &image::Rgba([r, g, b, a]) in image.pixels() {
        if a > 0 {
            drawn += 1;
            gray += u32::from(r.max(g).max(b) - r.min(g).min(b) <= 8);
        }
    }
    drawn > 0 && u64::from(gray) * 10 >= u64::from(drawn) * 9
}

/// The mod's `emissiveRendering` predicate.
pub(super) fn emissive(block: &str) -> bool {
    mod_of(block).is_some() && COMPAT.emissive.contains(block)
}

/// What the block's `stepOn` multiplies horizontal speed by.
pub(crate) fn step_speed(block: &str) -> Option<f64> {
    mod_of(block)?;
    COMPAT.step_speed.get(block).copied()
}

/// The fluid `block` is made of.
pub(super) fn fluid_of(block: &str) -> Option<FluidKind> {
    mod_of(block)?;
    let index = COMPAT.fluids.iter().position(|f| f.block == block)?;
    u8::try_from(index)
        .ok()
        .map(|i| FluidKind::Modded(ModFluid(i)))
}

/// The models of the active pack's fluids.
pub(super) fn fluid_models() -> impl Iterator<Item = &'static FluidModel> {
    COMPAT
        .fluids
        .iter()
        .filter(|fluid| {
            pomme_modpack::active().is_some_and(|pack| {
                pack.manifest
                    .mods
                    .iter()
                    .any(|m| mod_of(&fluid.block) == Some(&m.id))
            })
        })
        .map(|fluid| &fluid.model)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_parses() {
        for (namespace, json) in FILES {
            let file: Result<ModFile, _> = serde_json::from_str(json);
            assert!(file.is_ok(), "{namespace}: {:?}", file.err());
        }
    }

    #[test]
    fn listed_blocks_have_their_colours_and_the_rest_none() {
        let grass = |name, index| tint(name, index, None);
        assert_eq!(grass("biomesoplenty:sprout", 0), Tint::Grass);
        assert_eq!(grass("biomesoplenty:willow_leaves", 0), Tint::Foliage);
        assert_eq!(grass("biomesoplenty:white_petals", 0), Tint::None);
        assert_eq!(grass("biomesoplenty:white_petals", 1), Tint::Grass);
        assert_eq!(grass("biomesoplenty:maple_leaves", 0), Tint::None);
        assert_eq!(grass("othermod:some_leaves", 0), Tint::None);
        assert_eq!(grass("stone", 0), Tint::None);
        assert_eq!(
            grass("biomesoplenty:huge_lily_pad", 0),
            Tint::Constant(0x20_8030)
        );
    }

    #[test]
    fn items_take_the_colour_away_from_the_world() {
        let color = |item| {
            item_tints(item, [], 0x12_3456)
                .first()
                .map(|source| match source {
                    ItemTintSource::Constant(color) => *color,
                    other => panic!("{other:?}"),
                })
        };
        assert_eq!(color("biomesoplenty:sprout"), Some(0xFF12_3456));
        assert_eq!(color("biomesoplenty:bush"), Some(0xFF48_B518));
        assert_eq!(color("biomesoplenty:huge_lily_pad"), Some(0xFF71_C35C));
        assert_eq!(color("biomesoplenty:barley"), None);
        assert_eq!(color("fern"), None);
    }

    #[test]
    fn hue_waves_follow_java_hsb() {
        let wave = HueWave {
            period: 150,
            bend: 35,
            saturation: 60,
        };
        let bytes = |x, z| wave.rgb(x, z).map(|c| (c * 255.0 + 0.5) as u8);
        // `Color.getHSBColor(0, 0.6, 1)`.
        assert_eq!(bytes(0, 0), [255, 102, 102]);
        for (x, z) in [(-1000, 7), (i32::MIN, i32::MIN), (50, -50)] {
            assert!(wave.rgb(x, z).iter().all(|c| (0.39..=1.0).contains(c)));
        }
        // x = 50, z = -50 has no bend: a hue of a third is green.
        assert_eq!(bytes(50, -50), [102, 255, 102]);
    }

    #[test]
    fn gray_art_is_told_from_coloured() {
        let image = |pixel| image::RgbaImage::from_pixel(2, 2, image::Rgba(pixel));
        assert!(is_gray(&image([120, 122, 119, 255])));
        assert!(!is_gray(&image([200, 60, 30, 255])));
        assert!(!is_gray(&image([0, 0, 0, 0])));
    }

    #[test]
    fn blood_is_a_fluid_with_its_own_sprites() {
        let Some(FluidKind::Modded(fluid)) = fluid_of("biomesoplenty:blood") else {
            panic!("blood is no fluid");
        };
        assert_eq!(fluid.block(), "biomesoplenty:blood");
        assert_eq!(fluid.model().still, "biomesoplenty:block/blood_still");
        assert_eq!(fluid_of("biomesoplenty:flesh"), None);
        assert_eq!(fluid_of("water"), None);
    }
}
