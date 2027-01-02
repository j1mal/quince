//! Armour trims. A trim is one grey picture recoloured by the palette of its
//! material (vanilla `PalettedPermutations`): over the armour's icon as
//! `<ns>:trims/items/<piece>_trim_<material>`, and over the armour on its
//! wearer.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};

use pomme_item::ItemStack;
use pomme_item::components::{Equippable, Trim};
use pomme_registry::{Holder, Identifier};

use super::{rhi, util};
use crate::resources::managers::ResourceManager;
use crate::resources::{ResourceContent, ResourceId};
use crate::ui::object_glyph::apply_palette;

/// The atlases that say which palettes there are, now and in 1.20.1.
const ATLASES: [&str; 3] = ["items", "blocks", "armor_trims"];
/// The palettes read and the pictures uploaded at most: a server's data
/// chooses among them.
const MAX_PALETTES: usize = 1024;
const MAX_TEXTURES: usize = 1024;

type Image = (Vec<u8>, u32, u32);

/// The colours of a trim's own picture and those each material gives them.
#[derive(Default)]
pub struct Palettes {
    key: Vec<u8>,
    materials: HashMap<String, Vec<u8>>,
}

impl Palettes {
    pub fn read(resources: &dyn ResourceManager) -> Self {
        let mut found = Self::default();
        for atlas in ATLASES {
            let id = ResourceId::from_parts("minecraft", &format!("atlases/{atlas}.json"));
            let stack = id
                .ok()
                .and_then(|id| resources.get_resource_stack(&id).ok());
            for resource in stack.unwrap_or_default() {
                let json = resource.content().open().ok();
                let json = json.and_then(|json| serde_json::from_reader(json).ok());
                found.add(&json.unwrap_or_default(), &|palette| {
                    palette_ids(palette)
                        .iter()
                        .find_map(|id| Some(util::load_asset_png(resources, id)?.0))
                });
            }
        }
        // Structure Gel names its mods' so in code, which no atlas tells.
        let files = resources.list_resources("textures/trims/color_palettes", &|id| {
            id.path().ends_with(".png")
        });
        for (id, resource) in files.unwrap_or_default() {
            let name = id.path().rsplit('/').next().unwrap_or_default();
            let name = format!("{}-{}", id.namespace(), name.trim_end_matches(".png"));
            if let Some((colors, ..)) = util::load_resource_png(resource.content()) {
                found.insert(name, colors);
            }
        }
        found
    }

    /// Adds a material, unless there is one of the name already.
    fn insert(&mut self, name: String, colors: Vec<u8>) {
        if colors.len() == self.key.len() && self.materials.len() < MAX_PALETTES {
            self.materials.entry(name).or_insert(colors);
        }
    }

    fn add(&mut self, atlas: &serde_json::Value, palette: &dyn Fn(&str) -> Option<Vec<u8>>) {
        let sources = atlas["sources"].as_array();
        for source in sources.into_iter().flatten() {
            let kind = source["type"].as_str().unwrap_or_default();
            if !kind.ends_with("paletted_permutations") {
                continue;
            }
            if self.key.is_empty()
                && let Some(key) = source["palette_key"].as_str().and_then(palette)
            {
                self.key = key;
            }
            let permutations = source["permutations"].as_object();
            for (name, value) in permutations.into_iter().flatten() {
                if self.materials.contains_key(name) || self.materials.len() >= MAX_PALETTES {
                    continue;
                }
                let colors = value.as_str().and_then(palette);
                if let Some(colors) = colors.filter(|colors| colors.len() == self.key.len()) {
                    self.materials.insert(name.clone(), colors);
                }
            }
        }
    }

    /// The sprite `<picture>_<material>`, from the picture `picture` finds.
    pub fn sprite(&self, name: &str, picture: impl Fn(&str) -> Option<Image>) -> Option<Image> {
        name.contains("trims/").then_some(())?;
        name.match_indices('_').find_map(|(at, _)| {
            let colors = self.materials.get(&name[at + 1..])?;
            let (pixels, width, height) = picture(&name[..at])?;
            Some((apply_palette(pixels, &self.key, colors), width, height))
        })
    }

