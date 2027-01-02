//! What the ground looks like from above: each block's colour from its own
//! model, and a chunk's columns.

use std::collections::HashMap;
use std::sync::Arc;

use pomme_block::BlockState;

use crate::position::ChunkPos;
use crate::renderer::distant::bakery::MODEL_TEXTURE_SIZE;
use crate::renderer::distant::colors::DistantColors;
use crate::renderer::distant::models::{CAPACITY, ModelFactory, ModelTile, Models, TILE_WIDTH};
use crate::world::chunk::{Chunk, ChunkStore, HeightmapKind};

pub const COLUMNS: usize = 256;
/// The height of a column with nothing in it.
pub const NOTHING: i16 = i16::MIN;
/// How far down through water and glass the ground is looked for.
const SURFACE_DEPTH: i32 = 64;
/// Xaero's `cave_mode_depth`.
const CAVE_DEPTH: i32 = 30;
/// [`crate::renderer::distant::models::BlockModel::flags`].
const TINTED: u32 = 1;
const BIOME: u32 = 2;
const TRANSLUCENT: u32 = 4;

/// A chunk from above, its columns row by row from the north west.
#[derive(Clone, PartialEq)]
pub struct Tile {
    pub colors: [[u8; 3]; COLUMNS],
    pub heights: [i16; COLUMNS],
    /// The light of torches and the like, 0 to 15.
    pub lights: [u8; COLUMNS],
}

impl Tile {
    pub fn is_empty(&self) -> bool {
        self.heights.iter().all(|&height| height == NOTHING)
    }
}

/// How a model looks from above.
#[derive(Clone, Copy, Default)]
struct Look {
    rgb: [f32; 3],
    /// Below 1 for what the ground shows through; 0 for what isn't drawn.
    alpha: f32,
    /// The row of the biomes' colours it takes.
    biome_tint: Option<usize>,
}

pub struct Painter {
    colors: Arc<DistantColors>,
    models: ModelFactory,
    looks: HashMap<u16, Look>,
}

impl Painter {
    pub fn new(colors: Arc<DistantColors>) -> Self {
        Self {
            colors,
            models: ModelFactory::new(),
            looks: HashMap::new(),
        }
    }

    /// Takes the level's colours as they are now.
    pub fn update(&mut self, colors: Arc<DistantColors>) {
        // The factory holds only so many models, and says air for the rest.
        if !self.colors.same_models(&colors) || self.looks.len() + 256 > CAPACITY {
            self.models = ModelFactory::new();
            self.looks.clear();
        }
        self.colors = colors;
    }

    /// The model of `state`, and of the water or lava in it.
    fn models(&mut self, state: BlockState) -> [u16; 2] {
        let model = self.colors.baking(&mut self.models).model(state.id());
        for tile in self.models.take_tiles() {
            self.looks.insert(tile.id, look(&tile));
        }
        [self.models.info(model).fluid, model]
    }

    /// The colour of `look` at `y` in the column.
    fn color(&self, look: &Look, column: &Column, y: i32) -> [f32; 3] {
        let tint = look.biome_tint.and_then(|row| {
            let (biome, x, z) = (column.biome(y), column.x, column.z);
            self.colors.tint_at(row, biome, x, z)
        });
        match tint {
            Some(tint) => multiply(look.rgb, tint.to_le_bytes()),
            None => look.rgb,
        }
    }

