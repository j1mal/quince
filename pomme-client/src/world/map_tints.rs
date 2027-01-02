//! Maps coloured by biome, as Supplementaries draws them
//! (`ColoredMapHandler`): the server tells for each texel which block and
//! biome is there, after vanilla's part of `map_item_data`.

use std::collections::HashMap;
use std::sync::Arc;

use simdnbt::owned::{NbtCompound, NbtTag};

use super::block::model::determine_tint;
use super::block::render_assets::Tint;
use super::maps::SIDE;
use crate::renderer::chunk::mesher::{
    BiomeClimate, Colormap, dry_foliage_color, foliage_color, grass_color, int_to_rgb,
};

/// A texel has four bits for its block and four for its biome.
const NAMES: usize = 16;
/// `MapColor`'s numbers.
const GRASS: u8 = 1;
const PLANT: u8 = 7;
const WATER: u8 = 12;

/// What changed of a map's blocks and biomes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TintUpdate {
    /// Columns: x, the first z, and the texels from there on.
    columns: Vec<(usize, usize, Vec<u8>)>,
    blocks: Option<Vec<String>>,
    biomes: Option<Vec<String>>,
}

impl TintUpdate {
    /// From Moonlight's custom data; `None` if it has nothing of this.
    pub fn read(data: &NbtCompound) -> Option<Self> {
        let mut columns = Vec::new();
        if let Some(positions) = data.compound("positions") {
            let bound = |key, or| match positions.int(key) {
                Some(at) => usize::try_from(at).ok().filter(|&at| at < SIDE),
                None => Some(or),
            };
            let (from, to, z) = (
                bound("min_x", 0)?,
                bound("max_x", SIDE - 1)?,
                bound("min_z", 0)?,
            );
            for x in from..=to {
                let Some(NbtTag::ByteArray(texels)) = positions.get(&format!("pos_{x}")) else {
                    continue;
                };
                let texels = texels.iter().take(SIDE - z).copied();
                columns.push((x, z, texels.collect()));
            }
        }
        let update = Self {
            columns,
            blocks: names(data, "blocks"),
            biomes: names(data, "biomes"),
        };
        (update != Self::default()).then_some(update)
    }
}

fn names(data: &NbtCompound, key: &str) -> Option<Vec<String>> {
    let list = data.list(key)?.compounds()?;
    let mut names = vec![String::new(); NAMES];
    for entry in list {
        let index = entry.byte("index").and_then(|at| usize::try_from(at).ok());
        if let Some(name) = index.and_then(|at| names.get_mut(at))
            && let Some(id) = entry.string("id")
        {
            *name = id.to_str().into_owned();
        }
    }
    Some(names)
}

/// The blocks and biomes of a map, and the colours they make.
pub struct Tints {
    /// Row by row; 0 for none, else one more than block and biome.
    texels: Vec<u8>,
    blocks: Vec<String>,
    biomes: Vec<String>,
    colors: HashMap<u8, [f32; 3]>,
}

impl Default for Tints {
    fn default() -> Self {
        Self {
            texels: vec![0; SIDE * SIDE],
            blocks: vec![String::new(); NAMES],
            biomes: vec![String::new(); NAMES],
            colors: HashMap::new(),
        }
    }
}

impl Tints {
    /// `color` is of a block in a biome.
    pub fn update(&mut self, update: TintUpdate, color: impl Fn(&str, &str) -> [f32; 3]) {
        for (x, from, texels) in update.columns {
            for (z, texel) in (from..SIDE).zip(texels) {
                self.texels[z * SIDE + x] = texel;
            }
        }
        if let Some(blocks) = update.blocks {
            self.blocks = blocks;
        }
        if let Some(biomes) = update.biomes {
            self.biomes = biomes;
        }
        self.colors.clear();
        for &texel in &self.texels {
            let Some((block, biome)) = parts(texel) else {
                continue;
            };
            let (block, biome) = (&self.blocks[block], &self.biomes[biome]);
            if !block.is_empty() && !biome.is_empty() {
                let make = || color(block, biome);
                self.colors.entry(texel).or_insert_with(make);
            }
        }
    }

