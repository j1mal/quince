//! Colours that go by where a block stands: mods' leaves and bricks that
//! change from block to block, and the grass and leaves of mods' biomes. The
//! numbers are in `modded/compat`.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::renderer::chunk::mesher::{Colormap, biome_noise, int_to_rgb};

fn hex<'de, D: serde::Deserializer<'de>>(de: D) -> Result<u32, D::Error> {
    let text = String::deserialize(de)?;
    u32::from_str_radix(text.trim_start_matches('#'), 16).map_err(serde::de::Error::custom)
}

fn channels(rgb: u32) -> [u32; 3] {
    [rgb >> 16 & 0xFF, rgb >> 8 & 0xFF, rgb & 0xFF]
}

fn shares(rgb: [u32; 3]) -> [f32; 3] {
    rgb.map(|c| c.min(255) as f32 / 255.0)
}

/// From one colour to another and back along the axes, red, green and blue
/// each at its own pace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ripple {
    /// How far each block along x, y and z goes, of 256 for one way.
    steps: [[i16; 3]; 3],
    #[serde(deserialize_with = "hex")]
    from: u32,
    #[serde(deserialize_with = "hex")]
    to: u32,
}

impl Ripple {
    pub(crate) fn rgb(self, at: [i32; 3]) -> [f32; 3] {
        let (from, to) = (channels(self.from), channels(self.to));
        shares(std::array::from_fn(|i| {
            let far = self.steps[i]
                .iter()
                .zip(at)
                .fold(0_i32, |sum, (&step, at)| {
                    sum.wrapping_add(i32::from(step).wrapping_mul(at))
                });
            let back = far & 256 != 0;
            let far = (far & 255) as u32;
            let far = if back { 255 - far } else { far };
            (from[i] * (255 - far) + to[i] * far) / 255
        }))
    }

    pub(crate) fn anywhere(self) -> u32 {
        self.from
    }
}

/// Four colours one after another, and round again, along x + y + z.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cycle {
    #[serde(deserialize_with = "hexes")]
    colours: [u32; 4],
    /// Blocks from one to the next.
    every: u8,
    /// Each column starts somewhere else instead, and only y goes along it.
    #[serde(default)]
    scattered: bool,
    /// The least saturation, in hundredths.
    #[serde(default)]
    saturation: u8,
}

fn hexes<'de, D: serde::Deserializer<'de>>(de: D) -> Result<[u32; 4], D::Error> {
    #[derive(Deserialize)]
    struct Hex(#[serde(deserialize_with = "hex")] u32);
    Ok(<[Hex; 4]>::deserialize(de)?.map(|Hex(rgb)| rgb))
}

/// BCLib's `MHelper.getRandom`.
fn scatter(x: i32, z: i32) -> i32 {
    let mixed = x
        .wrapping_mul(374_761_393)
        .wrapping_add(z.wrapping_mul(668_265_263));
    let mixed = (mixed ^ (mixed >> 13)).wrapping_mul(1_274_126_177);
    mixed ^ (mixed >> 16)
}

impl Cycle {
    pub(crate) fn rgb(self, [x, y, z]: [i32; 3]) -> [f32; 3] {
        let along = match self.scattered {
            true => i64::from(scatter(x, z) & 63) + i64::from(y),
            false => i64::from(x) + i64::from(y) + i64::from(z),
        };
        let every = i64::from(self.every.max(1));
        let at = along.div_euclid(every);
        let part = along.rem_euclid(every) as f32 / every as f32;
        let colour = |at: i64| channels(self.colours[(at & 3) as usize]);
        let (from, to) = (colour(at), colour(at + 1));
        let mixed: [f32; 3] = std::array::from_fn(|i| {
            let (from, to) = (from[i] as f32, to[i] as f32);
            (from + (to - from) * part).floor() / 255.0
        });
        let most = mixed.into_iter().fold(0.0, f32::max);
        let least = mixed.into_iter().fold(1.0, f32::min);
        let wanted = f32::from(self.saturation) / 100.0;
        if least >= most || (most - least) >= wanted * most {
            return mixed;
        }
        mixed.map(|c| most - (most - c) * wanted * most / (most - least))
    }

    pub(crate) fn anywhere(self) -> u32 {
        self.colours[0]
    }
}

/// From one colour to another by the block's `color`, a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stages {
    #[serde(deserialize_with = "hex")]
    from: u32,
    #[serde(deserialize_with = "hex")]
    to: u32,
    /// The highest number.
    last: u8,
}

impl Stages {
    pub(crate) fn rgb(self, block: &super::BlockStateData) -> [f32; 3] {
        let stage = block.properties().get("color");
        self.at(stage.and_then(|stage| stage.parse().ok()).unwrap_or(0))
    }

