//! Waystones' marks on the maps, as Xaero's makes them: every waystone the
//! player knows, in a colour of its own.

use super::points::{Look, Point};
use crate::net::waystones::{Known, Waystone};
use crate::ui::common::rgb;

/// `WaypointColor`, in its order, the last five being those of dyed text.
const COLORS: [u32; 21] = [
    0x00_0000, 0x00_00AA, 0x00_AA00, 0x00_AAAA, 0xAA_0000, 0xAA_00AA, 0xFF_AA00, 0xAA_AAAA,
    0x55_5555, 0x55_55FF, 0x55_FF55, 0x55_FFFF, 0xFF_0000, 0xFF_55FF, 0xFF_FF55, 0xFF_FFFF,
    0xFF_00FF, 0x9A_C0CD, 0xBF_FF00, 0xFF_69B4, 0x8B_4513,
];

fn mark(waystone: &Waystone) -> Point {
    let name = if waystone.name.is_empty() {
        crate::lang::translate("gui.xaero_default_waystone_name").unwrap_or("Waystone")
    } else {
        &waystone.name
    };
    let (x, y, z) = waystone.at;
    let color = (waystone.id as u32 & 0x7FFF_FFFF) as usize % COLORS.len();
    let [r, g, b, _] = rgb(COLORS[color]);
    Point {
        at: [x, y, z],
        name: name.to_owned(),
        color: 0,
        death: false,
        hidden: false,
        look: Some(Look {
            rgb: [r, g, b],
            letter: None,
        }),
    }
}

pub fn marks(known: &Known, dimension: &str) -> Vec<Point> {
    known.of(dimension).map(mark).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waystone_has_its_own_colour() {
        let rgb = |id: u128| COLORS[(id as u32 & 0x7FFF_FFFF) as usize % COLORS.len()];
        assert_eq!(rgb(6), 0xFF_AA00);
        // Only the last 31 bits count.
        assert_eq!(rgb(6 | 1 << 31 | 1 << 90), 0xFF_AA00);
    }
}
