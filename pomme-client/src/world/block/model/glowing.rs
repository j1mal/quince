//! Textures that glow, as Continuity draws them: where a picture has a twin
//! named `<name>_e`, every face with the picture gets the twin over it, in
//! full light and without shade.

use std::collections::HashSet;
use std::io;

use super::{BakedQuad, TextureId};
use crate::pack_features::Feature;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::resources::managers::ResourceManager;

/// What `optifine/emissive.properties` says in every pack so far.
// TODO: read it; the export leaves the file out.
const SUFFIX: &str = "_e";

/// The pictures that have a twin, by atlas name.
#[derive(Default)]
pub struct Glowing(HashSet<String>);

impl Glowing {
    pub fn read(resources: &dyn ResourceManager) -> io::Result<Self> {
        if !Feature::GlowingTextures.is_on() {
            return Ok(Self::default());
        }
        let ending = format!("{SUFFIX}.png");
        let twins = resources.list_resources("textures", &|id| {
            let path = id.path();
            path.ends_with(&ending)
                && (path.starts_with("textures/block/") || path.starts_with("textures/item/"))
        })?;
        Ok(Self(
            twins
                .keys()
                .filter_map(|id| {
                    let path = id.path().strip_prefix("textures/")?;
                    let path = path.strip_suffix(&ending)?;
                    super::texture_to_name(&format!("{}:{path}", id.namespace()))
                })
                .collect(),
        ))
    }

    pub fn add(&self, quads: &mut Vec<BakedQuad>) {
        if self.0.is_empty() {
            return;
        }
        let twins: Vec<_> = quads
            .iter()
            .filter(|quad| self.0.contains(quad.texture.name()))
            .map(|quad| BakedQuad {
                texture: TextureId::intern(&format!("{}{SUFFIX}", quad.texture.name())),
                shade_face: None,
                emission: LightLevels::FULL_BRIGHT.0,
                ambient_occlusion: false,
                ..quad.clone()
            })
            .collect();
        quads.extend(twins);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::model::Direction;
    use crate::world::block::render_assets::Tint;

    #[test]
    fn a_face_gets_its_glowing_twin() {
        let quad = |name| BakedQuad {
            positions: [[0.0, 1.0, 0.0]; 4],
            uvs: [[0.0; 2]; 4],
            texture: TextureId::intern(name),
            cullface: None,
            tint: Tint::None,
            tint_index: None,
            shade_light: 1.0,
            shade_face: Some(Direction::Up),
            emission: 0,
            ambient_occlusion: true,
        };
        let mut quads = vec![quad("mod:block/lamp"), quad("mod:block/stone")];
        Glowing::default().add(&mut quads);
        assert_eq!(quads.len(), 2);
        Glowing(HashSet::from(["mod:block/lamp".to_owned()])).add(&mut quads);
        let [lamp, _, twin] = quads.as_slice() else {
            panic!("{}", quads.len());
        };
        assert_eq!(twin.texture.name(), "mod:block/lamp_e");
        assert_eq!(twin.positions, lamp.positions);
        assert_eq!(twin.emission, LightLevels::FULL_BRIGHT.0);
        assert!(twin.shade_face.is_none() && !twin.ambient_occlusion);
    }
}