    /// Asks for all colours again.
    pub fn recolor(&mut self, color: impl Fn(&str, &str) -> [f32; 3]) {
        for (&texel, made) in &mut self.colors {
            if let Some((block, biome)) = parts(texel) {
                *made = color(&self.blocks[block], &self.biomes[biome]);
            }
        }
    }

    /// Colours a map's picture; `packed` are its colours, `plain` turns one
    /// into RGBA.
    pub fn apply(&self, packed: &[u8], picture: &mut [u8], plain: impl Fn(u8) -> [u8; 4]) {
        let mut made = HashMap::new();
        let texels = self.texels.iter().zip(packed);
        for ((&texel, &color), out) in texels.zip(picture.as_chunks_mut::<4>().0) {
            let (Some(&tint), Some((block, _))) = (self.colors.get(&texel), parts(texel)) else {
                continue;
            };
            let rgba = made.entry((texel, color)).or_insert_with(|| {
                // The mod keeps the first colour it met of a block, biome and
                // shade for all others; this goes by each texel's own.
                let color = match color >> 2 {
                    PLANT if is_low_plant(&self.blocks[block]) => GRASS << 2 | color & 3,
                    _ => color,
                };
                let bright = if color >> 2 == WATER { 2.0 } else { 1.3 };
                let [r, g, b, a] = plain(color);
                let [r, g, b] = tinted([r, g, b], bright, tint);
                [r, g, b, a]
            });
            *out = *rgba;
        }
    }
}

fn parts(texel: u8) -> Option<(usize, usize)> {
    let at = usize::from(texel.checked_sub(1)?);
    Some((at & 15, at >> 4))
}

/// The server names one block for all grasses and ferns.
fn is_low_plant(block: &str) -> bool {
    block == "minecraft:grass"
}

/// The colour of a block in a biome, by `climates` and the grass's, leaves'
/// and dry leaves' colour maps.
pub fn colors(
    climates: Arc<HashMap<u32, BiomeClimate>>,
    (grass, foliage, dry): (Arc<Colormap>, Arc<Colormap>, Arc<Colormap>),
) -> impl Fn(&str, &str) -> [f32; 3] {
    move |block, biome| color_of(block, biome, &climates, (&grass, &foliage, &dry))
}

/// `BlockColors.getColor` of a 1.20.1 block in a biome.
fn color_of(
    block: &str,
    biome: &str,
    climates: &HashMap<u32, BiomeClimate>,
    (grass, foliage, dry): (&Colormap, &Colormap, &Colormap),
) -> [f32; 3] {
    let name = match block.strip_prefix("minecraft:").unwrap_or(block) {
        "grass" => "short_grass",
        name => name,
    };
    let tint = match name {
        "water" => Tint::Water,
        name => determine_tint(name, 0, None),
    };
    // The mod asks for the colour near the middle of the world.
    const AT: i32 = 1;
    let climate = climates.values().find(|climate| climate.name == biome);
    let of_biome = |color: &dyn Fn(&BiomeClimate) -> [f32; 3]| climate.map_or([0.0; 3], color);
    match tint {
        Tint::Grass | Tint::DoubleGrass => of_biome(&|at| grass_color(at, grass, AT, AT)),
        Tint::Foliage => of_biome(&|at| foliage_color(at, foliage, AT, AT)),
        Tint::DryFoliage => of_biome(&|at| dry_foliage_color(at, dry)),
        Tint::Water => of_biome(&|at| at.water_color),
        Tint::OfBiome(own) => own.rgb(biome),
        Tint::BiomeMix(mix) => of_biome(&|at| {
            mix.rgb(if mix.grass {
                grass_color(at, grass, AT, AT)
            } else {
                foliage_color(at, foliage, AT, AT)
            })
        }),
        Tint::Constant(color) => int_to_rgb(color as i32),
        Tint::HueWave(wave) => wave.rgb(AT, AT),
        Tint::Ripple(ripple) => ripple.rgb([AT; 3]),
        Tint::Noise(noise) => noise.rgb([AT; 3]),
        Tint::Cycle(cycle) => cycle.rgb([AT; 3]),
        Tint::Stages(stages) => int_to_rgb(stages.anywhere() as i32),
        Tint::None | Tint::Redstone | Tint::Stem => [1.0; 3],
    }
}

