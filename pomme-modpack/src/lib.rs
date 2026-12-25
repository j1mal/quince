//! Reads a mod pack export: what the exporter mod wrote about one modded
//! server. The format is described in `docs/modded/pack-format.md`.

mod renumber;

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

pub use renumber::names_by_id;

/// The export format this build reads.
pub const FORMAT: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("{path}: its blocks don't match the server's ids")]
    Renumber { path: PathBuf },
    #[error("mod pack export has format {found}, this build reads {FORMAT}")]
    Format { found: u32 },
}

/// `pack.json`.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub minecraft: String,
    pub protocol: i32,
    pub loader: String,
    pub loader_version: String,
    #[serde(default)]
    pub mods: Vec<Mod>,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct Mod {
    pub id: String,
    pub version: String,
}

impl Manifest {
    /// Reads the manifest of the export at `root` alone, which tells whether
    /// this build can use it without loading its tables.
    pub fn read(root: &Path) -> Result<Self, Error> {
        let manifest: Self = read_json(&root.join("pack.json"))?;
        match manifest.format {
            FORMAT => Ok(manifest),
            found => Err(Error::Format { found }),
        }
    }
}

/// Entry names of every exported registry, where the index is the network id.
/// `minecraft` entries have no namespace; an unused id is `None`.
#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct Registries {
    registries: HashMap<String, Vec<Option<String>>>,
}

impl Registries {
    /// The entries of `registry` (`item`, `block`, ...), empty if not exported.
    pub fn names(&self, registry: &str) -> &[Option<String>] {
        self.registries.get(registry).map_or(&[], Vec::as_slice)
    }

    /// The mods' entries of `registry` in id order. Vanilla's brigadier
    /// argument types are the only names of its own with another namespace.
    pub fn modded(&self, registry: &str) -> impl Iterator<Item = &str> {
        self.names(registry)
            .iter()
            .flatten()
            .map(String::as_str)
            .filter(|name| name.contains(':') && !name.starts_with("brigadier:"))
    }

    pub fn name_of(&self, registry: &str, id: u32) -> Option<&str> {
        self.names(registry).get(id as usize)?.as_deref()
    }

    pub fn id_of(&self, registry: &str, name: &str) -> Option<u32> {
        let index = self
            .names(registry)
            .iter()
            .position(|n| n.as_deref() == Some(name))?;
        u32::try_from(index).ok()
    }
}

type Archive = zip::ZipArchive<BufReader<File>>;

/// One export folder. The large block tables stay on disk until asked for.
#[derive(Clone, Debug)]
pub struct Pack {
    root: PathBuf,
    pub manifest: Manifest,
    pub registries: Registries,
    /// Whether the server's block ids replaced the export's.
    renumbered: bool,
    /// `resources.zip`, opened when first read from; `None` without one.
    archive: Arc<OnceLock<Option<Mutex<Archive>>>>,
}

impl Pack {
    /// Whether the server the pack is from has the mod `id`.
    pub fn has_mod(&self, id: &str) -> bool {
        self.manifest.mods.iter().any(|entry| entry.id == id)
    }

    pub fn load(root: impl Into<PathBuf>) -> Result<Self, Error> {
        let root = root.into();
        let manifest = Manifest::read(&root)?;
        let registries = read_json(&root.join("registries.json"))?;
        let mut pack = Self {
            root,
            manifest,
            registries,
            renumbered: false,
            archive: Arc::default(),
        };
        pack.apply_server_ids();
        Ok(pack)
    }

