//! Saddles on mounts and the armour of horses: the `SimpleEquipmentLayer`s of
//! `HorseRenderer`, `DonkeyRenderer`, `UndeadHorseRenderer`, `PigRenderer` and
//! `CamelRenderer`.

use pomme_registry::builtin::EntityKind;

use super::{
    ArmorMesh, ArmorTextureLayer, DrawRecord, EntityRenderer, Instances, VisEntity,
    build_armor_mesh, old_mobs,
};
use crate::renderer::{entity_model, rhi};

/// The layer types of equipment that only these wear.
pub(super) const LAYERS: [&str; 8] = [
    "horse_saddle",
    "donkey_saddle",
    "mule_saddle",
    "skeleton_horse_saddle",
    "zombie_horse_saddle",
    "pig_saddle",
    "camel_saddle",
    HORSE_BODY,
];
const HORSE_BODY: &str = "horse_body";

/// What each of [`LAYERS`] has.
pub(super) type PerLayer<T> = [Vec<T>; LAYERS.len()];

fn of<'a>(layers: &'a PerLayer<ArmorTextureLayer>, layer: &str) -> &'a [ArmorTextureLayer] {
    let at = LAYERS.iter().position(|&name| name == layer);
    at.map_or(&[], |at| &layers[at])
}

/// How big horses, donkeys, mules and undead horses are.
const SCALES: [f32; 4] = [1.1, 0.87, 0.92, 1.0];

pub(super) struct Meshes {
    /// By [`SCALES`], without and with a rider.
    saddles: [[ArmorMesh; 2]; 4],
    /// A horse's, then an undead one's.
    armor: [ArmorMesh; 2],
    pig: ArmorMesh,
    /// Without and with a rider.
    camel: [ArmorMesh; 2],
}

impl Meshes {
    pub(super) fn new(device: &rhi::backend::Device) -> Self {
        let build = |model| build_armor_mesh(device, model);
        Self {
            saddles: SCALES.map(|scale| {
                [false, true]
                    .map(|ridden| build(entity_model::bake_equine_saddle_model(scale, ridden)))
            }),
            armor: [SCALES[0], SCALES[3]]
                .map(|scale| build(entity_model::bake_horse_armor_model(scale))),
            pig: build(entity_model::bake_pig_saddle_model()),
            camel: [false, true].map(|ridden| {
                build(entity_model::bake_camel_saddle_model(
                    old_mobs::camel_shape(),
                    ridden,
                ))
            }),
        }
    }

    pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = &mut ArmorMesh> {
        let saddles = self.saddles.iter_mut().flatten();
        saddles
            .chain(&mut self.armor)
            .chain([&mut self.pig])
            .chain(&mut self.camel)
    }
}

impl EntityRenderer {
    pub(super) fn push_mount_gear(
        &self,
        vi: usize,
        v: &VisEntity<'_>,
        instances: &mut Instances,
        records: &mut Vec<DrawRecord>,
    ) {
        // The layers have no model for babies.
        if v.info.is_baby {
            return;
        }
        let meshes = &self.armor_meshes.mounts;
        let (scale, layer) = match v.info.entity_kind {
            EntityKind::Horse => (0, "horse_saddle"),
            EntityKind::Donkey => (1, "donkey_saddle"),
            EntityKind::Mule => (2, "mule_saddle"),
            EntityKind::SkeletonHorse => (3, "skeleton_horse_saddle"),
            EntityKind::ZombieHorse => (3, "zombie_horse_saddle"),
            EntityKind::Pig => (0, "pig_saddle"),
            EntityKind::Camel => (0, "camel_saddle"),
            _ => return,
        };
        let armor = match v.info.entity_kind {
            EntityKind::Horse => Some(&meshes.armor[0]),
            EntityKind::SkeletonHorse | EntityKind::ZombieHorse => Some(&meshes.armor[1]),
            _ => None,
        };
        let ridden = usize::from(v.info.is_ridden);
        let saddle = match v.info.entity_kind {
            EntityKind::Pig => &meshes.pig,
            EntityKind::Camel => &meshes.camel[ridden],
            _ => &meshes.saddles[scale][ridden],
        };
        let worn = [
            (armor, &v.info.body_armor, HORSE_BODY),
            (Some(saddle), &v.info.saddle, layer),
        ];
        for (mesh, equipment, layer) in worn {
            let (Some(mesh), Some(equipment)) = (mesh, equipment) else {
                continue;
            };
            let layers = self.equipment_layers(equipment, move |asset| of(&asset.mounts, layer));
            let anim = |model: &_| self.compute_anim(v.entry.anim, model, v.info);
            self.push_equipment_draws(vi, v, mesh, layers, anim, instances, records);
        }
    }
}
