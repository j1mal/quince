//! Mobs as 1.20.1 has them, for a pack of that game: babies were their
//! parents' model shrunk (`AgeableListModel`), and the cow and the pig were
//! other models. Later games gave each its own.

use std::sync::LazyLock;

use glam::Vec3;
use pomme_registry::builtin::EntityKind;

use super::{BlendMode, EntityRenderInfo, MobDef, MobEntry, MobVariant, VariantDef};
use crate::renderer::entity_model::{BakedEntityModel, CamelShape, bake_camel_model, bake_model};
use crate::renderer::rhi;
use crate::resources::managers::ResourceManager;
use crate::resources::{ResourceId, resource_id};

/// `AgeableListModel`'s constructor, its numbers as the scales they become.
#[derive(Clone, Copy)]
struct Shape {
    /// The part that is the head, if it shrinks apart from the body.
    head: &'static str,
    head_scale: f32,
    head_y: f32,
    head_z: f32,
    body_scale: f32,
    body_y: f32,
}

const fn shape(head_scale: f32, [head_y, head_z]: [f32; 2]) -> Shape {
    Shape {
        head: "head",
        head_scale,
        head_y,
        head_z,
        body_scale: 0.5,
        body_y: 24.0,
    }
}

const ADDED: rhi::BlendComponent = rhi::BlendComponent {
    src: rhi::BlendFactor::One,
    dst: rhi::BlendFactor::One,
};

/// 1.20.1's `ADDITIVE_TRANSPARENCY`.
pub(super) const EYES_BLEND: rhi::BlendState = rhi::BlendState {
    color: ADDED,
    alpha: ADDED,
};

/// How glowing eyes go over a mob.
pub(super) fn eyes_blend() -> BlendMode {
    if old_game() {
        BlendMode::OldEyes
    } else {
        BlendMode::Translucent
    }
}

/// What `LlamaModel` shrinks its head, body and legs by, each moved first.
const LLAMA_HEAD: (Vec3, Vec3) = (
    Vec3::new(0.714_285_73, 0.649_350_64, 0.793_650_8),
    Vec3::new(0.0, 21.0, 3.52),
);
const LLAMA_BODY: (Vec3, Vec3) = (
    Vec3::new(0.625, 0.454_545_44, 0.454_545_44),
    Vec3::new(0.0, 33.0, 0.0),
);
const LLAMA_LEG: (Vec3, Vec3) = (
    Vec3::new(0.454_545_44, 0.413_223_12, 0.454_545_44),
    Vec3::new(0.0, 33.0, 0.0),
);

fn is_llama(kind: EntityKind) -> bool {
    matches!(kind, EntityKind::Llama | EntityKind::TraderLlama)
}

fn baby_llama(mut model: BakedEntityModel) -> BakedEntityModel {
    for (part, &(start, count)) in model.parts.iter_mut().zip(&model.part_ranges) {
        // The body lies on its side, which these shrink alike.
        let (by, moved) = match part.name.as_str() {
            "head" => LLAMA_HEAD,
            name if name.ends_with("_leg") => LLAMA_LEG,
            _ => LLAMA_BODY,
        };
        part.offset = (part.offset + moved) * by;
        let range = start as usize..(start + count) as usize;
        for vertex in model.vertices.get_mut(range).into_iter().flatten() {
            vertex.position = (Vec3::from(vertex.position) * by).into();
        }
    }
    model
}

/// Mods that give babies bigger heads: `big_headed_babies` in
/// `modded/compat/<mod>.json`, by what such a head measures.
fn big_head(kind: EntityKind) -> bool {
    #[derive(serde::Deserialize)]
    struct File {
        big_headed_babies: Option<Babies>,
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Babies {
        /// An entity type the mod has if it is there.
        with: String,
        kinds: Vec<String>,
    }
    static KINDS: LazyLock<Vec<EntityKind>> = LazyLock::new(|| {
        let Some(pack) = pomme_modpack::active() else {
            return Vec::new();
        };
        let files = crate::compat::FILES
            .iter()
            .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok()?.big_headed_babies);
        let there = files.filter(|babies| {
            let types = &pack.registries;
            types.id_of("entity_type", &babies.with).is_some()
        });
        there
            .flat_map(|babies| babies.kinds)
            .filter_map(|kind| kind.parse().ok())
            .collect()
    });
    KINDS.contains(&kind)
}

