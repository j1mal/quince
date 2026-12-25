//! How 1.20.1 makes the smaller sizes of block pictures, for the packs made
//! for it. The newest game keeps as many holes in leaves far away as close up;
//! 1.20.1's grow together, and a forest on the horizon is solid.

use crate::renderer::util;

/// Whose rules the pack's client follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OldMips {
    Vanilla,
    /// Sodium for Forge: its own mixing, and only what is nearly clear is left
    /// out when drawing.
    Embeddium,
}

pub fn active() -> Option<OldMips> {
    pomme_modpack::active()?;
    let embeddium = crate::ui::pack_tooltips::client_has_mod("embeddium");
    Some(if embeddium {
        OldMips::Embeddium
    } else {
        OldMips::Vanilla
    })
}

/// The alpha under which a block's texel isn't drawn.
pub fn alpha_cutoff() -> f32 {
    match active() {
        Some(OldMips::Embeddium) => 0.1,
        Some(OldMips::Vanilla) | None => 0.5,
    }
}

impl OldMips {
    /// `picture` and its halves, `levels` of them. `name` is the texture's.
    pub fn levels(
        self,
        mut picture: Vec<u8>,
        (mut width, mut height): (u32, u32),
        levels: u32,
        name: &str,
    ) -> Vec<Vec<u8>> {
        let holes = picture.as_chunks::<4>().0.iter().any(|texel| texel[3] == 0);
        if self == Self::Embeddium && levels > 0 && !name.contains("leaves") {
            fill_clear(&mut picture);
        }
        let mut all = vec![picture];
        for _ in 0..levels {
            let from = &all[all.len() - 1];
            // Forge lets any size through, down to a single texel.
            let (w, h) = ((width >> 1).max(1), (height >> 1).max(1));
            let mut next = vec![0; util::rgba_len(w, h)];
            for y in 0..h {
                for x in 0..w {
                    let at = |dx: u32, dy: u32| {
                        let i = util::rgba_offset(
                            (x * 2 + dx).min(width - 1),
                            (y * 2 + dy).min(height - 1),
                            width,
                        );
                        [from[i], from[i + 1], from[i + 2], from[i + 3]]
                    };
                    let four = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                    let texel = match self {
                        Self::Vanilla => blend(four, holes),
                        Self::Embeddium => mix(mix(four[0], four[1]), mix(four[2], four[3])),
                    };
                    let i = util::rgba_offset(x, y, w);
                    next[i..i + 4].copy_from_slice(&texel);
                }
            }
            all.push(next);
            (width, height) = (w, h);
        }
        all
    }
}

/// The game's own: every channel, alpha too, averaged on a curve that favours
/// the higher values.
fn blend(four: [[u8; 4]; 4], holes: bool) -> [u8; 4] {
    let mut texel: [u8; 4] = std::array::from_fn(|channel| {
        let sum: f64 = four
            .iter()
            .filter(|texel| !holes || texel[3] != 0)
            .map(|texel| (f64::from(texel[channel]) / 255.0).powf(2.2))
            .sum();
        // The sum of four whole ones may fall just short of 255.
        ((sum / 4.0).powf(1.0 / 2.2) * 255.0 + 1e-6) as u8
    });
    if holes && texel[3] < 96 {
        texel[3] = 0;
    }
    texel
}

/// Embeddium's, two at a time: colours weighed by alpha, and next to a clear
/// texel a quarter of the alpha stays.
fn mix(a: [u8; 4], b: [u8; 4]) -> [u8; 4] {
    let (alpha_a, alpha_b) = (a[3], b[3]);
    let (weight_a, weight_b, alpha) = match (alpha_a, alpha_b) {
        (x, y) if x == y => (0.5, 0.5, x),
        (0, y) => return [b[0], b[1], b[2], y >> 2],
        (x, 0) => return [a[0], a[1], a[2], x >> 2],
        (x, y) => {
            let sum = f32::from(x) + f32::from(y);
            (
                f32::from(x) / sum,
                f32::from(y) / sum,
                ((u16::from(x) + u16::from(y)) / 2) as u8,
            )
        }
    };
    let channel = |i: usize| to_srgb(to_linear(a[i]) * weight_a + to_linear(b[i]) * weight_b);
    [channel(0), channel(1), channel(2), alpha]
}

/// Gives the clear texels the picture's average colour.
fn fill_clear(picture: &mut [u8]) {
    let mut sums = [0.0f32; 3];
    let mut weight = 0.0f32;
    for texel in picture.as_chunks::<4>().0.iter().filter(|t| t[3] != 0) {
        let alpha = f32::from(texel[3]);
        for (sum, &channel) in sums.iter_mut().zip(texel) {
            *sum += to_linear(channel) * alpha;
        }
        weight += alpha;
    }
    if weight == 0.0 {
        return;
    }
    let [r, g, b] = sums.map(|sum| to_srgb(sum / weight));
    for texel in picture
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .filter(|t| t[3] == 0)
    {
        *texel = [r, g, b, 0];
    }
}

fn to_linear(channel: u8) -> f32 {
    static TABLE: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let x = i as f32 / 255.0;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        })
    })[usize::from(channel)]
}

fn to_srgb(linear: f32) -> u8 {
    let x = if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    (x * 255.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAF: [u8; 4] = [100, 120, 80, 255];
    const CLEAR: [u8; 4] = [0; 4];

    #[test]
    fn vanilla_closes_holes_with_distance() {
        // One solid texel in four is still over the half that is drawn.
        let texel = blend([LEAF, CLEAR, CLEAR, CLEAR], true);
        assert_eq!(texel[3], 135);
        assert_eq!(blend([LEAF; 4], true)[3], 255);
        assert_eq!(blend([[9, 9, 9, 100], CLEAR, CLEAR, CLEAR], true)[3], 0);
    }

    #[test]
    fn embeddium_keeps_a_quarter_next_to_a_hole() {
        assert_eq!(mix(LEAF, CLEAR), [100, 120, 80, 63]);
        assert_eq!(mix(CLEAR, LEAF), [100, 120, 80, 63]);
        assert_eq!(mix(LEAF, LEAF), LEAF);
        assert_eq!(
            mix([0, 0, 0, 255], [255, 255, 255, 255]),
            [188, 188, 188, 255]
        );
    }

    #[test]
    fn any_size_halves_down_to_one_texel() {
        for old in [OldMips::Vanilla, OldMips::Embeddium] {
            let levels = old.levels(LEAF.repeat(12 * 10), (12, 10), 4, "plant");
            let sizes: Vec<usize> = levels.iter().map(|level| level.len() / 4).collect();
            assert_eq!(sizes, [120, 30, 6, 1, 1]);
            assert_eq!(levels[4][3], 255);
        }
    }

    #[test]
    fn levels_halve_and_fill_all_but_leaves() {
        let picture = [LEAF, CLEAR, LEAF, LEAF].concat();
        for old in [OldMips::Vanilla, OldMips::Embeddium] {
            let levels = old.levels(picture.clone(), (2, 2), 1, "oak_leaves");
            assert_eq!(levels.len(), 2);
            assert_eq!(levels[0], picture);
            assert_eq!(levels[1].len(), 4);
        }
        let grate = OldMips::Embeddium.levels(picture, (2, 2), 1, "grate");
        assert_eq!(grate[0][4..8], [100, 120, 80, 0]);
    }
}
