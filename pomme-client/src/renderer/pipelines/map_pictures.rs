//! The pictures of maps, each a square of one sheet. They change while they
//! are looked at, so changes are copied within the frame.

use std::collections::HashMap;

use super::menu_overlay::GlyphStaging;
use crate::renderer::{MAX_FRAMES_IN_FLIGHT, rhi, util};
use crate::world::maps::{Map, SIDE};

/// Squares along a side of the sheet.
const ACROSS: usize = 16;
const SHEET: usize = ACROSS * SIDE;

struct Square {
    index: usize,
    version: u64,
    used: u64,
}

#[derive(Default)]
struct Squares {
    of: HashMap<i32, Square>,
    frame: u64,
}

impl Squares {
    /// The square for map `id` and whether its picture is another by now. None
    /// if this frame has as many maps as there is room for.
    fn take(&mut self, id: i32, version: u64) -> Option<(usize, bool)> {
        if let Some(square) = self.of.get_mut(&id) {
            square.used = self.frame;
            let changed = std::mem::replace(&mut square.version, version) != version;
            return Some((square.index, changed));
        }
        let index = if self.of.len() < ACROSS * ACROSS {
            self.of.len()
        } else {
            let (&oldest, _) = self.of.iter().min_by_key(|(_, square)| square.used)?;
            if self.of[&oldest].used == self.frame {
                return None;
            }
            self.of.remove(&oldest)?.index
        };
        let square = Square {
            index,
            version,
            used: self.frame,
        };
        self.of.insert(id, square);
        Some((index, true))
    }
}

pub struct MapPictures {
    sheet: Option<rhi::backend::TextureHandle>,
    squares: Squares,
    pending: Vec<(usize, Vec<u8>)>,
    staging: Vec<GlyphStaging>,
}

impl MapPictures {
    pub fn new() -> Self {
        Self {
            sheet: None,
            squares: Squares::default(),
            pending: Vec::new(),
            staging: (0..MAX_FRAMES_IN_FLIGHT)
                .map(|_| GlyphStaging::default())
                .collect(),
        }
    }

    /// The sheet, made for the first map there is.
    pub(super) fn make_sheet(
        &mut self,
        device: &rhi::backend::Device,
    ) -> Option<rhi::backend::Texture> {
        if self.sheet.is_some() {
            return None;
        }
        let side = SHEET as u32;
        let blank = vec![0; SHEET * SHEET * 4];
        let texture = util::create_sampled_texture(device, "maps", &blank, side, side);
        self.sheet = Some(texture.handle());
        Some(texture)
    }

    /// The sheet is gone, with the other textures.
    pub(super) fn forget_sheet(&mut self) {
        self.sheet = None;
        self.squares = Squares::default();
        self.pending.clear();
    }

    /// The corners of a map's picture on the sheet, as `u0, v0, u1, v1`.
    pub(super) fn region(&mut self, id: i32, map: &Map) -> Option<[f32; 4]> {
        let (index, changed) = self.squares.take(id, map.version)?;
        if changed {
            self.pending.retain(|(at, _)| *at != index);
            self.pending.push((index, map.rgba()));
        }
        let [x, y] = [index % ACROSS, index / ACROSS].map(|at| at as f32);
        // Within the edge, past which the next map begins.
        let edge = 0.01 / SIDE as f32;
        Some([x + edge, y + edge, x + 1.0 - edge, y + 1.0 - edge].map(|at| at / ACROSS as f32))
    }

    /// Records the copies, outside a render pass. The next maps are the next
    /// frame's.
    pub fn flush(
        &mut self,
        device: &rhi::backend::Device,
        encoder: &rhi::backend::CommandEncoder,
        frame: usize,
    ) {
        self.squares.frame += 1;
        let Some(texture) = self.sheet.filter(|_| !self.pending.is_empty()) else {
            return;
        };
        let bytes: Vec<u8> = self
            .pending
            .iter()
            .flat_map(|(_, picture)| picture.iter().copied())
            .collect();
        let staging = match self.staging[frame].fill(device, &bytes) {
            Ok(staging) => staging,
            Err(error) => {
                // They stay for the next frame.
                tracing::warn!("Failed to stage the maps: {error}");
                return;
            }
        };
        let side = SIDE as u32;
        let copies: Vec<_> = self
            .pending
            .drain(..)
            .enumerate()
            .map(|(i, (square, _))| rhi::TexelCopy {
                buffer_offset: (i * SIDE * SIDE * 4) as u64,
                mip_level: 0,
                layer: 0,
                origin: [square % ACROSS, square / ACROSS].map(|at| at as u32 * side),
                width: side,
                height: side,
            })
            .collect();
        let transition = |from, to| rhi::backend::TextureTransition {
            texture,
            range: rhi::TextureRange::BASE,
            from,
            to,
        };
        encoder.transition_textures(&[transition(
            rhi::TextureUse::ShaderRead,
            rhi::TextureUse::CopyDst,
        )]);
        encoder.copy_buffer_to_texture(staging, texture, &copies);
        encoder.transition_textures(&[transition(
            rhi::TextureUse::CopyDst,
            rhi::TextureUse::ShaderRead,
        )]);
    }

    pub fn destroy(&mut self, device: &rhi::backend::Device) {
        for staging in self.staging.drain(..) {
            staging.destroy(device);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_unseen_map_gives_up_its_square() {
        let mut squares = Squares::default();
        let room = (ACROSS * ACROSS) as i32;
        for id in 0..room {
            assert_eq!(squares.take(id, 1), Some((id as usize, true)));
        }
        assert_eq!(squares.take(room, 1), None, "all are in this frame");
        squares.frame += 1;
        assert_eq!(squares.take(0, 1), Some((0, false)));
        assert_eq!(squares.take(1, 2), Some((1, true)));
        let (index, new) = squares.take(room, 1).unwrap();
        assert!(new && index > 1);
        assert_eq!(squares.take(0, 1), Some((0, false)));
    }
}
