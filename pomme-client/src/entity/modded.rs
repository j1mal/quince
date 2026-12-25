//! Entity types of mods that behave as a vanilla kind, in their own textures
//! and size. `EntityKind` is closed, so such an entity has the vanilla kind
//! and a [`Look`] beside it. `modded/compat/<mod>.json` declares
//! them; docs/modded/entities.md describes the format.

use std::collections::HashMap;
use std::sync::OnceLock;

use pomme_registry::builtin::EntityKind;

use super::LivingEntity;
use super::dimensions::EntityDimensions;
use crate::compat::FILES as DECLARED;
use crate::renderer::texture_pool;
use crate::resources::ResourceId;

/// Where the translation puts the entity data entry choosing a [`Look`]'s
/// variant, or an old vanilla boat's wood. No entity's own data gets there.
pub const VARIANT_INDEX: u8 = 0xFE;
/// Where it puts the health of a mod's mob that an interaction stands in for.
pub const HEALTH_INDEX: u8 = 0xFD;

/// `Boat.Type`, by the id its data had until 1.21.2 gave each wood its own
/// entity type.
const BOAT_TYPES: [(EntityKind, EntityKind); 9] = [
    (EntityKind::OakBoat, EntityKind::OakChestBoat),
    (EntityKind::SpruceBoat, EntityKind::SpruceChestBoat),
    (EntityKind::BirchBoat, EntityKind::BirchChestBoat),
    (EntityKind::JungleBoat, EntityKind::JungleChestBoat),
    (EntityKind::AcaciaBoat, EntityKind::AcaciaChestBoat),
    (EntityKind::CherryBoat, EntityKind::CherryChestBoat),
    (EntityKind::DarkOakBoat, EntityKind::DarkOakChestBoat),
    (EntityKind::MangroveBoat, EntityKind::MangroveChestBoat),
    (EntityKind::BambooRaft, EntityKind::BambooChestRaft),
];

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    like: String,
    size: [f32; 2],
    texture: String,
    #[serde(default)]
    variants: Vec<String>,
    variant_index: Option<u8>,
}

/// A mod's entity type that behaves as `kind`.
#[derive(Debug, PartialEq)]
pub struct ModdedEntity {
    pub kind: EntityKind,
    size: EntityDimensions,
    /// The entity data entry holding its variant, an int `kind` doesn't have:
    /// the entries after it sit one higher than `kind`'s.
    pub variant_index: Option<u8>,
    variants: usize,
    /// Where its first texture is among [`Declared::textures`].
    first_texture: usize,
}

#[derive(Default)]
struct Declared {
    types: HashMap<String, ModdedEntity>,
    textures: HashMap<EntityKind, Vec<&'static [ResourceId]>>,
}

/// A mod's compat file. Its other sections are for other parts of the client.
#[derive(serde::Deserialize)]
struct CompatFile {
    #[serde(default)]
    entities: std::collections::BTreeMap<String, Declaration>,
}

impl Declared {
    fn load(files: &[(&str, &str)], exists: impl Fn(&str) -> bool) -> Self {
        let mut declared = Self::default();
        for (namespace, json) in files {
            if let Err(error) = declared.add(namespace, json, &exists) {
                tracing::error!("Entities of {namespace}: {error}");
            }
        }
        declared
    }

    fn add(
        &mut self,
        namespace: &str,
        json: &str,
        exists: impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        let file: CompatFile = serde_json::from_str(json).map_err(|error| error.to_string())?;
        for (path, declaration) in file.entities {
            let name = format!("{namespace}:{path}");
            if !exists(&name) {
                continue;
            }
            let kind = declaration
                .like
                .parse::<EntityKind>()
                .map_err(|_| format!("{name} is like an unknown {}", declaration.like))?;
            let paths = if declaration.variants.is_empty() {
                vec![declaration.texture]
            } else {
                let path = |variant: &String| declaration.texture.replace("{}", variant);
                declaration.variants.iter().map(path).collect()
            };
            let textures = self.textures.entry(kind).or_default();
            let first_texture = textures.len();
            for path in &paths {
                let id = ResourceId::from_parts(namespace, path).map_err(|e| e.to_string())?;
                // The tables are built once and kept for the whole run.
                textures.push(Box::leak(Box::new([id])));
            }
            let [width, height] = declaration.size;
            self.types.insert(
                name,
                ModdedEntity {
                    kind,
                    size: EntityDimensions::scalable(width, height),
                    variant_index: declaration.variant_index,
                    variants: paths.len(),
                    first_texture,
                },
            );
        }
        Ok(())
    }
}

/// The declared types the active pack has.
fn declared() -> Option<&'static Declared> {
    static TYPES: OnceLock<Declared> = OnceLock::new();
    let pack = pomme_modpack::active()?;
    Some(TYPES.get_or_init(|| {
        Declared::load(DECLARED, |name| {
            pack.registries.id_of("entity_type", name).is_some()
        })
    }))
}

/// The declared entity type `name`, `mod:type`.
pub fn of_type(name: &str) -> Option<&'static ModdedEntity> {
    declared()?.types.get(name)
}

