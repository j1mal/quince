//! A mod pack's assets over the block models and the block and item textures
//! of the game its server runs. Newer versions changed some of both, and the
//! export carries that game's own under [`NAMESPACE`]. Over both go the block
//! models that a mod swaps in while the game runs, whatever the packs say:
//! `blockstates` and `models` in `modded/compat/<mod>.json`.

use std::collections::{HashMap, HashSet};
use std::io;
use std::rc::Rc;
use std::sync::LazyLock;

use serde_json::Value;

use super::{IoSupplier, PackMetadataResources, PackResources, PackType, ResourceOutput};
use crate::resources::packs::{PackLocationInfo, PackMetadata, ResourcesSupplier};
use crate::resources::resource::{ReadStream, ResourceId};

const NAMESPACE: &str = "vanilla-1.20.1";
const FOLDERS: [&str; 4] = [
    "models/block",
    "textures/block",
    "textures/entity",
    "textures/item",
];
/// Laid out for a model the native version no longer has.
const OTHER_LAYOUT: [&str; 1] = ["textures/entity/slime/magmacube.png"];

pub(crate) struct ModPackSupplier(pub(crate) Rc<dyn ResourcesSupplier>);

impl ResourcesSupplier for ModPackSupplier {
    fn open_metadata(
        &self,
        location: &PackLocationInfo,
    ) -> io::Result<Rc<dyn PackMetadataResources>> {
        self.0.open_metadata(location)
    }

    fn open_resources(
        &self,
        location: &PackLocationInfo,
        metadata: &PackMetadata,
    ) -> io::Result<Vec<Rc<dyn PackResources>>> {
        let mods = self.0.open_resources(location, metadata)?;
        let old = mods
            .iter()
            .map(|pack| Rc::new(OldGame(pack.clone())) as Rc<dyn PackResources>);
        let swapped = mods
            .iter()
            .map(|pack| Rc::new(Swapped(pack.clone())) as Rc<dyn PackResources>);
        Ok(old.chain(mods.iter().cloned()).chain(swapped).collect())
    }
}

/// The blocks the old game had under another name, which its packs' block
/// states still use.
const RENAMED: [(&str, &str); 2] = [
    ("short_grass", "minecraft:grass"),
    ("iron_chain", "minecraft:chain"),
];

/// The game's block states and models that others stand in for: [`RENAMED`] or
/// a mod's, which win.
static SWAPPED: LazyLock<HashMap<String, ResourceId>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        blockstates: HashMap<String, String>,
        /// Models by path, such as `item/bundle`.
        #[serde(default)]
        models: HashMap<String, String>,
    }
    let files = crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok());
    let renamed = RENAMED.map(|(block, own)| (block.to_owned(), own.to_owned()));
    let swapped = renamed
        .into_iter()
        .map(|names| ("blockstates", names))
        .chain(files.flat_map(|file| {
            let models = file.models.into_iter().map(|names| ("models", names));
            let states = file.blockstates.into_iter();
            states.map(|names| ("blockstates", names)).chain(models)
        }))
        .filter_map(|(folder, (name, own))| {
            let (namespace, path) = own.split_once(':')?;
            let own = ResourceId::from_parts(namespace, &format!("{folder}/{path}.json"));
            Some((format!("{folder}/{name}.json"), own.ok()?))
        });
    swapped.collect()
});

/// Mob textures drawn a little differently since, or that packs change, under
/// the names the old game had for them.
const RENAMED_TEXTURES: [(&str, &str); 4] = [
    (
        "textures/entity/beacon/beacon_beam.png",
        "textures/entity/beacon_beam.png",
    ),
    (
        "textures/entity/blaze/blaze.png",
        "textures/entity/blaze.png",
    ),
    (
        "textures/entity/equipment/wings/elytra.png",
        "textures/entity/elytra.png",
    ),
    (
        "textures/entity/sheep/sheep_wool.png",
        "textures/entity/sheep/sheep_fur.png",
    ),
];

