//! What the server told of maps (`MapItemSavedData`), by their number.

use std::collections::HashMap;

use pomme_item::ItemStackData;
use pomme_registry::builtin::DataComponentKind;

use super::map_tints::{TintUpdate, Tints};

/// A map's side in texels.
pub const SIDE: usize = 128;
/// The least recently told ones are dropped past this many.
const MOST: usize = 2048;

/// `MapDecoration`: a place on the map, in half texels from its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marker {
    /// Into [`MARKERS`].
    pub kind: u32,
    pub x: i8,
    pub y: i8,
    /// In sixteenths of a turn.
    pub turn: i8,
}

/// The markers' pictures by number, and whether a map in a frame shows them.
pub const MARKERS: [(&str, bool); 35] = [
    ("player", false),
    ("frame", true),
    ("red_marker", false),
    ("blue_marker", false),
    ("target_x", true),
    ("target_point", true),
    ("player_off_map", false),
    ("player_off_limits", false),
    ("woodland_mansion", true),
    ("ocean_monument", true),
    ("white_banner", true),
    ("orange_banner", true),
    ("magenta_banner", true),
    ("light_blue_banner", true),
    ("yellow_banner", true),
    ("lime_banner", true),
    ("pink_banner", true),
    ("gray_banner", true),
    ("light_gray_banner", true),
    ("cyan_banner", true),
    ("purple_banner", true),
    ("blue_banner", true),
    ("brown_banner", true),
    ("green_banner", true),
    ("red_banner", true),
    ("black_banner", true),
    ("red_x", true),
    ("desert_village", true),
    ("plains_village", true),
    ("savanna_village", true),
    ("snowy_village", true),
    ("taiga_village", true),
    ("jungle_temple", true),
    ("swamp_hut", true),
    ("trial_chambers", true),
];

/// `MapColor.MATERIAL_COLORS`.
const COLORS: [u32; 62] = [
    0, 8368696, 16247203, 13092807, 16711680, 10526975, 10987431, 31744, 16777215, 10791096,
    9923917, 7368816, 4210943, 9402184, 16776437, 14188339, 11685080, 6724056, 15066419, 8375321,
    15892389, 5000268, 10066329, 5013401, 8339378, 3361970, 6704179, 6717235, 10040115, 1644825,
    16445005, 6085589, 4882687, 55610, 8476209, 7340544, 13742497, 10441252, 9787244, 7367818,
    12223780, 6780213, 10505550, 3746083, 8874850, 5725276, 8014168, 4996700, 4993571, 5001770,
    9321518, 2430480, 12398641, 9715553, 6035741, 1474182, 3837580, 5647422, 1356933, 6579300,
    14200723, 8365974,
];

/// `DyeColor.getMapColor`'s colour, but white's: the dyes are in order.
pub(super) fn dye_color(dye: u8) -> u32 {
    let orange = 15;
    COLORS[orange + usize::from(dye.clamp(1, 15)) - 1]
}

/// `MapColor.getColorFromPackedId`, as RGBA.
fn rgba(packed: u8) -> [u8; 4] {
    let shade = [180, 220, 255, 135][usize::from(packed & 3)];
    match COLORS.get(usize::from(packed >> 2)) {
        None | Some(0) => [0; 4],
        Some(color) => {
            let [_, r, g, b] = color.to_be_bytes();
            let [r, g, b] = [r, g, b].map(|part| (u32::from(part) * shade / 255) as u8);
            [r, g, b, 255]
        }
    }
}

/// `MapItemSavedData.MapPatch`: a rectangle of a map, row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    at: [usize; 2],
    width: usize,
    colors: Vec<u8>,
}

