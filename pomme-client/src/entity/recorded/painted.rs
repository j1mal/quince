//! Layers of a recorded mob whose colour and pattern are entity data of its
//! own. A recording has them as the data starts out: black, in the first
//! pattern. `painted` in `modded/compat/<mod>.json` names them.

use std::collections::HashMap;
use std::sync::LazyLock;

use super::{PosedQuad, Textures};
use crate::compat::FILES;

/// Where the translation puts the first layer's colour and then its pattern;
/// the next layers' follow. No entity's own data gets there.
const FIRST_INDEX: u8 = 0xF0;
const MAX_LAYERS: usize = 4;
const MAX_PATTERNS: usize = 64;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Declared {
    /// `{}` stands for the pattern's number.
    texture: String,
    /// The entity data with its `0xRRGGBB`, and the one with its pattern.
    color: u8,
    pattern: Option<u8>,
    #[serde(default)]
    patterns: usize,
}

static DECLARED: LazyLock<HashMap<String, Vec<Declared>>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        painted: HashMap<String, Vec<Declared>>,
    }
    FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.painted)
        .collect()
});

pub(super) struct Layer {
    color: u8,
    pattern: Option<u8>,
    /// Each pattern's place in [`super::textures`].
    textures: Vec<u16>,
}

/// The layers of the entity type `name`.
pub(super) fn layers(name: &str, textures: &mut Textures) -> Vec<Layer> {
    let declared = DECLARED.get(name).map_or(&[][..], Vec::as_slice);
    let read = |layer: &Declared| {
        let numbers = 0..layer.patterns.clamp(1, MAX_PATTERNS);
        let names = numbers.map(|number| layer.texture.replace("{}", &number.to_string()));
        Some(Layer {
            color: layer.color,
            pattern: layer.pattern,
            textures: names
                .map(|name| textures.index(&name))
                .collect::<Option<_>>()?,
        })
    };
    let declared = declared.iter().take(MAX_LAYERS);
    declared.filter_map(read).collect()
}

/// Where the entity data at `index` goes in native entity data.
pub(super) fn places(layers: &[Layer], index: u8) -> impl Iterator<Item = u8> + '_ {
    (FIRST_INDEX..)
        .step_by(2)
        .zip(layers)
        .flat_map(move |(at, layer)| {
            let color = (layer.color == index).then_some(at);
            let pattern = (layer.pattern == Some(index)).then_some(at + 1);
            color.into_iter().chain(pattern)
        })
}

/// What an entity's data says of its layers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Paint([(i32, i32); MAX_LAYERS]);

impl Paint {
    /// Takes the native entity data at `index`; false if it isn't a layer's.
    pub fn set(&mut self, index: u8, value: i32) -> bool {
        let Some(at) = index.checked_sub(FIRST_INDEX) else {
            return false;
        };
        let Some(layer) = self.0.get_mut(usize::from(at / 2)) else {
            return false;
        };
        if at % 2 == 0 {
            layer.0 = value;
        } else {
            layer.1 = value;
        }
        true
    }

    pub(super) fn apply(&self, layers: &[Layer], quad: &mut PosedQuad) {
        for (layer, (color, pattern)) in layers.iter().zip(self.0) {
            let black = |(.., c): &(_, _, [u8; 4])| c[..3] == [0; 3];
            if !layer.textures.contains(&quad.texture) || !quad.corners.iter().all(black) {
                continue;
            }
            let [_, r, g, b] = color.to_be_bytes();
            for (.., corner) in &mut quad.corners {
                *corner = [r, g, b, corner[3]];
            }
            let pattern = usize::try_from(pattern).ok();
            if let Some(texture) = pattern.and_then(|at| layer.textures.get(at)) {
                quad.texture = *texture;
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use glam::{Vec2, Vec3};

    use super::*;
    use crate::entity::recorded::Blend;

    #[test]
    fn a_terrapins_shell_takes_its_colour_and_pattern() {
        let mut textures = Textures::default();
        let layers = layers("alexsmobs:terrapin", &mut textures);
        assert_eq!(layers.len(), 3);
        let mut paint = Paint::default();
        for (index, value) in [(26, 0x12_34_56), (23, 2)] {
            for place in places(&layers, index) {
                assert!(paint.set(place, value));
            }
        }
        let quad = |color| PosedQuad {
            texture: layers[1].textures[0],
            blend: Blend::Cutout,
            corners: [(Vec3::ZERO, Vec2::ZERO, color); 4],
        };
        let mut shell = quad([0, 0, 0, 255]);
        paint.apply(&layers, &mut shell);
        assert_eq!(shell.texture, layers[1].textures[2]);
        assert_eq!(shell.corners[0].2, [0x12, 0x34, 0x56, 255]);
        // What the recording has in a colour of its own keeps it.
        let mut plain = quad([255; 4]);
        paint.apply(&layers, &mut plain);
        assert_eq!(plain.corners[0].2, [255; 4]);
    }

    #[test]
    fn other_entity_data_is_no_layer() {
        let mut paint = Paint::default();
        assert!(!paint.set(8, 1));
        assert!(!paint.set(crate::entity::modded::HEALTH_INDEX, 1));
        assert_eq!(paint, Paint::default());
    }
}
