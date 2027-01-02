//! Serene Seasons and mods like it: the time of year colours grass and leaves
//! and cools the biomes. The server says how far the year is; how each part
//! of it looks is `seasons` in `modded/compat/<mod>.json`. A biome's colours
//! become overrides of its climate, so everything tinted by it follows.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use pomme_protocol::codec::Reader;
use serde::Deserialize;

use super::block::render_assets::Tint;
use super::calendar::{Kind, show};
use crate::net::NetworkEvent;
use crate::renderer::chunk::mesher::{
    BiomeClimate, Colormap, GrassColorModifier, SWAMP_GRASS, foliage_color, grass_color, int_to_rgb,
};

/// `FoliageColor.getBirchColor`.
const BIRCH: u32 = 0x80_A755;
/// How much of its own colour a lesser changing biome keeps.
const LESSER: f32 = 0.75;
/// The warmest biome that seasons cool.
const COOLED: f32 = 0.8;
const MAX_CHANNEL: usize = 256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Year {
    channel: String,
    number: u8,
    dimensions: Vec<String>,
    /// Biome tags.
    unchanged: String,
    lesser: String,
    tropical: String,
    /// The properties a calendar shows the year by.
    calendar: Option<super::calendar::Names>,
    /// How long each of `looks` lasts.
    ticks: i32,
    looks: Vec<Look>,
    tropical_looks: Vec<Look>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Look {
    name: String,
    /// Colours laid over the biome's; none for leaving them.
    #[serde(default, deserialize_with = "hex")]
    grass: Option<u32>,
    #[serde(default = "one")]
    grass_saturation: f32,
    #[serde(default, deserialize_with = "hex")]
    foliage: Option<u32>,
    #[serde(default = "one")]
    foliage_saturation: f32,
    #[serde(deserialize_with = "hex")]
    birch: Option<u32>,
    #[serde(default)]
    temperature: f32,
    /// Whether it rains, whatever the biome says.
    #[serde(default)]
    rain: Option<bool>,
}

fn one() -> f32 {
    1.0
}

fn hex<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<u32>, D::Error> {
    let text = String::deserialize(de)?;
    u32::from_str_radix(&text, 16)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

static YEAR: LazyLock<Option<Year>> = LazyLock::new(|| {
    let pack = pomme_modpack::active()?;
    let (_, json) = crate::compat::FILES
        .iter()
        .find(|(name, json)| pack.has_mod(name) && json.contains("\"seasons\""))?;
    read(json)
});

fn read(json: &str) -> Option<Year> {
    #[derive(Deserialize)]
    struct File {
        seasons: Year,
    }
    serde_json::from_str::<File>(json)
        .inspect_err(|error| tracing::error!("Seasons: {error}"))
        .ok()
        .map(|file| file.seasons)
        .filter(|year| year.ticks > 0 && year.looks.len() == 12 && year.tropical_looks.len() == 6)
}

/// Birch leaves have one colour everywhere, except where seasons change it:
/// there it's the climate's colour for dry leaves, which 1.20.1 has no blocks
/// for.
pub fn birch_tint() -> Tint {
    if YEAR.is_some() {
        Tint::DryFoliage
    } else {
        Tint::Constant(BIRCH)
    }
}

/// The names a calendar's pictures go by, if there is one.
pub fn calendar() -> Option<&'static super::calendar::Names> {
    YEAR.as_ref()?.calendar.as_ref()
}

#[derive(Debug, PartialEq)]
pub enum Message {
    /// The biomes in each biome tag.
    Tags(HashMap<String, Vec<u32>>),
    /// How far a dimension's year is.
    Time(String, i32),
}

/// The biome tags of an `update_tags`, when there are seasons.
pub fn tags(biomes: impl Iterator<Item = (String, Vec<u32>)>) -> Option<NetworkEvent> {
    let year = YEAR.as_ref()?;
    let known = [&year.unchanged, &year.lesser, &year.tropical];
    let tags = biomes.filter(|(name, _)| known.contains(&name)).collect();
    Some(NetworkEvent::Seasons(Message::Tags(tags)))
}

/// The event for a `custom_payload`, if it's the time of year.
pub fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    let time = time(YEAR.as_ref()?, payload)?;
    Some(time.map(NetworkEvent::Seasons))
}