    /// The chunk at `pos` from above; from `cave_top` down to the first
    /// floor with air over it when given.
    pub fn scan(
        &mut self,
        chunks: &ChunkStore,
        pos: ChunkPos,
        cave_top: Option<i32>,
    ) -> Option<Box<Tile>> {
        let mut tops = [0; COLUMNS];
        for (i, top) in tops.iter_mut().enumerate() {
            let (x, z) = (pos.x * 16 + (i % 16) as i32, pos.z * 16 + (i / 16) as i32);
            let surface = chunks
                .heightmap_y(HeightmapKind::WorldSurface, x, z)
                .max(chunks.motion_blocking_height(x, z))
                - 1;
            *top = cave_top.map_or(surface, |top| top.min(surface));
        }
        let chunk = chunks.get_chunk(&pos)?;
        let chunk = chunk.read();
        let mut tile = Box::new(Tile {
            colors: [[0; 3]; COLUMNS],
            heights: [NOTHING; COLUMNS],
            lights: [0; COLUMNS],
        });
        for (i, &top) in tops.iter().enumerate() {
            let column = Column {
                chunks,
                pos,
                chunk: &chunk,
                x: pos.x * 16 + (i % 16) as i32,
                z: pos.z * 16 + (i / 16) as i32,
                min_y: chunks.min_y(),
            };
            if let Some((color, height)) = self.column(&column, top, cave_top.is_some()) {
                tile.colors[i] = color.map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8);
                tile.heights[i] = height.clamp(-32_000, 32_000) as i16;
            }
        }
        drop(chunk);
        for i in 0..COLUMNS {
            let (x, z) = (pos.x * 16 + (i % 16) as i32, pos.z * 16 + (i / 16) as i32);
            if tile.heights[i] != NOTHING {
                let over = i32::from(tile.heights[i]) + 1;
                tile.lights[i] = chunks.get_block_light(x, over, z).min(15);
            }
        }
        Some(tile)
    }

    fn column(&mut self, column: &Column, top: i32, cave: bool) -> Option<([f32; 3], i32)> {
        let depth = if cave { CAVE_DEPTH } else { SURFACE_DEPTH };
        // What lies over the ground, from the top: its model, colour and alpha.
        let mut over: Vec<(u16, [f32; 3], f32)> = Vec::new();
        let mut height = None;
        let mut under = 0;
        let mut open = !cave;
        let mut ground = None;
        for y in (column.min_y.max(top - depth)..=top).rev() {
            let state = column.state(y);
            if state == BlockState::AIR {
                open = true;
                continue;
            }
            let [fluid, block] = self.models(state);
            if !open {
                // Still in the rock over the cave.
                open = !self.looks.get(&block).is_some_and(|look| look.alpha > 0.0);
                continue;
            }
            for model in [fluid, block] {
                let Some(&look) = self.looks.get(&model).filter(|look| look.alpha > 0.0) else {
                    continue;
                };
                height.get_or_insert(y);
                let color = self.color(&look, column, y);
                if look.alpha >= 1.0 {
                    ground = Some(color);
                    break;
                }
                under += 1;
                if over.last().is_none_or(|&(last, ..)| last != model) {
                    over.push((model, color, look.alpha));
                }
                if fluid == block {
                    break;
                }
            }
            if ground.is_some() {
                break;
            }
        }
        let height = height?;
        // It gets darker with the water over it.
        let light = (1.0 - under as f32 / 15.0).max(0.2);
        let mut color = match ground {
            Some(ground) => ground.map(|c| c * light),
            None => over.last()?.1.map(|c| c * 0.3),
        };
        for (_, over, alpha) in over.iter().rev() {
            color = std::array::from_fn(|i| color[i] + (over[i] - color[i]) * alpha);
        }
        Some((color, height))
    }
}

struct Column<'a> {
    chunks: &'a ChunkStore,
    /// Of the chunk it is in, which is being read.
    pos: ChunkPos,
    chunk: &'a Chunk,
    x: i32,
    z: i32,
    min_y: i32,
}

impl Column<'_> {
    fn state(&self, y: i32) -> BlockState {
        self.chunk.block_state(self.x, y, self.z, self.min_y)
    }

    /// As `ChunkStore::biome_id`, without reading this chunk's lock again.
    fn biome(&self, y: i32) -> u32 {
        self.chunks.biome_with([self.x, y, self.z], |pos, at| {
            let [x, y, z] = at;
            if pos == self.pos {
                return self.chunk.biome(x, y, z, self.min_y);
            }
            self.chunks
                .get_chunk(&pos)?
                .read()
                .biome(x, y, z, self.min_y)
        })
    }
}

fn multiply(rgb: [f32; 3], tint: [u8; 4]) -> [f32; 3] {
    std::array::from_fn(|i| rgb[i] * f32::from(tint[i]) / 255.0)
}