/// The textures of every type like `kind`, which its texture pool ends with.
pub fn textures(kind: EntityKind) -> &'static [&'static [ResourceId]] {
    declared()
        .and_then(|declared| declared.textures.get(&kind))
        .map_or(&[], Vec::as_slice)
}

/// What a modded entity has over the vanilla kind it behaves as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    entity: &'static ModdedEntity,
    variant: usize,
}

impl Look {
    pub fn new(entity: &'static ModdedEntity) -> Self {
        Self { entity, variant: 0 }
    }

    /// The first variant stands in for an id there is none of, as the enums
    /// mods model on vanilla's read theirs.
    fn set_variant(&mut self, id: i32) {
        self.variant = usize::try_from(id)
            .ok()
            .filter(|&id| id < self.entity.variants)
            .unwrap_or(0);
    }

    pub fn texture_variant(self) -> u32 {
        let after = self.entity.first_texture + self.variant + 1;
        texture_pool::from_end(textures(self.entity.kind).len().saturating_sub(after))
    }
}

impl LivingEntity {
    /// Its type's size, before age and scale.
    pub fn type_size(&self) -> EntityDimensions {
        self.look.map_or_else(
            || EntityDimensions::of(self.entity_type),
            |look| look.entity.size,
        )
    }

    /// Takes the entry at [`VARIANT_INDEX`]. An old boat becomes the kind its
    /// wood has now.
    pub(super) fn set_look_variant(&mut self, id: i32) {
        if let Some(look) = &mut self.look {
            look.set_variant(id);
        } else if super::is_boat(self.entity_type) {
            let (boat, chest_boat) = usize::try_from(id)
                .ok()
                .and_then(|id| BOAT_TYPES.get(id))
                .copied()
                .unwrap_or(BOAT_TYPES[0]);
            self.entity_type = if super::is_chest_boat(self.entity_type) {
                chest_boat
            } else {
                boat
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::components::{LookDirection, Position};

    fn living(kind: EntityKind) -> LivingEntity {
        LivingEntity::new(
            kind,
            Position::new(0.0, 0.0, 0.0),
            LookDirection::new(0.0, 0.0),
            uuid::Uuid::nil(),
        )
    }

    #[test]
    fn every_declaration_loads() {
        for (namespace, json) in DECLARED {
            Declared::default().add(namespace, json, |_| true).unwrap();
        }
    }

    #[test]
    fn types_like_one_kind_share_its_textures() {
        let json = r#"{"tints": [], "entities": {
            "a": {"like": "oak_boat", "size": [1, 2], "texture": "a/{}.png",
                  "variants": ["x", "y"], "variant_index": 11},
            "b": {"like": "oak_boat", "size": [3, 4], "texture": "b.png"},
            "gone": {"like": "oak_boat", "size": [1, 1], "texture": "c.png"}
        }}"#;
        let declared = Declared::load(&[("mod", json)], |name| name != "mod:gone");
        assert_eq!(declared.types.len(), 2);
        let textures: Vec<_> = declared.textures[&EntityKind::OakBoat]
            .iter()
            .map(|ids| ids[0].to_string())
            .collect();
        assert_eq!(textures, ["mod:a/x.png", "mod:a/y.png", "mod:b.png"]);
        let b = &declared.types["mod:b"];
        assert_eq!((b.first_texture, b.variants, b.variant_index), (2, 1, None));
        assert_eq!(b.size, EntityDimensions::scalable(3.0, 4.0));
    }

    #[test]
    fn a_bad_declaration_leaves_the_others() {
        let good = r#"{"entities": {"a": {"like": "pig", "size": [1, 1], "texture": "a.png"}}}"#;
        let bad = r#"{"entities": {"a": {"like": "pgi", "size": [1, 1], "texture": "a.png"}}}"#;
        let declared = Declared::load(&[("bad", bad), ("good", good)], |_| true);
        assert_eq!(declared.types.len(), 1);
    }

    #[test]
    fn a_variant_out_of_range_is_the_first() {
        let entity: &'static ModdedEntity = Box::leak(Box::new(ModdedEntity {
            kind: EntityKind::OakBoat,
            size: EntityDimensions::scalable(2.0, 1.0),
            variant_index: Some(11),
            variants: 3,
            first_texture: 0,
        }));
        let mut boat = living(EntityKind::OakBoat);
        boat.look = Some(Look::new(entity));
        assert_eq!(boat.type_size(), entity.size);
        for (id, variant) in [(2, 2), (3, 0), (1, 1), (-1, 0)] {
            boat.set_look_variant(id);
            assert_eq!(boat.look.unwrap().variant, variant);
            assert_eq!(boat.entity_type, EntityKind::OakBoat);
        }
    }

    #[test]
    fn an_old_boat_takes_its_woods_kind() {
        let mut boat = living(EntityKind::OakBoat);
        let mut chest_boat = living(EntityKind::OakChestBoat);
        for (id, kinds) in [(6, BOAT_TYPES[6]), (8, BOAT_TYPES[8]), (99, BOAT_TYPES[0])] {
            boat.set_look_variant(id);
            chest_boat.set_look_variant(id);
            assert_eq!((boat.entity_type, chest_boat.entity_type), kinds);
        }
    }
}