fn time(year: &Year, payload: &[u8]) -> Option<Result<Message, String>> {
    let mut data = Reader::new(payload);
    if data.utf(MAX_CHANNEL).ok()? != year.channel || data.u8().ok()? != year.number {
        return None;
    }
    let mut read = || {
        let dimension = data.utf(MAX_CHANNEL)?.to_owned();
        Ok(Message::Time(dimension, data.i32()?))
    };
    Some(read().map_err(|error: pomme_protocol::codec::DecodeError| error.to_string()))
}

#[derive(Default)]
pub struct Seasons {
    /// The climates as the server sent them.
    base: HashMap<u32, BiomeClimate>,
    unchanged: HashSet<u32>,
    lesser: HashSet<u32>,
    tropical: HashSet<u32>,
    times: HashMap<String, i32>,
    /// The part of the year last shown, `None` outside of seasons.
    shown: Option<Option<usize>>,
}

impl Seasons {
    pub fn set_climates(&mut self, climates: &HashMap<u32, BiomeClimate>) {
        self.base.clone_from(climates);
        self.shown = None;
    }

    pub fn apply(&mut self, message: Message) {
        match message {
            Message::Tags(mut tags) => {
                let Some(year) = YEAR.as_ref() else {
                    return;
                };
                let mut take = |name| tags.remove(name).unwrap_or_default().into_iter().collect();
                self.unchanged = take(&year.unchanged);
                self.lesser = take(&year.lesser);
                self.tropical = take(&year.tropical);
                self.shown = None;
            }
            Message::Time(dimension, ticks) => {
                // Only the dimensions with seasons are of interest.
                if YEAR
                    .as_ref()
                    .is_some_and(|year| year.dimensions.contains(&dimension))
                {
                    self.times.insert(dimension, ticks);
                }
            }
        }
    }

    /// Has calendars show the year as it is in `biome`.
    pub fn show_calendar(&self, dimension: &str, biome: impl FnOnce() -> u32) {
        let Some(year) = YEAR.as_ref().filter(|year| year.calendar.is_some()) else {
            return;
        };
        let kind = if !year.dimensions.iter().any(|known| known == dimension) {
            Kind::None
        } else if self.tropical.contains(&biome()) {
            Kind::Tropical
        } else {
            Kind::Standard
        };
        let ticks = self.times.get(dimension).copied().unwrap_or(0).max(0);
        let whole = f64::from(year.ticks) * year.looks.len() as f64;
        show(kind, (f64::from(ticks) / whole) as f32);
    }

    /// The climates to show in `dimension`, when they changed.
    pub fn update(
        &mut self,
        dimension: &str,
        grass: &Colormap,
        foliage: &Colormap,
    ) -> Option<HashMap<u32, BiomeClimate>> {
        let year = YEAR.as_ref()?;
        if self.base.is_empty() || dimension.is_empty() {
            return None;
        }
        let part = year
            .dimensions
            .iter()
            .any(|known| known == dimension)
            .then(|| {
                let ticks = self.times.get(dimension).copied().unwrap_or(0);
                (ticks.max(0) / year.ticks) as usize
            });
        if self.shown == Some(part) {
            return None;
        }
        self.shown = Some(part);
        if let Some(part) = part {
            tracing::info!("Season: {}", year.looks[part % year.looks.len()].name);
        }
        Some(self.climates(year, part, grass, foliage))
    }