    /// `ArmorTrim.getColorPaletteSuffix`: a material on armour of its own
    /// takes a darker palette if it has one.
    fn on_armor(&self, material: &str, armor: &str) -> Option<&Vec<u8>> {
        let own = material == armor;
        own.then(|| self.materials.get(&format!("{material}_darker")))
            .flatten()
            .or_else(|| self.materials.get(material))
    }
}

/// Where a palette may be: 1.20.1 kept them elsewhere than now.
fn palette_ids(palette: &str) -> Vec<ResourceId> {
    let id = Identifier::new(palette);
    let mut paths = vec![
        format!("textures/{}.png", id.path()),
        format!("textures/palettes/{}.png", id.path()),
    ];
    match id.path().strip_prefix("trims/color_palettes/") {
        Some("trim_palette") => paths.push("textures/palettes/trim_base.png".to_owned()),
        Some(name) => paths.push(format!("textures/palettes/trim/{name}.png")),
        None => {}
    }
    let ids = paths
        .iter()
        .filter_map(|path| ResourceId::from_parts(id.namespace(), path).ok());
    ids.collect()
}

/// The trim of a worn piece: its pattern, and its material's name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WornTrim {
    pattern: String,
    material: String,
}

impl WornTrim {
    // TODO: trims that name registry entries, as servers since 1.20.5 send.
    pub fn of(item: &ItemStack) -> Option<Self> {
        item.component::<Equippable>()?;
        let trim = item.component::<Trim>()?;
        let (Holder::Direct(material), Holder::Direct(pattern)) = (trim.material, trim.pattern)
        else {
            return None;
        };
        Some(Self {
            pattern: pattern.asset_id.to_string(),
            material: material.palette_id.path().to_owned(),
        })
    }
}

/// A trim on armour of one material, on the legs or elsewhere.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    trim: WornTrim,
    armor: String,
    leggings: bool,
}

impl Key {
    /// The trim on the armour item `item`, which is named for its material.
    // TODO: a mod's own `override_armor_materials`, if it names a palette
    // other than `<material>_darker`.
    pub fn on_item(trim: &WornTrim, item: &str, leggings: bool) -> Self {
        let item = Identifier::new(item);
        let (material, _) = item.path().rsplit_once('_').unwrap_or((item.path(), ""));
        let armor = match material {
            "golden" => "gold",
            other => other,
        };
        Self {
            trim: trim.clone(),
            armor: armor.to_owned(),
            leggings,
        }
    }
}

struct Uploaded {
    texture: rhi::backend::Texture,
    set: rhi::backend::BindGroup,
}

/// The worn trims' textures, each made the first time it is asked for.
#[derive(Default)]
pub struct WornTrims {
    palettes: Palettes,
    pictures: HashMap<ResourceId, ResourceContent>,
    /// `None` for one that can't be made.
    uploaded: HashMap<Key, Option<Uploaded>>,
    wanted: Mutex<HashSet<Key>>,
}

impl WornTrims {
    pub fn read(resources: &dyn ResourceManager) -> Self {
        let pictures = resources
            .list_resources("textures/trims", &|id| id.path().ends_with(".png"))
            .unwrap_or_default();
        Self {
            palettes: Palettes::read(resources),
            pictures: pictures
                .into_iter()
                .map(|(id, resource)| (id, resource.content().clone()))
                .collect(),
            ..Self::default()
        }
    }

    /// The texture of `trim` on armour of the asset `armor`; from the frame
    /// after it is first asked for.
    pub fn get(
        &self,
        trim: &WornTrim,
        armor: &str,
        leggings: bool,
    ) -> Option<rhi::backend::BindGroup> {
        let key = Key {
            trim: trim.clone(),
            armor: Identifier::new(armor).path().to_owned(),
            leggings,
        };
        self.texture(&key)
    }

    /// [`Self::get`] by its key.
    pub fn texture(&self, key: &Key) -> Option<rhi::backend::BindGroup> {
        match self.uploaded.get(key) {
            Some(uploaded) => uploaded.as_ref().map(|uploaded| uploaded.set),
            None => {
                let mut wanted = self.wanted.lock().unwrap_or_else(PoisonError::into_inner);
                wanted.insert(key.clone());
                None
            }
        }
    }

