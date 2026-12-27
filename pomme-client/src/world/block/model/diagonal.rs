//! Copies of fences and walls that also reach their diagonal neighbours
//! (DiagonalBlocks). Their files are placeholders: the mod builds the models
//! while the game loads, from those of the block each one copies. Its glass
//! panes also redraw their middle, which isn't done here.

use std::f32::consts::{FRAC_PI_4, SQRT_2};
use std::sync::Arc;

use glam::{Mat3, Vec3};

use super::{BakedBlockstate, BakedModel, BakedModelMap, MultipartEntry, WeightedModels};

/// `EightWayDirection.rotateClockWise`, and whether the side is along x.
const ARMS: [(&str, &str, bool); 4] = [
    ("south", "south_west", false),
    ("west", "north_west", true),
    ("north", "north_east", false),
    ("east", "south_east", true),
];

/// Gives each placeholder in `models` the models of the block it copies:
/// `mod:namespace/path` stands for `namespace:path`.
pub(super) fn fill_copies(models: &mut BakedModelMap) {
    let copies: Vec<_> = models
        .iter()
        .filter(|(_, layers)| layers.iter().all(is_placeholder))
        .filter_map(|(name, _)| {
            let base = base_of(name)?;
            let layers = models.get(&base)?;
            // As the state table does, the last layer to have any wins.
            let base = layers
                .iter()
                .rev()
                .find(|layer| !layer.multipart.is_empty())?;
            Some((name.clone(), eight_ways(&base.multipart)))
        })
        .collect();
    for (name, multipart) in copies {
        let layer = BakedBlockstate {
            variants: Default::default(),
            multipart,
        };
        models.insert(name, vec![layer]);
    }
}

fn base_of(name: &str) -> Option<String> {
    let (_, copied) = name.split_once(':')?;
    let (namespace, path) = copied.split_once('/')?;
    Some(match namespace {
        "minecraft" => path.to_owned(),
        _ => format!("{namespace}:{path}"),
    })
}

/// One model for every state.
fn is_placeholder(layer: &BakedBlockstate) -> bool {
    layer.multipart.is_empty() && layer.variants.len() == 1 && layer.variants.contains_key("")
}

/// `WallMultiPartTranslator` and `MultipartAppender.appendDiagonalSelectors`.
fn eight_ways(base: &[MultipartEntry]) -> Vec<MultipartEntry> {
    let mut entries = Vec::new();
    let mut arms = Vec::new();
    for entry in base {
        // A wall's sides are only there or not in its copy.
        let mut tall = false;
        let when = entry.when.with_properties(&mut |name, value| {
            let side = ARMS.iter().any(|(side, ..)| *side == name);
            tall |= side && value == "tall";
            match value {
                "low" if side => Some((name.to_owned(), "true".to_owned())),
                "none" if side => Some((name.to_owned(), "false".to_owned())),
                _ => None,
            }
        });
        if tall {
            continue;
        }
        let mut arm = None;
        let turned = when.with_properties(&mut |name, value| {
            let (_, clockwise, along_x) = ARMS.iter().find(|(side, ..)| *side == name)?;
            (value == "true").then(|| {
                arm = Some(*along_x);
                ((*clockwise).to_owned(), value.to_owned())
            })
        });
        if let Some(along_x) = arm {
            arms.push(MultipartEntry {
                when: turned,
                models: entry.models.map(|model| turn(model, along_x)),
            });
        }
        entries.push(MultipartEntry {
            when,
            models: entry.models.map(BakedModel::clone),
        });
    }
    entries.extend(arms);
    entries
}

/// `QuadUtils.rotateQuad`: an eighth turn, longer to reach the corner. Its
/// shading and culling stay the straight arm's.
fn turn(model: &BakedModel, along_x: bool) -> BakedModel {
    let stretch = if along_x {
        Vec3::new(SQRT_2, 1.0, 1.0)
    } else {
        Vec3::new(1.0, 1.0, SQRT_2)
    };
    let turn = Mat3::from_rotation_y(-FRAC_PI_4) * Mat3::from_diagonal(stretch);
    let middle = Vec3::splat(0.5);
    let mut model = model.clone();
    for quad in &mut model.quads {
        quad.positions = quad
            .positions
            .map(|at| (turn * (Vec3::from(at) - middle) + middle).into());
    }
    model
}

impl WeightedModels {
    fn map(&self, change: impl Fn(&BakedModel) -> BakedModel) -> Self {
        let entries = self.entries.iter();
        Self {
            entries: entries
                .map(|(model, weight)| (Arc::new(change(model)), *weight))
                .collect(),
            total_weight: self.total_weight,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::world::block::PropMap;
    use crate::world::block::condition::Condition;
    use crate::world::block::model::{TextureId, Tint};

    /// An arm of one flat quad from the middle to the north side.
    fn arm(when: serde_json::Value) -> MultipartEntry {
        let quad = super::super::BakedQuad {
            positions: [
                [0.5, 0.5, 0.5],
                [0.5, 0.5, 0.0],
                [0.5, 1.0, 0.0],
                [0.5, 1.0, 0.5],
            ],
            uvs: [[0.0; 2]; 4],
            texture: TextureId::intern("a"),
            cullface: None,
            tint: Tint::None,
            tint_index: None,
            shade_light: 1.0,
            shade_face: None,
            emission: 0,
            ambient_occlusion: true,
        };
        let model = BakedModel {
            quads: vec![quad],
            is_full_cube: false,
            states: None,
        };
        MultipartEntry {
            when: Condition::parse(Some(&when)).unwrap(),
            models: WeightedModels::new(vec![(Arc::new(model), 1)]).unwrap(),
        }
    }

    fn shown(entries: &[MultipartEntry], props: &[(&'static str, &'static str)]) -> Vec<usize> {
        let props = PropMap::from_pairs(props.to_vec());
        let entries = entries.iter().enumerate();
        entries
            .filter(|(_, entry)| entry.when.matches(&props))
            .map(|(index, _)| index)
            .collect()
    }

    #[test]
    fn a_copy_is_named_after_its_block() {
        assert_eq!(
            base_of("diagonalfences:minecraft/oak_fence").unwrap(),
            "oak_fence"
        );
        assert_eq!(
            base_of("diagonalwalls:twigs/a_wall").unwrap(),
            "twigs:a_wall"
        );
        assert_eq!(base_of("oak_fence"), None);
    }

    #[test]
    fn a_fence_gains_an_arm_to_the_corner() {
        let entries = eight_ways(&[arm(json!({"north": "true"}))]);
        assert_eq!(
            shown(&entries, &[("north", "true"), ("north_east", "false")]),
            [0]
        );
        assert_eq!(
            shown(&entries, &[("north", "false"), ("north_east", "true")]),
            [1]
        );
        // North-east is towards positive x and negative z.
        let end = entries[1].models.first().quads[0].positions[1];
        assert!(
            (Vec3::from(end) - Vec3::new(1.0, 0.5, 0.0)).length() < 1.0e-5,
            "{end:?}"
        );
    }

    #[test]
    fn a_walls_low_side_is_its_copys_only_one() {
        let sides = [arm(json!({"north": "low"})), arm(json!({"north": "tall"}))];
        let entries = eight_ways(&sides);
        assert_eq!(entries.len(), 2);
        assert_eq!(
            shown(&entries, &[("north", "true"), ("north_east", "true")]),
            [0, 1]
        );
    }
}