fn old_name(path: &str) -> Option<&'static str> {
    let named = |(new, old): &(&str, &'static str)| (*new == path).then_some(*old);
    RENAMED_TEXTURES.iter().find_map(named)
}

struct Swapped(Rc<dyn PackResources>);

impl PackMetadataResources for Swapped {
    fn location(&self) -> &PackLocationInfo {
        self.0.location()
    }

    fn get_root_resource(&self, _path: &[&str]) -> io::Result<Option<IoSupplier<ReadStream>>> {
        Ok(None)
    }

    fn metadata_section_json(&self, _name: &str) -> io::Result<Option<Value>> {
        Ok(None)
    }

    fn close(&self) -> io::Result<()> {
        Ok(())
    }
}

impl PackResources for Swapped {
    fn get_resource(
        &self,
        pack_type: PackType,
        id: &ResourceId,
    ) -> io::Result<Option<IoSupplier<ReadStream>>> {
        if id.namespace() != "minecraft" {
            return Ok(None);
        }
        if let Some(old) = old_name(id.path()) {
            let old = ResourceId::from_parts("minecraft", old).map_err(io::Error::other)?;
            return self.0.get_resource(pack_type, &old);
        }
        match SWAPPED.get(id.path()) {
            Some(own) => self.0.get_resource(pack_type, own),
            None => Ok(None),
        }
    }

    fn list_resources(
        &self,
        pack_type: PackType,
        namespace: &str,
        directory: &str,
        output: &mut ResourceOutput<'_>,
    ) -> io::Result<()> {
        if namespace != "minecraft" {
            return Ok(());
        }
        let within = |path: &str| {
            path.strip_prefix(directory)
                .is_some_and(|rest| rest.starts_with('/'))
        };
        for (path, own) in SWAPPED.iter().filter(|(path, _)| within(path)) {
            if let Some(file) = self.0.get_resource(pack_type, own)?
                && let Ok(id) = ResourceId::from_parts("minecraft", path)
            {
                output(id, file);
            }
        }
        Ok(())
    }

    fn get_namespaces(&self, _pack_type: PackType) -> io::Result<HashSet<String>> {
        Ok(HashSet::from(["minecraft".to_owned()]))
    }
}

/// Shows the old game's files under their usual names.
struct OldGame(Rc<dyn PackResources>);

fn covered(path: &str) -> bool {
    let in_folder = |folder: &&str| {
        path.strip_prefix(*folder)
            .is_some_and(|rest| rest.starts_with('/'))
    };
    FOLDERS.iter().any(in_folder) && !OTHER_LAYOUT.contains(&path)
}

impl PackMetadataResources for OldGame {
    fn location(&self) -> &PackLocationInfo {
        self.0.location()
    }

    fn get_root_resource(&self, _path: &[&str]) -> io::Result<Option<IoSupplier<ReadStream>>> {
        Ok(None)
    }

    fn metadata_section_json(&self, _name: &str) -> io::Result<Option<Value>> {
        Ok(None)
    }

    /// The pack itself is a layer of its own, and closed as one.
    fn close(&self) -> io::Result<()> {
        Ok(())
    }
}

impl PackResources for OldGame {
    fn get_resource(
        &self,
        pack_type: PackType,
        id: &ResourceId,
    ) -> io::Result<Option<IoSupplier<ReadStream>>> {
        if id.namespace() != "minecraft" || !covered(id.path()) {
            return Ok(None);
        }
        let path = old_name(id.path()).unwrap_or(id.path());
        let old = ResourceId::from_parts(NAMESPACE, path).map_err(io::Error::other)?;
        self.0.get_resource(pack_type, &old)
    }