/// How the babies of `kind` shrink, for those that differ from later games'.
fn baby_shape(kind: EntityKind) -> Option<Shape> {
    use EntityKind::*;
    Some(match kind {
        Cow | Mooshroom => shape(1.0, [10.0, 4.0]),
        Pig => shape(1.0, [4.0, 4.0]),
        Sheep => shape(1.0, [8.0, 4.0]),
        Chicken | Wolf => shape(1.0, [5.0, 2.0]),
        Goat => shape(0.6, [19.0, 1.0]),
        Panda => Shape {
            body_scale: 1.0 / 3.0,
            body_y: 49.0,
            ..shape(1.5 / 2.7, [23.0, 4.8])
        },
        PolarBear => shape(1.5 / 2.25, [16.0, 4.0]),
        Turtle => Shape {
            body_scale: 1.0 / 6.0,
            body_y: 120.0,
            ..shape(1.5 / 9.0, [120.0, 0.0])
        },
        Hoglin | Zoglin => shape(1.5 / 1.9, [8.0, 6.0]),
        Horse | Donkey | Mule | SkeletonHorse | ZombieHorse => Shape {
            head: "head_parts",
            body_y: 20.0,
            ..shape(1.5 / 2.7272, [16.2, 1.36])
        },
        Cat | Ocelot => shape(0.75, [10.0, 4.0]),
        Fox => shape(0.75, [8.0, 3.35]),
        Zombie | Husk | Drowned | ZombieVillager | Piglin | ZombifiedPiglin => {
            shape(0.75, [16.0, 0.0])
        }
        // Half as large again as the body's half, on the same neck.
        Villager if big_head(kind) => shape(0.75, [15.5, 0.0]),
        // These shrink as one.
        Axolotl | Bee | Villager | Strider => shape(0.5, [24.0, 0.0]),
        _ => return None,
    })
}

fn old_game() -> bool {
    static ACTIVE: LazyLock<bool> = LazyLock::new(|| pomme_modpack::active().is_some());
    *ACTIVE
}

pub(super) fn camel_shape() -> CamelShape {
    if old_game() {
        CamelShape::Old
    } else {
        CamelShape::Native
    }
}

/// Whether the babies of `kind` have their parents' parts, and so move like
/// them.
pub(super) fn has_adult_shaped_baby(kind: EntityKind) -> bool {
    old_game() && (baby_shape(kind).is_some() || is_llama(kind) || kind == EntityKind::Camel)
}

/// The model `info`'s animation is worked out for: a shrunk baby's parts are
/// moved from where its parents' rest.
pub(super) fn at_rest<'a>(
    entry: &'a MobEntry,
    variant: &'a MobVariant,
    info: &EntityRenderInfo,
) -> &'a BakedEntityModel {
    let shrunk = info.is_baby && has_adult_shaped_baby(info.entity_kind);
    let adult = entry.adult_variants.first().filter(|_| shrunk);
    &adult.unwrap_or(variant).model
}

/// The part `bake_root_scaled` hangs all others on.
fn scaled_root(model: &BakedEntityModel) -> Option<usize> {
    let first = model.parts.first()?;
    (first.name == "root" && first.cubes.is_empty()).then_some(0)
}

fn shrunk(mut model: BakedEntityModel, shape: Shape) -> BakedEntityModel {
    let root = scaled_root(&model);
    for (part, scale) in model.parts.iter_mut().zip(&mut model.part_scales) {
        if part.parent != root {
            continue;
        }
        let (by, moved) = if part.name == shape.head {
            (shape.head_scale, Vec3::new(0.0, shape.head_y, shape.head_z))
        } else {
            (shape.body_scale, Vec3::new(0.0, shape.body_y, 0.0))
        };
        part.offset = (part.offset + moved) * by;
        *scale *= by;
    }
    model
}