    /// Makes the textures asked for since the last call.
    pub fn upload(
        &mut self,
        device: &rhi::backend::Device,
        layout: rhi::backend::BindGroupLayout,
        sampler: rhi::backend::Sampler,
    ) {
        let wanted = self
            .wanted
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        for key in std::mem::take(wanted) {
            if self.uploaded.len() >= MAX_TEXTURES {
                break;
            }
            let uploaded = self.picture(&key).map(|(pixels, width, height)| {
                let texture =
                    util::create_sampled_texture(device, "armor_trim", &pixels, width, height);
                let set = util::create_texture_group(device, layout, texture.handle(), sampler);
                Uploaded { texture, set }
            });
            self.uploaded.insert(key, uploaded);
        }
    }

    fn picture(&self, key: &Key) -> Option<Image> {
        let colors = self.palettes.on_armor(&key.trim.material, &key.armor)?;
        let mut ids = pattern_ids(&key.trim.pattern, key.leggings).into_iter();
        let content = ids.find_map(|id| self.pictures.get(&id))?;
        let (pixels, width, height) = util::load_resource_png(content)?;
        let pixels = apply_palette(pixels, &self.palettes.key, colors);
        Some((pixels, width, height))
    }

    pub fn destroy(&mut self, device: &rhi::backend::Device) {
        for (_, uploaded) in self.uploaded.drain() {
            if let Some(mut uploaded) = uploaded {
                std::mem::take(&mut uploaded.texture).destroy(device);
                uploaded.set.destroy(device);
            }
        }
    }
}

/// Where a pattern's picture may be: now, and in 1.20.1.
fn pattern_ids(pattern: &str, leggings: bool) -> Vec<ResourceId> {
    let id = Identifier::new(pattern);
    let (folder, suffix) = if leggings {
        ("humanoid_leggings", "_leggings")
    } else {
        ("humanoid", "")
    };
    let paths = [
        format!("textures/trims/entity/{folder}/{}.png", id.path()),
        format!("textures/trims/models/armor/{}{suffix}.png", id.path()),
    ];
    let ids = paths
        .iter()
        .filter_map(|path| ResourceId::from_parts(id.namespace(), path).ok());
    ids.collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn palettes() -> Palettes {
        let mut palettes = Palettes::default();
        let atlas = json!({"sources": [
            {"type": "directory"},
            {
                "type": "minecraft:paletted_permutations",
                "palette_key": "key",
                "permutations": {"gold": "gold", "gold_darker": "dark", "short": "short"},
            },
        ]});
        palettes.add(&atlas, &|name| {
            Some(match name {
                "key" => vec![1, 1, 1, 255],
                "gold" => vec![200, 150, 0, 255],
                "dark" => vec![100, 75, 0, 255],
                _ => vec![0; 2],
            })
        });
        palettes
    }

    #[test]
    fn sprites_take_the_colors_of_their_material() {
        let palettes = palettes();
        let picture =
            |name: &str| (name == "trims/items/helmet_trim").then(|| (vec![1, 1, 1, 255], 1, 1));
        let pixels = |name: &str| Some(palettes.sprite(name, picture)?.0);
        let gold = pixels("trims/items/helmet_trim_gold");
        assert_eq!(gold, Some(vec![200, 150, 0, 255]));
        let darker = pixels("trims/items/helmet_trim_gold_darker");
        assert_eq!(darker, Some(vec![100, 75, 0, 255]));
        assert_eq!(pixels("trims/items/helmet_trim_short"), None);
        assert_eq!(pixels("item/iron_helmet"), None);
    }

    #[test]
    fn a_material_is_darker_on_its_own_armor() {
        let palettes = palettes();
        let red = |armor| palettes.on_armor("gold", armor).map(|colors| colors[0]);
        assert_eq!(red("gold"), Some(100));
        assert_eq!(red("iron"), Some(200));
        assert_eq!(palettes.on_armor("nope", "iron"), None);
    }
}