    /// A Forge 1.20.1 pack with these registries and no files; `""` is an
    /// unused id.
    #[cfg(feature = "test-pack")]
    pub fn for_tests(registries: &[(&str, &[&str])]) -> Self {
        let names = |names: &[&str]| {
            names
                .iter()
                .map(|name| (!name.is_empty()).then(|| name.to_string()))
                .collect()
        };
        Self {
            root: PathBuf::new(),
            manifest: Manifest {
                format: FORMAT,
                minecraft: "1.20.1".to_owned(),
                protocol: 763,
                loader: "forge".to_owned(),
                loader_version: String::new(),
                mods: Vec::new(),
            },
            registries: Registries {
                registries: registries
                    .iter()
                    .map(|(key, entries)| (key.to_string(), names(entries)))
                    .collect(),
            },
            renumbered: false,
            archive: Arc::default(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The resource pack folder holding the mods' assets.
    pub fn resources_dir(&self) -> PathBuf {
        self.root.join("resources")
    }

    /// The same assets as one archive, in exports a client completed. It opens
    /// much faster than a big pack's loose files.
    pub fn resources_zip(&self) -> Option<PathBuf> {
        let path = self.root.join("resources.zip");
        path.is_file().then_some(path)
    }

    /// One file of the mods' assets, `assets/...`, from wherever the export
    /// has them.
    pub fn resource(&self, path: &str) -> std::io::Result<Vec<u8>> {
        let archive = self.archive.get_or_init(|| {
            let path = self.resources_zip()?;
            File::open(&path)
                .map_err(zip::result::ZipError::from)
                .and_then(|file| Archive::new(BufReader::new(file)))
                .inspect_err(|error| tracing::warn!("{}: {error}", path.display()))
                .ok()
                .map(Mutex::new)
        });
        let Some(archive) = archive else {
            return std::fs::read(self.resources_dir().join(path));
        };
        let mut archive = archive.lock().unwrap_or_else(PoisonError::into_inner);
        let mut bytes = Vec::new();
        archive.by_name(path)?.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// Reads one of the export's block tables (`blocks`, `state`, `piston`,
    /// `behavior`), with the ids of the server last joined.
    pub fn table(&self, name: &str) -> Result<Vec<u8>, Error> {
        let path = self.root.join(format!("{name}.json"));
        let json = read(&path)?;
        if !self.renumbered || !matches!(name, "blocks" | "state") {
            return Ok(json);
        }
        let error = |source| Error::Json {
            path: path.clone(),
            source,
        };
        let mut table = serde_json::from_slice(&json).map_err(error)?;
        self.renumber(&mut table)
            .ok_or_else(|| Error::Renumber { path: path.clone() })?;
        serde_json::to_vec(&table).map_err(error)
    }
}

impl Pack {
    /// One of the tables older exports lack, `None` for those. A malformed
    /// one is reported and left out.
    pub fn optional_table<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        let path = self.root.join(format!("{name}.json"));
        if !path.exists() {
            return None;
        }
        read_json(&path)
            .inspect_err(|error| tracing::warn!("mod pack table: {error}"))
            .ok()
    }
}

static ACTIVE: OnceLock<Arc<Pack>> = OnceLock::new();

/// Selects the pack for this run, once, before anything reads a block table.
/// Returns false if one was already selected.
pub fn activate(pack: Pack) -> bool {
    ACTIVE.set(Arc::new(pack)).is_ok()
}

/// The pack this run was started with, if any.
pub fn active() -> Option<&'static Arc<Pack>> {
    ACTIVE.get()
}

fn read(path: &Path) -> Result<Vec<u8>, Error> {
    std::fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, Error> {
    serde_json::from_slice(&read(path)?).map_err(|source| Error::Json {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export(format: u32) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let manifest = format!(
            r#"{{"format":{format},"minecraft":"1.20.1","protocol":763,"loader":"forge",
            "loader_version":"47.4.0","mods":[{{"id":"testmod","version":"1.0.0"}}]}}"#
        );
        std::fs::write(dir.path().join("pack.json"), manifest).unwrap();
        std::fs::write(
            dir.path().join("registries.json"),
            r#"{"registries":{"item":["air",null,"testmod:gear"]}}"#,
        )
        .unwrap();
        dir
    }

    #[test]
    fn resources_come_from_the_archive_if_there_is_one() {
        use std::io::Write;
        let dir = export(FORMAT);
        let loose = dir.path().join("resources/assets");
        std::fs::create_dir_all(&loose).unwrap();
        std::fs::write(loose.join("a"), "loose").unwrap();
        let read = |path| Pack::load(dir.path()).unwrap().resource(path).ok();
        assert_eq!(read("assets/a"), Some(b"loose".to_vec()));
        let file = File::create(dir.path().join("resources.zip")).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("assets/a", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"zipped").unwrap();
        zip.finish().unwrap();
        assert_eq!(read("assets/a"), Some(b"zipped".to_vec()));
        assert_eq!(read("assets/b"), None);
    }

    #[test]
    fn ids_and_names_match_both_ways() {
        let dir = export(FORMAT);
        let pack = Pack::load(dir.path()).unwrap();
        assert_eq!(pack.manifest.mods[0].id, "testmod");
        assert_eq!(pack.registries.name_of("item", 2), Some("testmod:gear"));
        assert_eq!(pack.registries.id_of("item", "testmod:gear"), Some(2));
        assert_eq!(pack.registries.name_of("item", 1), None);
        assert_eq!(pack.registries.name_of("item", 3), None);
        assert!(pack.registries.names("menu").is_empty());
        assert!(pack.registries.modded("item").eq(["testmod:gear"]));
    }

    #[test]
    fn a_missing_or_broken_optional_table_is_none() {
        let dir = export(FORMAT);
        let pack = Pack::load(dir.path()).unwrap();
        let table = || pack.optional_table::<HashMap<String, u32>>("items");
        assert_eq!(table(), None);
        std::fs::write(dir.path().join("items.json"), "{").unwrap();
        assert_eq!(table(), None);
        std::fs::write(dir.path().join("items.json"), r#"{"a": 1}"#).unwrap();
        assert_eq!(table().unwrap()["a"], 1);
    }

    #[test]
    fn another_format_is_refused() {
        let dir = export(FORMAT + 1);
        assert!(matches!(
            Pack::load(dir.path()),
            Err(Error::Format { found }) if found == FORMAT + 1
        ));
    }
}