/// `ColorData.postProcessTint`: the map's colour as a brighter gray, times
/// the tint, more saturated.
fn tinted(rgb: [u8; 3], bright: f32, tint: [f32; 3]) -> [u8; 3] {
    let gray = gray(lightness(rgb.map(|part| f32::from(part) / 255.0)) * bright);
    let color: [f32; 3] = std::array::from_fn(|i| (gray[i] * tint[i]).clamp(0.0, 1.0));
    saturated(color, 1.3).map(|part| (part.clamp(0.0, 1.0) * 255.0) as u8)
}

/// L of CIE L*a*b*, of 1.
fn lightness(rgb: [f32; 3]) -> f32 {
    let [r, g, b] = rgb.map(|part| {
        if part > 0.04045 {
            ((part + 0.055) / 1.055).powf(2.4)
        } else {
            part / 12.92
        }
    });
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let y = if y > 0.008856 {
        y.cbrt()
    } else {
        7.787 * y + 0.13793103
    };
    (116.0 * y - 16.0) / 100.0
}

/// The RGB of a lightness without a hue.
fn gray(lightness: f32) -> [f32; 3] {
    let y = (lightness * 100.0 + 16.0) / 116.0;
    let cube = y * y * y;
    let y = if cube > 0.008856 {
        cube
    } else {
        (y - 0.13793103) / 7.787
    };
    let (x, z) = (y * 0.95047, y * 1.08883);
    let linear = [
        3.2406 * x - 1.5372 * y - 0.4986 * z,
        -0.9689 * x + 1.8758 * y + 0.0415 * z,
        0.0557 * x - 0.204 * y + 1.057 * z,
    ];
    linear.map(|part| {
        let part = if part > 0.0031308 {
            1.055 * part.powf(1.0 / 2.4) - 0.055
        } else {
            12.92 * part
        };
        part.clamp(0.0, 1.0)
    })
}