    fn at(self, stage: u32) -> [f32; 3] {
        let last = u32::from(self.last.max(1));
        let stage = stage.min(last);
        let (from, to) = (channels(self.from), channels(self.to));
        shares(std::array::from_fn(|i| {
            (from[i] * (last - stage) + to[i] * stage) / last
        }))
    }

    /// Its item's, half way.
    pub(crate) fn anywhere(self) -> u32 {
        let (from, to) = (channels(self.from), channels(self.to));
        let [r, g, b] = std::array::from_fn(|i| (from[i] + to[i]) / 2);
        r << 16 | g << 8 | b
    }
}

/// Hue, saturation and brightness that go by folded noise. In thousandths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoiseColour {
    octaves: u8,
    /// Blocks to one unit of the noise.
    scale: u16,
    /// The noise is taken this much higher.
    #[serde(default)]
    above: i16,
    times: i16,
    /// It folds back at both.
    low: i16,
    high: i16,
    /// Each a part that stays and one times the noise.
    hue: [i16; 2],
    saturation: [i16; 2],
    brightness: [i16; 2],
}

impl NoiseColour {
    fn folded(self, [x, y, z]: [i32; 3]) -> f32 {
        let part = |thousandths: i16| f32::from(thousandths) / 1000.0;
        let scale = f32::from(self.scale.max(1));
        let y = y.wrapping_add(i32::from(self.above));
        let noise: f32 = (1..=self.octaves.min(8))
            .map(|octave| {
                let along = |at: i32| (at as f32 + f32::from(octave) * scale) / scale;
                (simplex(along(x), along(y), along(z)) + 1.0) * 0.5
            })
            .sum();
        let wide = part(self.high) - part(self.low);
        if wide <= 0.0 {
            return part(self.low);
        }
        ((noise * part(self.times)) % (2.0 * wide) - wide).abs() + part(self.low)
    }

    pub(crate) fn rgb(self, at: [i32; 3]) -> [f32; 3] {
        let noise = self.folded(at);
        let of = |[stays, goes]: [i16; 2]| (f32::from(stays) + f32::from(goes) * noise) / 1000.0;
        let (hue, saturation, brightness) =
            (of(self.hue), of(self.saturation), of(self.brightness));
        [5.0, 3.0, 1.0].map(|offset| {
            let k = (offset + hue.rem_euclid(1.0) * 6.0) % 6.0;
            (brightness * (1.0 - saturation * k.min(4.0 - k).clamp(0.0, 1.0))).clamp(0.0, 1.0)
        })
    }

    pub(crate) fn anywhere(self) -> u32 {
        let [r, g, b] = self.rgb([0; 3]).map(|c| (c * 255.0).round() as u8);
        u32::from_be_bytes([0, r, g, b])
    }
}

/// Ken Perlin's permutation.
const PERLIN: [u8; 256] = [
    151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225, 140, 36, 103, 30, 69,
    142, 8, 99, 37, 240, 21, 10, 23, 190, 6, 148, 247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219,
    203, 117, 35, 11, 32, 57, 177, 33, 88, 237, 149, 56, 87, 174, 20, 125, 136, 171, 168, 68, 175,
    74, 165, 71, 134, 139, 48, 27, 166, 77, 146, 158, 231, 83, 111, 229, 122, 60, 211, 133, 230,
    220, 105, 92, 41, 55, 46, 245, 40, 244, 102, 143, 54, 65, 25, 63, 161, 1, 216, 80, 73, 209, 76,
    132, 187, 208, 89, 18, 169, 200, 196, 135, 130, 116, 188, 159, 86, 164, 100, 109, 198, 173,
    186, 3, 64, 52, 217, 226, 250, 124, 123, 5, 202, 38, 147, 118, 126, 255, 82, 85, 212, 207, 206,
    59, 227, 47, 16, 58, 17, 182, 189, 28, 42, 223, 183, 170, 213, 119, 248, 152, 2, 44, 154, 163,
    70, 221, 153, 101, 155, 167, 43, 172, 9, 129, 22, 39, 253, 19, 98, 108, 110, 79, 113, 224, 232,
    178, 185, 112, 104, 218, 246, 97, 228, 251, 34, 242, 193, 238, 210, 144, 12, 191, 179, 162,
    241, 81, 51, 145, 235, 249, 14, 239, 107, 49, 192, 214, 31, 181, 199, 106, 157, 184, 84, 204,
    176, 115, 121, 50, 45, 127, 4, 150, 254, 138, 236, 205, 93, 222, 114, 67, 29, 24, 72, 243, 141,
    128, 195, 78, 66, 215, 61, 156, 180,
];

