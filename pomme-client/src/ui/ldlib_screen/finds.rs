//! What only the client puts on a screen, from data the server sends on its
//! own: a prospector's map with the list of what is on it, and the channels
//! of an ender link.

use std::collections::HashMap;

use pomme_item::ItemStack;
use pomme_protocol::codec::Reader;
use serde_json::{Map, Value};

use super::wire::{self, Shows};
use super::{Picture, Raw, Spans, WHITE, color, fluids, spans};
use crate::net::translate::stored_stacks;
use crate::world::block::synced::named_nbt;

/// Blocks in a chunk, and pixels for it on the map.
pub(super) const CHUNK: i32 = 16;
/// The most chunks to a side of the map that are kept.
const MAX_RADIUS: f32 = 32.0;
const MAX_NAME: usize = 256;
const MAX_RESOURCES: usize = 4096;
const MAX_CHANNELS: usize = 1024;

/// What can be on a map, by the last part of its name.
pub(super) struct Resource {
    pub name: Spans,
    pub color: [f32; 4],
    icon: Option<Picture>,
    bedrock_icon: Option<Picture>,
}

/// What a prospector's map is from the export.
pub(super) struct Chart {
    pub radius: i32,
    /// What its modes are called: ores, fluids, and ores under the bedrock.
    pub modes: Vec<Spans>,
    resources: HashMap<String, Resource>,
}

impl Chart {
    pub(super) fn new(raw: &Raw, row: &Map<String, Value>) -> Self {
        let named = |name: &Value| spans(&serde_json::json!({ "translate": name }), WHITE);
        let resources = row.get("resources").and_then(Value::as_object);
        let resources = resources.into_iter().flatten().take(MAX_RESOURCES);
        let modes = row.get("modes").and_then(Value::as_array);
        Self {
            radius: super::number(row, "chunkRadius")
                .map_or(1, |all| all.clamp(1.0, MAX_RADIUS) as i32),
            modes: modes.into_iter().flatten().take(3).map(named).collect(),
            resources: resources
                .filter_map(|(id, row)| {
                    let row = row.as_object()?;
                    let icon = |key: &str| Picture::at(raw, row.get(key)?, 0);
                    let resource = Resource {
                        name: named(row.get("name")?),
                        color: solid(color(row, "color")),
                        icon: icon("icon"),
                        bedrock_icon: icon("bedrock_icon"),
                    };
                    Some((short(id).to_owned(), resource))
                })
                .collect(),
        }
    }

    /// The places of what has `text` in its name, among those found.
    pub(super) fn named(&self, land: &Land, text: &str) -> Vec<usize> {
        let text = text.to_lowercase();
        let mode = land.mode.unwrap_or(Mode::Ores);
        let found = land.found.iter().enumerate();
        let fits = |id: &str| {
            let said = crate::ui::text::span_text(&name(self, mode, id));
            said.to_lowercase().contains(&text) || id.to_lowercase().contains(&text)
        };
        found
            .filter_map(|(at, id)| fits(id).then_some(at))
            .collect()
    }

    /// The picture of a find in the list, which isn't a fluid.
    pub(super) fn icon(&self, mode: Mode, id: &str) -> Option<&Picture> {
        let found = self.resource(id)?;
        let below = found.bedrock_icon.as_ref();
        below
            .filter(|_| mode == Mode::Bedrock)
            .or(found.icon.as_ref())
    }

    pub(super) fn resource(&self, id: &str) -> Option<&Resource> {
        self.resources.get(short(id))
    }

    /// How many chunks there are to a side.
    pub(super) fn side(&self) -> i32 {
        self.radius * 2 - 1
    }
}

/// The same colour, not seen through.
fn solid([r, g, b, _]: [f32; 4]) -> [f32; 4] {
    [r, g, b, 1.0]
}

/// A material's name without what the messages of the modes put before it. A
/// block keeps its own.
fn short(id: &str) -> &str {
    match id.strip_prefix("material_") {
        Some(name) => name.split_once(':').map_or(name, |(_, name)| name),
        None => id.strip_prefix("gtceu:").unwrap_or(id),
    }
}

/// How a prospector looks for things; the messages don't say, but each has a
/// form of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Ores,
    Fluids,
    Bedrock,
}

