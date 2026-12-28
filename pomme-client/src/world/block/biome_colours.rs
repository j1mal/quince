//! Biome colours of mods' own beside grass, leaves and water, such as the
//! Aether's grass. `biome_colours.json` of a client export has one table for
//! each, by biome; `tints.json` names them `biomes:<number>`.

use std::collections::HashMap;
use std::sync::LazyLock;

type Table = HashMap<String, String>;

/// A mod's biome colour, by its table's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BiomeColour(u16);

struct Colours {
    by_biome: HashMap<String, [f32; 3]>,
    /// What most biomes have, for one not listed and where none is at hand.
    usual: u32,
}

static COLOURS: LazyLock<Vec<Colours>> = LazyLock::new(|| {
    let tables = pomme_modpack::active().and_then(|pack| pack.optional_table("biome_colours"));
    read(tables.unwrap_or_default())
});

fn read(tables: Vec<Table>) -> Vec<Colours> {
    let table = |table: Table| {
        let colours = table.into_iter().filter_map(|(biome, colour)| {
            let rgb = u32::from_str_radix(colour.strip_prefix('#')?, 16).ok()?;
            Some((biome, rgb & 0xFF_FFFF))
        });
        let colours: Vec<_> = colours.collect();
        let mut counts = HashMap::new();
        for (_, rgb) in &colours {
            *counts.entry(*rgb).or_insert(0) += 1;
        }
        let usual = counts.into_iter().max_by_key(|&(rgb, count)| (count, rgb));
        Colours {
            by_biome: colours
                .into_iter()
                .map(|(biome, rgb)| (biome, channels(rgb)))
                .collect(),
            usual: usual.map_or(0xFF_FFFF, |(rgb, _)| rgb),
        }
    };
    tables.into_iter().map(table).collect()
}

fn channels(rgb: u32) -> [f32; 3] {
    let [_, r, g, b] = rgb.to_be_bytes();
    [r, g, b].map(|c| f32::from(c) / 255.0)
}

impl BiomeColour {
    /// `biomes:<number>`.
    pub(super) fn read(text: &str) -> Option<Self> {
        let number = text.strip_prefix("biomes:")?.parse().ok()?;
        Some(Self(number))
    }

    pub(crate) fn rgb(self, biome: &str) -> [f32; 3] {
        let own = COLOURS
            .get(usize::from(self.0))
            .and_then(|colours| colours.by_biome.get(biome));
        own.copied().unwrap_or_else(|| channels(self.anywhere()))
    }

    pub(crate) fn anywhere(self) -> u32 {
        COLOURS
            .get(usize::from(self.0))
            .map_or(0xFF_FFFF, |colours| colours.usual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_has_each_biomes_colour_and_the_usual_one() {
        let tables =
            r##"[{"a:x": "#102030", "a:y": "#b1ffcb", "a:z": "#b1ffcb", "a:bad": "blue"}]"##;
        let tables = read(serde_json::from_str(tables).unwrap());
        assert_eq!(tables[0].usual, 0xB1_FFCB);
        assert_eq!(tables[0].by_biome["a:x"], channels(0x10_2030));
        assert!(!tables[0].by_biome.contains_key("a:bad"));
    }

    #[test]
    fn an_unknown_table_leaves_the_texture_as_it_is() {
        assert_eq!(BiomeColour::read("biomes:x"), None);
        let none = BiomeColour::read("biomes:9").unwrap();
        assert_eq!(none.rgb("a:x"), [1.0; 3]);
    }
}