    fn list_resources(
        &self,
        pack_type: PackType,
        namespace: &str,
        directory: &str,
        output: &mut ResourceOutput<'_>,
    ) -> io::Result<()> {
        if namespace != "minecraft" {
            return Ok(());
        }
        self.0
            .list_resources(pack_type, NAMESPACE, directory, &mut |id, supplier| {
                if covered(id.path())
                    && let Ok(id) = ResourceId::from_parts("minecraft", id.path())
                {
                    output(id, supplier);
                }
            })
    }

    fn get_namespaces(&self, _pack_type: PackType) -> io::Result<HashSet<String>> {
        Ok(HashSet::from(["minecraft".to_owned()]))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::resources::pack_resources::PathPackResources;
    use crate::resources::test_dir::TempDir;

    #[test]
    fn a_mods_own_model_wins() {
        let temp = TempDir::new().unwrap();
        for namespace in ["minecraft", "vanillabackport"] {
            let folder = temp.0.join("assets").join(namespace).join("blockstates");
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("hay_block.json"), namespace).unwrap();
        }
        let grass = temp.0.join("assets/minecraft/blockstates/grass.json");
        fs::write(grass, "grass").unwrap();
        let swapped = Swapped(Rc::new(PathPackResources::new(
            PackLocationInfo::test("swapped"),
            temp.0.clone(),
        )));
        let read = |path: &str| {
            let id = ResourceId::from_parts("minecraft", path).unwrap();
            let file = swapped
                .get_resource(PackType::ClientResources, &id)
                .unwrap()?;
            let mut text = String::new();
            io::Read::read_to_string(&mut file().unwrap(), &mut text).unwrap();
            Some(text)
        };
        assert_eq!(
            read("blockstates/hay_block.json").as_deref(),
            Some("vanillabackport")
        );
        assert_eq!(
            read("blockstates/short_grass.json").as_deref(),
            Some("grass")
        );
        // A block the mod has no file for keeps its own.
        assert_eq!(read("blockstates/repeater.json"), None);
        assert_eq!(read("blockstates/stone.json"), None);
        // A pack's texture under the name the old game had for it.
        let blaze = temp.0.join("assets/minecraft/textures/entity/blaze.png");
        fs::create_dir_all(blaze.parent().unwrap()).unwrap();
        fs::write(blaze, "blaze").unwrap();
        assert_eq!(
            read("textures/entity/blaze/blaze.png").as_deref(),
            Some("blaze")
        );
    }

    #[test]
    fn shows_only_the_old_games_block_and_item_files() {
        let temp = TempDir::new().unwrap();
        for path in [
            "vanilla-1.20.1/models/block/torch.json",
            "vanilla-1.20.1/textures/block/hay.png",
            "vanilla-1.20.1/textures/entity/slime/magmacube.png",
            "vanilla-1.20.1/textures/gui/icons.png",
            "minecraft/models/block/of_a_mod.json",
        ] {
            let path = temp.0.join("assets").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"{}").unwrap();
        }
        let old = OldGame(Rc::new(PathPackResources::new(
            PackLocationInfo::test("old-game"),
            temp.0.clone(),
        )));
        let found = |namespace: &str, path: &str| {
            let id = ResourceId::from_parts(namespace, path).unwrap();
            old.get_resource(PackType::ClientResources, &id)
                .unwrap()
                .is_some()
        };
        assert!(found("minecraft", "models/block/torch.json"));
        assert!(found("minecraft", "textures/block/hay.png"));
        assert!(!found("minecraft", "textures/entity/slime/magmacube.png"));
        assert!(!found("minecraft", "textures/gui/icons.png"));
        assert!(!found("minecraft", "models/block/of_a_mod.json"));
        assert!(!found("other", "models/block/torch.json"));
        let mut listed = Vec::new();
        for folder in ["textures", "models"] {
            old.list_resources(
                PackType::ClientResources,
                "minecraft",
                folder,
                &mut |id, _| listed.push(id.to_string()),
            )
            .unwrap();
        }
        assert_eq!(
            listed,
            [
                "minecraft:textures/block/hay.png",
                "minecraft:models/block/torch.json"
            ]
        );
    }
}