/// `HorseModel`'s baby legs: 5.5 longer at both ends.
fn with_long_legs(mut model: BakedEntityModel) -> BakedEntityModel {
    const LONGER: f32 = 5.5 / 16.0;
    for (part, &(start, count)) in model.parts.iter().zip(&model.part_ranges) {
        if !part.name.ends_with("_leg") {
            continue;
        }
        let range = start as usize..(start + count) as usize;
        let Some(vertices) = model.vertices.get_mut(range) else {
            continue;
        };
        let ys = vertices.iter().map(|vertex| vertex.position[1]);
        let middle = ys.clone().fold(f32::MAX, f32::min) + ys.fold(f32::MIN, f32::max);
        for vertex in vertices {
            let y = &mut vertex.position[1];
            *y += LONGER.copysign(*y - middle / 2.0);
        }
    }
    model
}

/// A baby chicken's, as many as the native version has.
const CHICKENS: &[&[ResourceId]] = &[CHICKEN; 3];
const CHICKEN: &[ResourceId] = &[
    resource_id!("minecraft:textures/entity/chicken/chicken_temperate.png"),
    resource_id!("minecraft:textures/entity/chicken.png"),
];

fn baby(def: &MobDef, shape: Shape) -> Option<VariantDef> {
    let adult = def.adult.first()?;
    let mut model = adult.model.clone();
    if shape.head == "head_parts" {
        model = with_long_legs(model);
    }
    Some(VariantDef {
        model: shrunk(model, shape),
        tex_variants: match def.kind {
            EntityKind::Chicken => CHICKENS,
            _ => adult.tex_variants,
        },
        ..*adult
    })
}

const COW: &[ResourceId] = &[
    resource_id!("minecraft:textures/entity/cow/cow.png"),
    resource_id!("vanilla-1.20.1:textures/entity/cow/cow.png"),
];
const RED_MOOSHROOM: &[ResourceId] = &[
    resource_id!("minecraft:textures/entity/cow/red_mooshroom.png"),
    resource_id!("vanilla-1.20.1:textures/entity/cow/red_mooshroom.png"),
];
const BROWN_MOOSHROOM: &[ResourceId] = &[
    resource_id!("minecraft:textures/entity/cow/brown_mooshroom.png"),
    resource_id!("vanilla-1.20.1:textures/entity/cow/brown_mooshroom.png"),
];
const PIG: &[ResourceId] = &[
    resource_id!("minecraft:textures/entity/pig/pig.png"),
    resource_id!("vanilla-1.20.1:textures/entity/pig/pig.png"),
];

/// The textures of a mob whose model was another one, for each of the
/// variants the native version has.
fn old_textures(kind: EntityKind) -> Option<&'static [&'static [ResourceId]]> {
    match kind {
        EntityKind::Cow => Some(&[COW; 3]),
        EntityKind::Mooshroom => Some(&[RED_MOOSHROOM, BROWN_MOOSHROOM]),
        EntityKind::Pig => Some(&[PIG]),
        _ => None,
    }
}

/// What `CowModel` and `PigModel` were: a texture half as high, all legs
/// alike, and a cow without a muzzle.
fn old_model(kind: EntityKind, model: &BakedEntityModel) -> BakedEntityModel {
    let mut parts = model.parts.clone();
    for part in &mut parts {
        for cube in &mut part.cubes {
            cube.mirror = false;
        }
        if kind == EntityKind::Pig {
            continue;
        }
        if part.name == "head" {
            part.cubes.retain(|cube| cube.size.to_array() != MUZZLE);
            for horn in part.cubes.iter_mut().skip(1) {
                horn.origin.z = -4.0;
            }
        } else if part.name.ends_with("front_leg") {
            part.offset.z = -6.0;
        }
    }
    bake_model(parts, 64, 32)
}
const MUZZLE: [f32; 3] = [6.0, 3.0, 1.0];

