//! Mods' textures at the end of a kind's vanilla ones. How many of those
//! there are depends on the assets, so a modded texture is numbered from the
//! pool's end.

const MODDED: u32 = 1 << 31;

/// The variant drawing the texture `back` places before the last.
pub fn from_end(back: usize) -> u32 {
    MODDED | (back as u32 & !MODDED)
}

/// Where `variant`'s texture is in a pool of `len`; the last, or the first
/// for a modded one, when it holds no such texture.
pub fn index(variant: u32, len: usize) -> usize {
    let last = len.saturating_sub(1);
    if variant & MODDED == 0 {
        (variant as usize).min(last)
    } else {
        last.saturating_sub((variant & !MODDED) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modded_textures_count_from_the_end() {
        assert_eq!([0, 2, 9].map(|variant| index(variant, 4)), [0, 2, 3]);
        assert_eq!([0, 1, 9].map(|back| index(from_end(back), 4)), [3, 2, 0]);
        assert_eq!(index(0, 0), 0);
        assert_eq!(index(from_end(0), 0), 0);
    }
}