/// A model's mean colour from above. Plants have nothing up there, so their
/// sides count; not for grasses and ferns, which the map leaves out.
fn look(tile: &ModelTile) -> Look {
    const TOP: usize = 1;
    const NORTH: usize = 2;
    let tinted = tile.model.flags & TINTED != 0;
    let Some(pixels) = tile.levels.first() else {
        return Look::default();
    };
    let (face, (rgb, coverage)) = match face_mean(pixels, TOP) {
        (_, coverage) if coverage < 0.06 && !tinted => {
            let sides = (NORTH..6).map(|face| (face, face_mean(pixels, face)));
            let Some(side) = sides.max_by(|a, b| a.1.1.total_cmp(&b.1.1)) else {
                return Look::default();
            };
            side
        }
        top => (TOP, top),
    };
    if coverage < 0.06 {
        return Look::default();
    }
    let tint = tile.model.tint;
    let face_tinted = tinted && tile.model.face_data[face] >> 24 & 3 != 0;
    let biome = tile.model.flags & BIOME != 0;
    Look {
        rgb: if face_tinted && !biome {
            multiply(rgb, tint.to_le_bytes())
        } else {
            rgb
        },
        alpha: if tile.model.flags & TRANSLUCENT != 0 {
            coverage.min(0.95)
        } else {
            1.0
        },
        biome_tint: (face_tinted && biome).then_some(tint as usize),
    }
}

/// The mean of a face's drawn texels, and its mean alpha.
fn face_mean(pixels: &[u8], face: usize) -> ([f32; 3], f32) {
    const SIZE: usize = MODEL_TEXTURE_SIZE;
    let (left, top) = ((face >> 1) * SIZE, (face & 1) * SIZE);
    let mut sum = [0.0; 3];
    let mut alphas = 0.0;
    for i in 0..SIZE * SIZE {
        let at = ((top + i / SIZE) * TILE_WIDTH as usize + left + i % SIZE) * 4;
        let Some(&[r, g, b, a]) = pixels.get(at..at + 4).and_then(|p| p.first_chunk::<4>()) else {
            continue;
        };
        let a = f32::from(a) / 255.0;
        for (sum, c) in sum.iter_mut().zip([r, g, b]) {
            *sum += f32::from(c) / 255.0 * a;
        }
        alphas += a;
    }
    if alphas <= 0.0 {
        return ([0.0; 3], 0.0);
    }
    (sum.map(|c| c / alphas), alphas / (SIZE * SIZE) as f32)
}

/// How bright each channel of a column is drawn: by its slope against the
/// ones west and north of it, as if lit from there. The weights are measured
/// off Xaero's map, whose shade is blue.
pub fn shade(height: i16, west: i16, north: i16) -> [f32; 3] {
    const UP: f32 = 1.5;
    const AMBIENT: f32 = 0.45;
    const DIRECT: f32 = 0.47;
    const SHADE: [f32; 3] = [0.096, 0.125, 0.185];
    let rise = |from: i16| {
        if from == NOTHING {
            0.0
        } else {
            (f32::from(height) - f32::from(from)).clamp(-4.0, 4.0)
        }
    };
    let (x, z) = (rise(west), rise(north));
    let slope = (x + z + UP) / (x * x + z * z + 1.0).sqrt() / UP;
    SHADE.map(|shade| AMBIENT + DIRECT * slope.clamp(0.0, 1.3) + shade)
}

/// How bright it is, from 0.375 in the dark to 1; `day` is 1 at noon.
pub fn lit(day: f32, block: u8) -> f32 {
    0.375 + 0.625 * day.max(f32::from(block.min(15)) / 15.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slopes_to_the_north_west_are_lighter() {
        let green = |height, west, north| shade(height, west, north)[1];
        let flat = green(63, 63, 63);
        assert!(green(63, 62, 62) > flat);
        assert!(green(63, 64, 64) < flat);
        assert_eq!(green(63, NOTHING, NOTHING), flat);
        assert!(green(i16::MAX, NOTHING, i16::MIN + 1).is_finite());
    }

    #[test]
    fn a_torch_lights_the_night() {
        assert_eq!(lit(0.0, 0), 0.375);
        assert_eq!(lit(0.0, 15), 1.0);
        assert_eq!(lit(1.0, 0), 1.0);
    }
}