impl Patch {
    /// None if it isn't within a map or `colors` aren't as many.
    pub fn new(at: [u8; 2], size: [u8; 2], colors: &[u8]) -> Option<Self> {
        let [at, size] = [at, size].map(|pair| pair.map(usize::from));
        let fits = (0..2).all(|i| at[i] + size[i] <= SIDE);
        (fits && size[0] > 0 && size[0] * size[1] == colors.len()).then(|| Self {
            at,
            width: size[0],
            colors: colors.to_vec(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapUpdate {
    pub id: i32,
    /// All of them, if they changed.
    pub markers: Option<Vec<Marker>>,
    pub patch: Option<Patch>,
    pub tints: Option<TintUpdate>,
}

pub struct Map {
    colors: Vec<u8>,
    tints: Option<Box<Tints>>,
    pub markers: Vec<Marker>,
    /// No two pictures have the same.
    pub version: u64,
    told: u64,
}

impl Map {
    pub fn rgba(&self) -> Vec<u8> {
        let plain = self.colors.iter().flat_map(|&color| rgba(color));
        let mut picture: Vec<u8> = plain.collect();
        if let Some(tints) = &self.tints {
            tints.apply(&self.colors, &mut picture, rgba);
        }
        picture
    }
}

#[derive(Default)]
pub struct Maps {
    maps: HashMap<i32, Map>,
    clock: u64,
}

impl Maps {
    pub fn get(&self, id: i32) -> Option<&Map> {
        self.maps.get(&id)
    }

    /// `tint` is the colour of a block in a biome.
    pub fn update(&mut self, update: MapUpdate, tint: impl Fn(&str, &str) -> [f32; 3]) {
        if self.maps.len() >= MOST && !self.maps.contains_key(&update.id) {
            let oldest = self.maps.iter().min_by_key(|(_, map)| map.told);
            if let Some(oldest) = oldest.map(|(&id, _)| id) {
                self.maps.remove(&oldest);
            }
        }
        self.clock += 1;
        let map = self.maps.entry(update.id).or_insert_with(|| Map {
            colors: vec![0; SIDE * SIDE],
            tints: None,
            markers: Vec::new(),
            version: self.clock,
            told: 0,
        });
        map.told = self.clock;
        if let Some(markers) = update.markers {
            map.markers = markers;
        }
        if let Some(patch) = update.patch {
            for (row, colors) in patch.colors.chunks_exact(patch.width).enumerate() {
                let start = (patch.at[1] + row) * SIDE + patch.at[0];
                map.colors[start..start + patch.width].copy_from_slice(colors);
            }
            map.version = self.clock;
        }
        if let Some(tints) = update.tints {
            map.tints.get_or_insert_default().update(tints, tint);
            map.version = self.clock;
        }
    }
}

impl Maps {
    /// The biomes have other colours, as with a season.
    pub fn recolor(&mut self, tint: impl Fn(&str, &str) -> [f32; 3]) {
        for map in self.maps.values_mut() {
            if let Some(tints) = &mut map.tints {
                tints.recolor(&tint);
                self.clock += 1;
                map.version = self.clock;
            }
        }
    }
}

/// `MapItem.getMapId`, of a filled map alone.
pub fn id_of(stack: &ItemStackData) -> Option<i32> {
    if stack.kind != pomme_registry::builtin::ItemKind::FilledMap {
        return None;
    }
    let mut value =
        pomme_protocol::codec::Reader::new(stack.component_bytes(DataComponentKind::MapId)?);
    value.var_i32().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str, _: &str) -> [f32; 3] {
        [1.0; 3]
    }

    fn patch(id: i32, at: [u8; 2], size: [u8; 2], colors: &[u8]) -> MapUpdate {
        MapUpdate {
            id,
            markers: None,
            patch: Patch::new(at, size, colors),
            tints: None,
        }
    }

    #[test]
    fn parts_add_up_to_a_picture() {
        let mut maps = Maps::default();
        maps.update(patch(3, [1, 2], [2, 2], &[4, 5, 6, 7]), none);
        let first = maps.get(3).unwrap().version;
        maps.update(patch(3, [2, 3], [1, 1], &[34]), none);
        let map = maps.get(3).unwrap();
        assert_ne!(map.version, first);
        let picture = map.rgba();
        let texel = |x: usize, z: usize| &picture[(z * SIDE + x) * 4..][..4];
        assert_eq!(texel(0, 0), [0; 4]);
        // Grass at 180, 220 and 255 of 255; snow at 255.
        assert_eq!(texel(1, 2), [89, 125, 39, 255]);
        assert_eq!(texel(2, 2), [109, 153, 48, 255]);
        assert_eq!(texel(1, 3), [127, 178, 56, 255]);
        assert_eq!(texel(2, 3), [255, 255, 255, 255]);
        assert_eq!(rgba(255), [0; 4], "a colour there isn't");
    }

    #[test]
    fn markers_alone_leave_the_picture() {
        let mut maps = Maps::default();
        maps.update(patch(1, [0, 0], [1, 1], &[4]), none);
        let version = maps.get(1).unwrap().version;
        let marker = Marker {
            kind: 0,
            x: 1,
            y: 2,
            turn: 3,
        };
        maps.update(
            MapUpdate {
                id: 1,
                markers: Some(vec![marker]),
                patch: None,
                tints: None,
            },
            none,
        );
        let map = maps.get(1).unwrap();
        assert_eq!(
            (map.version, map.markers.as_slice()),
            (version, &[marker][..])
        );
    }

    #[test]
    fn the_oldest_maps_make_room() {
        let mut maps = Maps::default();
        for id in 0..=MOST as i32 {
            maps.update(patch(id, [0, 0], [1, 1], &[4]), none);
        }
        assert_eq!(maps.maps.len(), MOST);
        assert!(maps.get(0).is_none() && maps.get(1).is_some());
    }
}