    fn climates(
        &self,
        year: &Year,
        part: Option<usize>,
        grass: &Colormap,
        foliage: &Colormap,
    ) -> HashMap<u32, BiomeClimate> {
        let climates = self.base.iter().map(|(&biome, climate)| {
            let mut climate = *climate;
            climate.dry_foliage_color_override = Some(int_to_rgb(BIRCH as i32));
            let Some(part) = part else {
                return (biome, climate);
            };
            let tropical = self.tropical.contains(&biome);
            let look = if tropical {
                // The year's twelve parts, in pairs from the dry season on.
                &year.tropical_looks[((part % year.looks.len() + 11) / 2 + 5) % 6]
            } else {
                &year.looks[part % year.looks.len()]
            };
            // Of a biome that keeps its colours too.
            climate.has_precipitation = look.rain.unwrap_or(climate.has_precipitation);
            if self.unchanged.contains(&biome) {
                return (biome, climate);
            }
            let lesser = self.lesser.contains(&biome);
            let on_grass = |own| blend(own, look.grass, look.grass_saturation, lesser);
            let (own_grass, modifier) = match climate.grass_color_modifier {
                GrassColorModifier::Swamp => {
                    let [own, patch] = SWAMP_GRASS;
                    (own, GrassColorModifier::SwampPatches(on_grass(patch)))
                }
                _ => (grass_color(&climate, grass, 0, 0), GrassColorModifier::None),
            };
            climate.grass_color_modifier = modifier;
            climate.grass_color_override = Some(on_grass(own_grass));
            climate.foliage_color_override = Some(blend(
                foliage_color(&climate, foliage, 0, 0),
                look.foliage,
                look.foliage_saturation,
                lesser,
            ));
            climate.foliage_rule = None;
            if let Some(birch) = look.birch {
                let birch = if lesser { mix(birch, BIRCH) } else { birch };
                climate.dry_foliage_color_override = Some(int_to_rgb(birch as i32));
            }
            if !tropical && climate.temperature <= COOLED {
                climate.temperature = (climate.temperature + look.temperature).clamp(-0.5, 2.0);
            }
            (biome, climate)
        });
        climates.collect()
    }
}

/// `over` laid over a biome's colour as a picture editor's overlay does, then
/// made less colourful.
fn blend(own: [f32; 3], over: Option<u32>, saturation: f32, lesser: bool) -> [f32; 3] {
    let own = own.map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u32);
    let mut color = match over {
        Some(over) => {
            let over = channels(over);
            std::array::from_fn(|i| overlay(own[i], over[i]))
        }
        None => own,
    };
    if lesser {
        color = std::array::from_fn(|i| mix_channel(color[i], own[i]));
    }
    let brightest = color.into_iter().max().unwrap_or(0) as f32;
    color.map(|c| {
        let faded = brightest - (brightest - c as f32) * saturation;
        faded.round().clamp(0.0, 255.0) / 255.0
    })
}

fn overlay(own: u32, over: u32) -> u32 {
    let product = |a: u32, b: u32| (a as f32 / 255.0 * (b as f32 / 255.0) * 255.0) as u32;
    if own < 128 {
        product(2 * own, over)
    } else {
        255 - product(2 * (255 - own), 255 - over)
    }
}

fn mix(color: u32, own: u32) -> u32 {
    let (color, own) = (channels(color), channels(own));
    (0..3).fold(0, |sum, i| sum << 8 | mix_channel(color[i], own[i]))
}

fn mix_channel(color: u32, own: u32) -> u32 {
    (color as f32 * (1.0 - LESSER) + own as f32 * LESSER) as u32
}