impl Mode {
    const ALL: [Self; 3] = [Self::Ores, Self::Fluids, Self::Bedrock];

    /// Cells to a side of a chunk.
    fn cells(self) -> i32 {
        if self == Self::Ores { CHUNK } else { 1 }
    }

    fn numbers(self) -> usize {
        match self {
            Self::Ores => 0,
            Self::Fluids => 2,
            Self::Bedrock => 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Find {
    pub id: String,
    /// A fluid's yield and what is left; a bedrock ore's weight, what is left
    /// and its yield.
    pub numbers: [u32; 3],
}

/// What is known of the land so far.
#[derive(Default)]
pub(super) struct Land {
    /// The chunk and the block where the player opened it.
    pub chunk: [i32; 2],
    pub block: [i32; 2],
    pub mode: Option<Mode>,
    /// Each chunk's cells, from west to east and in each from north to south.
    chunks: HashMap<[i32; 2], Vec<Vec<Find>>>,
    /// What was found, in that order.
    pub found: Vec<String>,
    /// The only one to show.
    pub only: Option<String>,
}

impl Land {
    /// Reads where the player is, which follows what the children say.
    pub(super) fn opened(data: &mut Reader) -> Option<Self> {
        let mut next = || data.var_i32().ok();
        Some(Self {
            chunk: [next()?, next()?],
            block: [next()?, next()?],
            ..Self::default()
        })
    }

    /// Takes in a chunk.
    pub(super) fn add(&mut self, radius: i32, data: &[u8]) -> Option<()> {
        let mut head = Reader::new(data);
        let chunk = [head.var_i32().ok()?, head.var_i32().ok()?];
        let cells = head.bytes(head.remaining()).ok()?;
        let mut modes = Mode::ALL.into_iter().filter(|mode| match self.mode {
            Some(known) => known == *mode,
            None => true,
        });
        let (mode, cells) = modes.find_map(|mode| Some((mode, read(mode, cells)?)))?;
        let from = |axis: usize| chunk[axis].wrapping_sub(self.chunk[axis]).unsigned_abs();
        if from(0) >= radius as u32 || from(1) >= radius as u32 {
            return Some(());
        }
        // An empty chunk of fluids and one of bedrock ores are the same.
        if mode == Mode::Ores || cells.iter().any(|cell| !cell.is_empty()) {
            self.mode = Some(mode);
        }
        for find in cells.iter().flatten() {
            if self.found.len() < MAX_RESOURCES && !self.found.contains(&find.id) {
                self.found.push(find.id.clone());
            }
        }
        self.chunks.insert(chunk, cells);
        Some(())
    }

    /// What is in the chunk that many to the right and down on the map.
    pub(super) fn chunk(&self, radius: i32, [x, z]: [i32; 2]) -> Option<&[Vec<Find>]> {
        let at = [
            self.chunk[0].wrapping_add(x - radius + 1),
            self.chunk[1].wrapping_add(z - radius + 1),
        ];
        self.chunks.get(&at).map(Vec::as_slice)
    }

    /// The first thing to show at a pixel of the map.
    pub(super) fn at(&self, radius: i32, [x, z]: [i32; 2]) -> Option<&Find> {
        let chunk = self.chunk(radius, [x / CHUNK, z / CHUNK])?;
        let cells = self.mode.map_or(1, Mode::cells);
        let cell = |at: i32| at % CHUNK * cells / CHUNK;
        let finds = chunk.get((cell(x) * cells + cell(z)) as usize)?;
        finds.iter().find(|find| self.shows(&find.id))
    }

    pub(super) fn shows(&self, id: &str) -> bool {
        self.only.as_deref().is_none_or(|only| only == id)
    }

    /// Where the player is on the map, in pixels.
    pub(super) fn player(&self, radius: i32) -> [i32; 2] {
        [0, 1].map(|axis| {
            let first = self.chunk[axis]
                .wrapping_sub(radius - 1)
                .wrapping_mul(CHUNK);
            let block = self.block[axis];
            block.wrapping_sub(first).wrapping_add(i32::from(block > 0))
        })
    }

    /// What the mod says of a chunk.
    pub(super) fn tips(&self, chart: &Chart, chunk: [i32; 2]) -> Vec<Spans> {
        let mode = self.mode.unwrap_or(Mode::Ores);
        let mut lines: Vec<Spans> = chart
            .modes
            .get(mode as usize)
            .cloned()
            .into_iter()
            .collect();
        let finds = self
            .chunk(chart.radius, chunk)
            .into_iter()
            .flatten()
            .flatten();
        let finds = finds.filter(|find| self.shows(&find.id));
        let named = |find: &Find, rest: String| {
            let mut line = name(chart, mode, &find.id);
            line.push(crate::ui::text::TextSpan::new(rest, WHITE));
            line
        };
        match mode {
            Mode::Ores => {
                let mut counts: Vec<(&Find, u32)> = Vec::new();
                for find in finds {
                    match counts.iter_mut().find(|(own, _)| own.id == find.id) {
                        Some((_, count)) => *count += 1,
                        None => counts.push((find, 1)),
                    }
                }
                let counts = counts.into_iter();
                lines.extend(counts.map(|(find, count)| named(find, format!(" --- {count}"))));
            }
            Mode::Fluids => lines.extend(finds.map(|find| {
                let [made, left, _] = find.numbers;
                named(find, format!(" --- {made} ({left}%)"))
            })),
            Mode::Bedrock => {
                let finds: Vec<&Find> = finds.collect();
                let whole: f32 = finds.iter().map(|find| find.numbers[0] as f32).sum();
                lines.extend(finds.iter().map(|find| {
                    let [weight, left, made] = find.numbers;
                    let part = weight as f32 / whole.max(1.0) * 100.0;
                    named(find, format!(" ({part:.2}%) --- {made} ({left}%)"))
                }));
            }
        }
        lines
    }
}

/// What a find is called.
pub(super) fn name(chart: &Chart, mode: Mode, id: &str) -> Spans {
    let known = match mode {
        Mode::Fluids => fluids::look(id).map(|look| &look.name),
        _ => chart.resource(id).map(|resource| &resource.name),
    };
    known
        .cloned()
        .unwrap_or_else(|| spans(&Value::from(id), WHITE))
}

/// The cells of a chunk, if they are all there is in `data`.
fn read(mode: Mode, data: &[u8]) -> Option<Vec<Vec<Find>>> {
    let mut data = Reader::new(data);
    let cells = (0..mode.cells() * mode.cells()).map(|_| {
        let count = data.varint().ok()? as usize;
        // Each takes at least a byte.
        if count > data.remaining() {
            return None;
        }
        let finds = (0..count).map(|_| {
            let id = data.utf(MAX_NAME).ok()?;
            let mut numbers = [0; 3];
            for number in numbers.iter_mut().take(mode.numbers()) {
                *number = data.varint().ok()?;
            }
            Some(Find {
                id: id.to_owned(),
                numbers,
            })
        });
        finds.collect::<Option<Vec<_>>>()
    });
    let cells = cells.collect::<Option<Vec<_>>>()?;
    (data.remaining() == 0).then_some(cells)
}

/// A channel of an ender link: its colour is its name.
#[derive(Clone)]
pub(super) struct Channel {
    pub color: String,
    pub says: String,
    /// What is in it, an item or a fluid.
    pub item: ItemStack,
    pub fluid: Shows,
}

/// The channels as the server lists them.
pub(super) fn channels(data: &mut Reader) -> Option<Vec<Channel>> {
    let count = data.varint().ok()? as usize;
    if count > MAX_CHANNELS {
        return None;
    }
    (0..count)
        .map(|_| {
            let tag = named_nbt(data)??;
            let text = |name: &str| tag.string(name).map(|text| text.to_string());
            let stacks = tag.compound("items").map(stored_stacks);
            let stack = stacks.and_then(|stacks| stacks.into_iter().next());
            let capacity = tag.int("capacity").and_then(|all| u64::try_from(all).ok());
            Some(Channel {
                item: stack.map_or(ItemStack::Empty, |(_, stack)| ItemStack::Present(stack)),
                fluid: Shows {
                    fluid: tag.compound("fluid").and_then(wire::fluid_of),
                    capacity: capacity.unwrap_or(0),
                    ..Shows::default()
                },
                color: text("color")?,
                says: text("description").unwrap_or_default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use pomme_protocol::wire::{write_utf, write_varint};

    use super::*;

    fn message(chunk: [i32; 2], cells: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut data = Vec::new();
        for at in chunk {
            write_varint(&mut data, at as u32);
        }
        cells(&mut data);
        data
    }

    fn land() -> Land {
        Land {
            chunk: [-3, 2],
            block: [-45, 37],
            ..Land::default()
        }
    }

    #[test]
    fn an_ore_is_where_it_was_found() {
        let mut land = land();
        let data = message([-4, 3], |data| {
            for cell in 0..256 {
                write_varint(data, u32::from(cell == 5 * 16 + 7));
                if cell == 5 * 16 + 7 {
                    write_utf(data, "material_gtceu:tin");
                }
            }
        });
        land.add(3, &data).unwrap();
        assert_eq!(land.mode, Some(Mode::Ores));
        // One chunk to the left of the middle one and one below it.
        assert!(land.at(3, [16 + 5, 48 + 7]).is_some());
        assert!(land.at(3, [16 + 7, 48 + 5]).is_none());
        land.only = Some("material_gtceu:iron".to_owned());
        assert!(land.at(3, [16 + 5, 48 + 7]).is_none());
        assert_eq!(land.found, ["material_gtceu:tin"]);
        assert_eq!(land.player(3), [35, 38]);
    }

    #[test]
    fn fluids_and_bedrock_ores_are_told_apart() {
        let find = |numbers: &'static [u32]| {
            message([-3, 2], |data| {
                write_varint(data, 1);
                write_utf(data, "gtceu:oil");
                numbers
                    .iter()
                    .for_each(|&number| write_varint(data, number));
            })
        };
        let mut fluids = land();
        // An empty chunk says nothing of the mode.
        fluids
            .add(3, &message([-3, 1], |data| data.push(0)))
            .unwrap();
        assert_eq!(fluids.mode, None);
        fluids.add(3, &find(&[120, 90])).unwrap();
        assert_eq!(fluids.mode, Some(Mode::Fluids));
        let mut ores = land();
        ores.add(3, &find(&[30, 90, 5])).unwrap();
        assert_eq!(ores.mode, Some(Mode::Bedrock));
    }

    #[test]
    fn nonsense_is_survived() {
        let mut land = land();
        for data in [
            &[][..],
            &[1],
            &[1, 2],
            &[1, 2, 255, 255, 255, 255, 7],
            &[1, 2, 1, 200],
        ] {
            assert!(land.add(3, data).is_none());
        }
        // One that is too far away isn't kept.
        land.add(3, &message([i32::MIN, i32::MAX], |data| data.push(0)))
            .unwrap();
        assert!(land.chunks.is_empty());
        assert!(channels(&mut Reader::new(&[255, 255, 3])).is_none());
    }

    #[test]
    fn a_search_goes_by_part_of_a_name() {
        let row = serde_json::json!({});
        let chart = Chart::new(&Raw::default(), row.as_object().unwrap());
        let mut land = land();
        land.found = ["a:iron", "a:tin", "a:cast_iron"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(chart.named(&land, "IRON"), [0, 2]);
        assert!(chart.named(&land, "gold").is_empty());
    }

    #[test]
    fn channels_are_read() {
        // {color: "FF0000FF", capacity: 9, fluid: {FluidName: "a:b", Amount:
        // 7}}
        let mut data = vec![1, 10, 0, 0, 8, 0, 5];
        data.extend(b"color\0\x08FF0000FF");
        data.extend(b"\x03\0\x08capacity\0\0\0\x09\x0A\0\x05fluid");
        data.extend(b"\x08\0\x09FluidName\0\x03a:b\x03\0\x06Amount\0\0\0\x07\0\0");
        let read = channels(&mut Reader::new(&data)).unwrap();
        assert_eq!(read[0].color, "FF0000FF");
        assert_eq!(read[0].says, "");
        assert_eq!(read[0].fluid.capacity, 9);
        assert_eq!(read[0].fluid.fluid.as_ref().unwrap().amount, 7);
        assert!(read[0].item.is_empty());
    }
}