/// Gives `def` what it had in the pack's game.
pub(super) fn restore(def: &mut MobDef, resources: &dyn ResourceManager) {
    if !old_game() {
        return;
    }
    // An older export has no old textures.
    if let Some(textures) = old_textures(def.kind)
        && let Some(adult) = def.adult.first_mut()
        && textures.iter().all(|keys| {
            let mut keys = keys.iter();
            keys.any(|key| super::util::load_asset_png(resources, key).is_some())
        })
    {
        adult.model = old_model(def.kind, &adult.model);
        adult.tex_variants = textures;
    }
    // `CamelModel.renderToBuffer` shrinks a baby as a whole.
    if def.kind == EntityKind::Camel
        && let Some(adult) = def.adult.first_mut()
    {
        adult.model = bake_camel_model(CamelShape::Old, 1.0);
        def.baby = Some(VariantDef {
            model: bake_camel_model(CamelShape::Old, 0.45),
            ..*adult
        });
    }
    if is_llama(def.kind) {
        def.baby = def.adult.first().map(|adult| VariantDef {
            model: baby_llama(adult.model.clone()),
            ..*adult
        });
    }
    let Some(shape) = baby_shape(def.kind) else {
        return;
    };
    def.baby = baby(def, shape);
    // A lamb may have an undercoat too, which a newer one lacks.
    let undercoat = usize::from(def.kind == EntityKind::Sheep);
    let shown = def.baby_overlays.len() + undercoat;
    let overlays = def.adult_overlays.iter().take(shown);
    def.baby_overlays = overlays
        .map(|adult| VariantDef {
            model: shrunk(adult.model.clone(), shape),
            ..*adult
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_fits_its_mob() {
        for def in super::super::mob_definitions() {
            let Some(shape) = baby_shape(def.kind) else {
                continue;
            };
            let parts = &def.adult[0].model.parts;
            let root = scaled_root(&def.adult[0].model);
            let roots = parts.iter().filter(|part| part.parent == root);
            let head = roots.clone().any(|part| part.name == shape.head);
            let whole = shape.head_scale == shape.body_scale;
            assert!(head || whole, "{:?} has no {}", def.kind, shape.head);
            assert!(roots.count() > 0);
            assert!(def.baby_overlays.len() <= def.adult_overlays.len());
        }
    }

    #[test]
    fn babies_stand_on_the_ground() {
        for def in super::super::mob_definitions() {
            let Some(shape) = baby_shape(def.kind) else {
                continue;
            };
            let lowest = |model: &BakedEntityModel| {
                let poses = model.compute_part_transforms(&Default::default());
                let points =
                    model
                        .part_ranges
                        .iter()
                        .zip(poses)
                        .flat_map(|(&(start, count), pose)| {
                            let range = start as usize..(start + count) as usize;
                            model.vertices[range]
                                .iter()
                                .map(move |v| pose.transform_point3(v.position.into()).y)
                        });
                points.fold(f32::MAX, f32::min)
            };
            let adult = lowest(&def.adult[0].model);
            if adult.abs() > 0.02 {
                continue;
            }
            let baby = lowest(&baby(&def, shape).unwrap().model);
            // A foal's legs reach 0.8 pixels into the ground, in 1.20.1 too.
            assert!(baby.abs() < 0.06, "{:?} stands at {baby}", def.kind);
        }
    }

    #[test]
    fn the_old_cow_has_no_muzzle() {
        let cow = crate::renderer::entity_model::bake_cow_model();
        let old = old_model(EntityKind::Cow, &cow);
        let head = old.parts.iter().find(|part| part.name == "head").unwrap();
        let sizes: Vec<_> = head.cubes.iter().map(|cube| cube.size.to_array()).collect();
        assert_eq!(sizes, [[8.0, 8.0, 6.0], [1.0, 3.0, 1.0], [1.0, 3.0, 1.0]]);
    }
}