fn channels(rgb: u32) -> [u32; 3] {
    [rgb >> 16 & 255, rgb >> 8 & 255, rgb & 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn year() -> Year {
        read(include_str!("../../../modded/compat/sereneseasons.json")).unwrap()
    }

    #[test]
    fn spring_grass_is_the_colour_the_real_client_shows() {
        // Plains with the pack's colormap; read off the real client's map.
        let own = int_to_rgb(0x80_AC33);
        let look = &year().looks[0];
        let shown = blend(own, look.grass, look.grass_saturation, false);
        let shown = shown.map(|c| (c * 255.0).round() as i32);
        for (shown, real) in shown.into_iter().zip([133, 182, 72]) {
            assert!((shown - real).abs() <= 10, "{shown} for {real}");
        }
    }

    #[test]
    fn only_the_seasons_message_is_read() {
        let year = year();
        let mut payload = Vec::new();
        pomme_protocol::wire::write_utf(&mut payload, &year.channel);
        payload.push(year.number);
        pomme_protocol::wire::write_utf(&mut payload, "minecraft:overworld");
        payload.extend(200_000i32.to_be_bytes());
        let read = time(&year, &payload);
        let time_of = Message::Time("minecraft:overworld".to_owned(), 200_000);
        assert_eq!(read, Some(Ok(time_of)));
        payload.pop();
        assert!(time(&year, &payload).is_some_and(|read| read.is_err()));
        assert!(time(&year, b"\x05other\x00").is_none());
    }

    #[test]
    fn a_winter_biome_gets_snow_and_a_hot_one_does_not() {
        let year = year();
        let climate = |temperature| BiomeClimate {
            temperature,
            ..BiomeClimate::default()
        };
        let seasons = Seasons {
            base: HashMap::from([(1, climate(0.7)), (2, climate(0.95)), (3, climate(0.7))]),
            unchanged: HashSet::from([3]),
            ..Seasons::default()
        };
        let map = Colormap::fallback();
        let winter = seasons.climates(&year, Some(10), &map, &map);
        assert!(winter[&1].temperature < 0.15);
        assert_eq!(winter[&2].temperature, 0.95);
        assert_eq!(winter[&3].temperature, 0.7);
        assert!(winter[&3].grass_color_override.is_none());
        let elsewhere = seasons.climates(&year, None, &map, &map);
        assert!(elsewhere[&1].grass_color_override.is_none());
    }

    #[test]
    fn a_swamp_keeps_its_two_greens() {
        let swamp = BiomeClimate {
            grass_color_modifier: GrassColorModifier::Swamp,
            ..BiomeClimate::default()
        };
        let seasons = Seasons {
            base: HashMap::from([(1, swamp)]),
            lesser: HashSet::from([1]),
            ..Seasons::default()
        };
        let map = Colormap::fallback();
        let shown = seasons.climates(&year(), Some(7), &map, &map)[&1];
        let mut greens: Vec<[u8; 3]> = (0..200)
            .map(|x| grass_color(&shown, &map, x, 0).map(|c| (c * 255.0).round() as u8))
            .collect();
        greens.sort();
        greens.dedup();
        assert_eq!(greens.len(), 2);
        assert!(!greens.contains(&[0x6A, 0x70, 0x39]));
    }

    #[test]
    fn the_tropics_have_a_month_without_rain_and_one_of_rain() {
        let dry = BiomeClimate {
            has_precipitation: false,
            ..BiomeClimate::default()
        };
        let seasons = Seasons {
            // Jungle, desert, warm ocean, plains.
            base: HashMap::from([
                (1, BiomeClimate::default()),
                (2, dry),
                (3, BiomeClimate::default()),
                (4, BiomeClimate::default()),
            ]),
            tropical: HashSet::from([1, 2, 3]),
            unchanged: HashSet::from([3]),
            ..Seasons::default()
        };
        let map = Colormap::fallback();
        let rains = |part| {
            let shown = seasons.climates(&year(), part, &map, &map);
            [1, 2, 3, 4].map(|biome| shown[&biome].has_precipitation)
        };
        // Late summer and early autumn; late winter and early spring.
        assert_eq!(rains(Some(5)), [false, false, false, true]);
        assert_eq!(rains(Some(6)), [false, false, false, true]);
        assert_eq!(rains(Some(11)), [true; 4]);
        assert_eq!(rains(Some(0)), [true; 4]);
        assert_eq!(rains(Some(3)), [true, false, true, true]);
        assert_eq!(rains(None), [true, false, true, true]);
    }
}