/// Stefan Gustavson's simplex noise in three dimensions, -1 to 1.
fn simplex(x: f32, y: f32, z: f32) -> f32 {
    const UNSKEW: f32 = 1.0 / 6.0;
    let skew = (x + y + z) / 3.0;
    let cell = [x, y, z].map(|at| (at + skew).floor() as i32);
    let back = cell.iter().fold(0_i32, |sum, c| sum.wrapping_add(*c)) as f32 * UNSKEW;
    let first: [f32; 3] = std::array::from_fn(|i| [x, y, z][i] - (cell[i] as f32 - back));
    // The corners in the order of the axes, from the longest way in.
    let [x0, y0, z0] = first;
    let (second, third) = if x0 >= y0 {
        if y0 >= z0 {
            ([1, 0, 0], [1, 1, 0])
        } else if x0 >= z0 {
            ([1, 0, 0], [1, 0, 1])
        } else {
            ([0, 0, 1], [1, 0, 1])
        }
    } else if y0 < z0 {
        ([0, 0, 1], [0, 1, 1])
    } else if x0 < z0 {
        ([0, 1, 0], [0, 1, 1])
    } else {
        ([0, 1, 0], [1, 1, 0])
    };
    let hash = |at: i32| i32::from(PERLIN[(at & 255) as usize]);
    let corners = [
        ([0, 0, 0], 0.0),
        (second, 1.0),
        (third, 2.0),
        ([1, 1, 1], 3.0),
    ];
    let sum: f32 = corners
        .iter()
        .map(|&(corner, steps)| {
            let from: [f32; 3] =
                std::array::from_fn(|i| first[i] - corner[i] as f32 + steps * UNSKEW);
            let near = 0.6 - from.iter().map(|d| d * d).sum::<f32>();
            if near < 0.0 {
                return 0.0;
            }
            let [i, j, k] = std::array::from_fn(|i| (cell[i] & 255) + corner[i]);
            // One of a cube's twelve edges.
            let edge = hash(i + hash(j + hash(k))) % 12;
            let sign = |bit: i32| if edge & bit == 0 { 1.0 } else { -1.0 };
            let slope = match edge / 4 {
                0 => sign(1) * from[0] + sign(2) * from[1],
                1 => sign(1) * from[0] + sign(2) * from[2],
                _ => sign(1) * from[1] + sign(2) * from[2],
            };
            near * near * near * near * slope
        })
        .sum();
    32.0 * sum
}

/// What a mod does with the grass or the leaves of one of its biomes.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BiomeRule {
    /// The colour of this temperature and rain, mixed evenly with another.
    Climate {
        at: [f32; 2],
        #[serde(deserialize_with = "hex")]
        mixed: u32,
    },
    /// One colour where the biomes' noise is under a level, another elsewhere.
    Patches {
        under: f32,
        #[serde(deserialize_with = "hex")]
        colour: u32,
        #[serde(deserialize_with = "hex")]
        other: u32,
    },
    /// From one colour to another with the noise, which over a level counts
    /// for less.
    Blend {
        #[serde(deserialize_with = "hex")]
        from: u32,
        #[serde(deserialize_with = "hex")]
        to: u32,
        over: f64,
        times: f64,
    },
    /// Blue in rings around the middle of every 256 blocks, added to the
    /// biome's red and green.
    Rings,
}

impl BiomeRule {
    pub(crate) fn rgb(self, base: [f32; 3], map: &Colormap, x: i32, z: i32) -> [f32; 3] {
        match self {
            Self::Climate {
                at: [warm, wet],
                mixed,
            } => {
                let (own, mixed) = (channels(map.rgb(warm, wet)), channels(mixed));
                shares(std::array::from_fn(|i| ((own[i] & 0xFE) + mixed[i]) / 2))
            }
            Self::Patches {
                under,
                colour,
                other,
            } => {
                let low = biome_noise(x, z) < f64::from(under);
                int_to_rgb(if low { colour } else { other } as i32)
            }
            Self::Blend {
                from,
                to,
                over,
                times,
            } => {
                let noise = (biome_noise(x, z) + 1.0) / 2.0;
                let noise = if noise > over { noise * times } else { noise };
                let far = ((256.0 * noise) as u32).min(256);
                let (from, to) = (channels(from), channels(to));
                shares(std::array::from_fn(|i| {
                    (from[i] * (256 - far) + to[i] * far) >> 8
                }))
            }
            Self::Rings => [base[0], base[1], ring(x, z) as f32 / 255.0],
        }
    }
}

