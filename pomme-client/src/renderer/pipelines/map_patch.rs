//! The square of the sprite atlas that a pack's map is drawn into.

use super::menu_overlay::{GlyphStaging, SpriteRegion};
use crate::renderer::{MAX_FRAMES_IN_FLIGHT, rhi};

/// The square's side in texels.
pub const MAP_SIDE: u32 = 1024;
/// A tile's.
pub const TILE_SIDE: u32 = 16;

/// A tile for the picture.
pub struct MapUpload {
    pub x: u32,
    pub y: u32,
    /// `TILE_SIDE` rows of as many texels.
    pub rgba: Vec<u8>,
}

pub(super) struct MapPatch {
    pending: Vec<MapUpload>,
    staging: Vec<GlyphStaging>,
    /// Counts the atlases, each of which starts blank.
    pub(super) made: u32,
}

impl MapPatch {
    pub(super) fn new() -> Self {
        Self {
            pending: Vec::new(),
            staging: (0..MAX_FRAMES_IN_FLIGHT)
                .map(|_| GlyphStaging::default())
                .collect(),
            made: 1,
        }
    }

    pub(super) fn queue(&mut self, uploads: Vec<MapUpload>) {
        const BYTES: usize = (TILE_SIDE * TILE_SIDE * 4) as usize;
        self.pending.extend(uploads.into_iter().filter(|upload| {
            upload.rgba.len() == BYTES
                && upload.x + TILE_SIDE <= MAP_SIDE
                && upload.y + TILE_SIDE <= MAP_SIDE
        }));
    }

    /// Records the copies into `texture`, outside a render pass.
    pub(super) fn flush(
        &mut self,
        device: &rhi::backend::Device,
        encoder: &rhi::backend::CommandEncoder,
        frame: usize,
        texture: rhi::backend::TextureHandle,
        region: Option<&SpriteRegion>,
    ) {
        if self.pending.is_empty() {
            return;
        }
        let Some(region) = region else {
            self.pending.clear();
            return;
        };
        let origin = region.origin();
        let bytes: Vec<u8> = self
            .pending
            .iter()
            .flat_map(|upload| upload.rgba.iter().copied())
            .collect();
        let staging = match self.staging[frame].fill(device, &bytes) {
            Ok(staging) => staging,
            Err(error) => {
                // They stay for the next frame.
                tracing::warn!("Failed to stage the map: {error}");
                return;
            }
        };
        let copies: Vec<_> = self
            .pending
            .drain(..)
            .enumerate()
            .map(|(i, upload)| rhi::TexelCopy {
                buffer_offset: (i as u32 * TILE_SIDE * TILE_SIDE * 4).into(),
                mip_level: 0,
                layer: 0,
                origin: [origin[0] + upload.x, origin[1] + upload.y],
                width: TILE_SIDE,
                height: TILE_SIDE,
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

    pub(super) fn destroy(&mut self, device: &rhi::backend::Device) {
        for staging in self.staging.drain(..) {
            staging.destroy(device);
        }
    }
}