/// With `HSL`'s saturation times `by`, up to 1: the parts move away from the
/// lightness, which stays, as does the hue.
fn saturated(rgb: [f32; 3], by: f32) -> [f32; 3] {
    let max = rgb.into_iter().fold(0.0, f32::max);
    let min = rgb.into_iter().fold(1.0, f32::min);
    let (light, range) = ((max + min) / 2.0, max - min);
    if range <= 0.0 {
        return rgb;
    }
    let most = 1.0 - (2.0 * light - 1.0).abs();
    let by = by.min(most / range);
    rgb.map(|part| light + (part - light) * by)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(index: i8, id: &str) -> NbtCompound {
        NbtCompound::from_values(vec![
            ("index".into(), NbtTag::Byte(index)),
            ("id".into(), NbtTag::String(id.into())),
        ])
    }

    fn list(entries: Vec<NbtCompound>) -> NbtTag {
        NbtTag::List(entries.into())
    }

    fn data(min_x: i32, max_x: i32, min_z: i32) -> NbtCompound {
        let positions = NbtCompound::from_values(vec![
            ("min_x".into(), NbtTag::Int(min_x)),
            ("max_x".into(), NbtTag::Int(max_x)),
            ("min_z".into(), NbtTag::Int(min_z)),
            ("pos_5".into(), NbtTag::ByteArray(vec![0x12, 0, 1])),
        ]);
        NbtCompound::from_values(vec![
            ("positions".into(), NbtTag::Compound(positions)),
            (
                "blocks".into(),
                list(vec![
                    entry(0, "minecraft:water"),
                    entry(1, "minecraft:grass"),
                ]),
            ),
            (
                "biomes".into(),
                list(vec![
                    entry(0, "a:sea"),
                    entry(1, "a:wood"),
                    entry(99, "a:x"),
                ]),
            ),
        ])
    }

    #[test]
    fn texels_name_their_block_and_biome() {
        let mut tints = Tints::default();
        let update = TintUpdate::read(&data(5, 6, 126)).unwrap();
        assert_eq!(
            update.columns,
            [(5, 126, vec![0x12, 0])],
            "what is past the edge is left out"
        );
        tints.update(update, |block, biome| {
            assert_eq!((block, biome), ("minecraft:grass", "a:wood"));
            [0.5; 3]
        });
        assert_eq!(tints.colors.len(), 1);
        assert_eq!(tints.texels[126 * SIDE + 5], 0x12);
        tints.recolor(|_, _| [0.25; 3]);
        assert_eq!(tints.colors[&0x12], [0.25; 3]);
    }

    #[test]
    fn places_outside_a_map_are_refused() {
        assert!(TintUpdate::read(&data(-1, 5, 0)).is_none());
        assert!(TintUpdate::read(&data(0, 128, 0)).is_none());
        assert!(TintUpdate::read(&data(0, i32::MAX, 0)).is_none());
        assert!(TintUpdate::read(&NbtCompound::new()).is_none());
    }

    #[test]
    fn only_named_texels_change() {
        let mut tints = Tints::default();
        tints.update(TintUpdate::read(&data(5, 5, 0)).unwrap(), |_, _| [0.0; 3]);
        let mut picture = vec![9; SIDE * SIDE * 4];
        tints.apply(&vec![4; SIDE * SIDE], &mut picture, |_| {
            [100, 100, 100, 255]
        });
        assert_eq!(picture[5 * 4..][..4], [0, 0, 0, 255]);
        assert_eq!(picture[(SIDE + 5) * 4..][..4], [9; 4], "none there");
        assert_eq!(picture[..4], [9; 4]);
    }

    #[test]
    fn a_white_tint_gives_the_brighter_gray() {
        // Gray 119 has a lightness of 0.5; 0.65 is about gray 158.
        let [r, g, b] = tinted([119; 3], 1.3, [1.0; 3]);
        assert!(r.abs_diff(157) <= 1 && g.abs_diff(157) <= 1 && b.abs_diff(157) <= 1);
        assert!(
            tinted([255; 3], 2.0, [1.0; 3])
                .iter()
                .all(|&part| part >= 254)
        );
        assert_eq!(tinted([0; 3], 1.3, [1.0; 3]), [0; 3]);
    }

    #[test]
    fn saturation_keeps_the_lightness() {
        let more = saturated([0.2, 0.4, 0.3], 1.3);
        for (part, wanted) in more.into_iter().zip([0.17, 0.43, 0.3]) {
            assert!((part - wanted).abs() < 1e-5);
        }
        let full = saturated([0.0, 0.5, 0.1], 1.3);
        assert!((full[1] - 0.5).abs() < 1e-6, "no more than all");
    }

    #[test]
    fn colours_come_from_the_biome() {
        let climate = BiomeClimate {
            grass_color_override: Some([0.1, 0.2, 0.3]),
            water_color: [0.4, 0.5, 0.6],
            name: "a:wood",
            ..Default::default()
        };
        let climates = HashMap::from([(3, climate)]);
        let map = Colormap::fallback();
        let of = |block, biome| color_of(block, biome, &climates, (&map, &map, &map));
        assert_eq!(of("minecraft:grass", "a:wood"), [0.1, 0.2, 0.3]);
        assert_eq!(of("minecraft:grass_block", "a:wood"), [0.1, 0.2, 0.3]);
        assert_eq!(of("minecraft:water", "a:wood"), [0.4, 0.5, 0.6]);
        assert_eq!(of("minecraft:grass", "a:gone"), [0.0; 3]);
        assert_eq!(of("minecraft:stone", "a:wood"), [1.0; 3]);
    }
}