fn ring(x: i32, z: i32) -> i32 {
    // `Math.round`, half up.
    let middle = |at: i32, off: i32| {
        ((at.saturating_sub(8) as f32 / 256.0 + 0.5).floor() as i32).saturating_mul(256) + off
    };
    let (dx, dz) = (
        middle(x, 8).wrapping_sub(x) as f32,
        middle(z, -8).wrapping_sub(z) as f32,
    );
    let far = (dx * dx + dz * dz).sqrt() as i32 * 64 % 512;
    255 - if far > 255 { 511 - far } else { far }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiomeRules {
    #[serde(default)]
    pub grass: Option<BiomeRule>,
    #[serde(default)]
    pub foliage: Option<BiomeRule>,
}

static BIOMES: LazyLock<HashMap<String, BiomeRules>> = LazyLock::new(|| {
    crate::ui::pack_tooltips::sections::<HashMap<String, BiomeRules>>("biome_tints")
        .flatten()
        .collect()
});

pub fn of_biome(name: &str) -> BiomeRules {
    BIOMES.get(name).copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cycle_goes_round_four_colours() {
        let cycle: Cycle = serde_json::from_str(
            r##"{"colours": ["#f74da1", "#78b8ff", "#78ffa8", "#f33aff"], "every": 10}"##,
        )
        .unwrap();
        let first = shares([0xF7, 0x4D, 0xA1]);
        assert_eq!(cycle.rgb([0, 0, 0]), first);
        assert_eq!(cycle.rgb([30, 20, -10]), first);
        assert_eq!(cycle.rgb([0, -10, 0]), shares([0xF3, 0x3A, 0xFF]));
        // Half way: 247 to 120, 77 to 184, 161 to 255, each cut off.
        assert_eq!(cycle.rgb([2, 2, 1]), shares([183, 130, 208]));
        let strong = Cycle {
            saturation: 50,
            ..cycle
        };
        let [r, g, b] = strong.rgb([2, 2, 1]);
        assert!((r.min(g) - b * 0.5).abs() < 1e-5, "{r} {g} {b}");
    }

    #[test]
    fn stages_go_by_the_blocks_number() {
        let stages: Stages =
            serde_json::from_str(r##"{"from": "#ed5014", "to": "#ed9e14", "last": 7}"##).unwrap();
        assert_eq!(stages.at(0), shares([0xED, 0x50, 0x14]));
        assert_eq!(stages.at(4), shares([0xED, 124, 0x14]));
        assert_eq!(stages.at(99), shares([0xED, 0x9E, 0x14]));
    }

    #[test]
    fn a_ripple_goes_there_and_back() {
        let ripple = Ripple {
            steps: [[32, 16, 0], [0, 32, 16], [16, 0, 32]],
            from: 0x00_FF00,
            to: 0xFF_00FF,
        };
        let at = |x, y, z| ripple.rgb([x, y, z]).map(|c| (c * 255.0).round() as u32);
        assert_eq!(at(0, 0, 0), [0, 255, 0]);
        assert_eq!(at(4, 0, 0), [128, 255, 64]);
        assert_eq!(at(8, 0, 0), [255, 255, 128], "the red has turned back");
        assert_eq!(at(16, 0, 0), [0, 255, 255]);
        assert_eq!(at(-4, 0, 0), [127, 255, 63]);
    }

    /// What the real game gave near the middle of the world.
    #[test]
    fn noise_gives_the_recorded_colours() {
        let tints: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../modded/compat/twilightforest.json"
        ))
        .unwrap();
        let colour = |block: &str| {
            let rules = tints["tints"].as_array().unwrap();
            let rule = rules.iter().find(|rule| {
                rule["blocks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|b| b == block)
            });
            let noise: NoiseColour =
                serde_json::from_value(rule.unwrap()["color"]["noise"].clone()).unwrap();
            noise.anywhere()
        };
        assert_eq!(colour("aurora_block"), 0x00_FF66);
        assert_eq!(colour("aurora_pillar"), 0x73_E6A1);
        assert_eq!(colour("towerwood"), 0xDD_BA85);
    }

    #[test]
    fn rings_go_round_the_middle_of_each_region() {
        assert_eq!(ring(8, -8), 255);
        assert_eq!(ring(10, -8), 127);
        assert_eq!(ring(12, -8), 0);
        assert_eq!(ring(16, -8), 255);
        assert_eq!(ring(8 + 256, -8), 255);
    }

    #[test]
    fn the_mods_biomes_are_read() {
        let file: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../modded/compat/twilightforest.json"
        ))
        .unwrap();
        let rules: HashMap<String, BiomeRules> =
            serde_json::from_value(file["biome_tints"].clone()).unwrap();
        assert_eq!(rules.len(), 5);
        assert!(
            rules
                .values()
                .all(|r| r.grass.is_some() && r.foliage.is_some())
        );
    }
}
