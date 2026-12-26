//! PrismLauncher's Forge 1.20.1 packs, one of which may be what a server
//! runs. Prism does all the installing; its folders are only read here.

use std::collections::HashMap;
use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;
use serde_json::Value;

/// How often the folders are looked through again.
const AGAIN: Duration = Duration::from_secs(3);
/// Jars inside jars inside jars; Forge's own nesting ends well before.
const MAX_DEPTH: u32 = 3;
/// The most read of a text file, and of a jar inside another.
const MAX_TEXT: u64 = 1 << 20;
const MAX_NESTED: u64 = 64 << 20;
/// What the helper's temporary copies are called.
const COPY: &str = "quince-export-";

#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    /// Its folder's name, which is what Prism knows it by.
    pub id: String,
    pub title: String,
    /// The pack's own version, if it was installed from a site.
    pub version: Option<String>,
    /// Versions by mod id.
    pub mods: HashMap<String, String>,
}

/// The Forge 1.20.1 packs, kept up to date until this is dropped. `None` until
/// they were first read.
#[derive(Clone)]
pub struct Watch(Arc<Mutex<Option<Vec<Instance>>>>);

type Mods = Vec<(String, String)>;
/// Mods by jar, its size and its time, so that only new ones are opened.
type Jars = HashMap<(PathBuf, u64, Option<SystemTime>), Mods>;

impl Watch {
    pub fn start() -> Self {
        let found = Arc::new(Mutex::new(None));
        let kept: Weak<_> = Arc::downgrade(&found);
        let watch = move || {
            let mut jars = Jars::new();
            loop {
                let now = folder().map(|dir| instances(&dir, &mut jars));
                let Some(found) = kept.upgrade() else { return };
                *found.lock() = Some(now.unwrap_or_default());
                drop(found);
                std::thread::sleep(AGAIN);
            }
        };
        let thread = std::thread::Builder::new().name("prism".into());
        if let Err(error) = thread.spawn(watch) {
            tracing::error!("Couldn't look for PrismLauncher's packs: {error}");
        }
        Self(found)
    }

    pub fn get(&self) -> Option<Vec<Instance>> {
        self.0.lock().clone()
    }

    #[cfg(test)]
    pub fn fixed(instances: Vec<Instance>) -> Self {
        Self(Arc::new(Mutex::new(Some(instances))))
    }
}

/// The program, as `add-pack.ps1` finds it.
pub fn program() -> Option<PathBuf> {
    let places = [("LOCALAPPDATA", "Programs"), ("ProgramFiles", "")];
    places.into_iter().find_map(|(variable, under)| {
        let base = PathBuf::from(std::env::var_os(variable)?);
        let exe = base.join(under).join("PrismLauncher/prismlauncher.exe");
        exe.is_file().then_some(exe)
    })
}

/// Opens Prism's window.
pub fn open() {
    let Some(program) = program() else { return };
    if let Err(error) = std::process::Command::new(program).spawn() {
        tracing::error!("Couldn't open PrismLauncher: {error}");
    }
}

/// The folder of Prism's instances.
fn folder() -> Option<PathBuf> {
    let data = PathBuf::from(std::env::var_os("APPDATA")?).join("PrismLauncher");
    let settings = text(&data.join("prismlauncher.cfg")).unwrap_or_default();
    let dir = setting(&settings, "InstanceDir").unwrap_or_else(|| "instances".to_owned());
    Some(data.join(dir))
}

fn instances(dir: &Path, jars: &mut Jars) -> Vec<Instance> {
    let mut old = std::mem::take(jars);
    let mut found: Vec<Instance> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| instance(&entry.path(), &mut old, jars))
        .collect();
    found.sort_by(|a, b| a.title.cmp(&b.title));
    found
}

/// The pack in `dir`, if it is for Forge 1.20.1 and has its mods.
fn instance(dir: &Path, old: &mut Jars, jars: &mut Jars) -> Option<Instance> {
    let id = dir.file_name()?.to_str()?.to_owned();
    if id.starts_with(COPY) {
        return None;
    }
    let parts: Value = serde_json::from_str(&text(&dir.join("mmc-pack.json"))?).ok()?;
    let parts = parts.get("components")?.as_array()?;
    let part = |uid: &str| parts.iter().find(|part| part["uid"] == uid);
    if part("net.minecraft")?["version"] != "1.20.1" {
        return None;
    }
    part("net.minecraftforge")?;
    let folder = ["minecraft", ".minecraft"]
        .map(|name| dir.join(name).join("mods"))
        .into_iter()
        .find(|mods| mods.is_dir())?;
    let mut mods = HashMap::new();
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if path.extension().is_none_or(|ext| ext != "jar") {
            continue;
        }
        let key = (path, meta.len(), meta.modified().ok());
        let read = old
            .remove(&key)
            .unwrap_or_else(|| std::fs::File::open(&key.0).map_or_else(|_| Vec::new(), jar));
        mods.extend(read.iter().cloned());
        jars.insert(key, read);
    }
    let settings = text(&dir.join("instance.cfg")).unwrap_or_default();
    Some(Instance {
        title: setting(&settings, "name").unwrap_or_else(|| id.clone()),
        version: setting(&settings, "ManagedPackVersionName"),
        id,
        mods,
    })
}

fn jar(file: impl Read + Seek) -> Mods {
    let mut mods = Vec::new();
    read_jar(file, 0, &mut mods);
    mods
}

/// Adds the mods of the jar `file` and of the jars in it. What can't be read
/// is left out.
fn read_jar(file: impl Read + Seek, depth: u32, mods: &mut Mods) {
    let Ok(mut zip) = zip::ZipArchive::new(file) else {
        return;
    };
    let mut entry = |name: &str, most: u64| {
        let mut bytes = Vec::new();
        let file = zip.by_name(name).ok()?;
        file.take(most).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    };
    if let Some(toml) = entry("META-INF/mods.toml", MAX_TEXT) {
        let manifest = entry("META-INF/MANIFEST.MF", MAX_TEXT).unwrap_or_default();
        let manifest = String::from_utf8_lossy(&manifest);
        let version = (manifest.lines())
            .find_map(|line| line.strip_prefix("Implementation-Version:"))
            .map_or("", str::trim);
        let declared = declared(&String::from_utf8_lossy(&toml));
        mods.extend(declared.into_iter().map(|(id, own)| {
            let own = own.replace("${file.jarVersion}", version);
            (id, own)
        }));
    }
    // Forge packs can run Fabric mods through Connector, which writes their
    // ids like this.
    else if let Some(mut json) = entry("fabric.mod.json", MAX_TEXT)
        && let Ok(json) = serde_json::from_slice::<Value>(without_breaks(&mut json))
        && let Some(id) = json["id"].as_str()
    {
        let version = json["version"].as_str().unwrap_or_default();
        mods.push((id.replace('-', "_"), version.to_owned()));
    }
    if depth == MAX_DEPTH {
        return;
    }
    let nested: Vec<String> = (zip.file_names())
        .filter_map(|name| Some(name.ok()?.into_owned()))
        .filter(|name| name.starts_with("META-INF/jar") && name.ends_with(".jar"))
        .collect();
    for name in nested {
        let mut bytes = Vec::new();
        let read = zip
            .by_name(&name)
            .ok()
            .and_then(|file| file.take(MAX_NESTED).read_to_end(&mut bytes).ok());
        if read.is_some() {
            read_jar(Cursor::new(bytes), depth + 1, mods);
        }
    }
}

/// Fabric takes line breaks inside strings, which JSON doesn't. Between them
/// they are only space.
fn without_breaks(json: &mut [u8]) -> &[u8] {
    for byte in json.iter_mut().filter(|byte| **byte < b' ') {
        *byte = b' ';
    }
    json
}

/// The ids and versions under `[[mods]]` in a `mods.toml`. Its dependencies
/// have a `modId` too.
fn declared(toml: &str) -> Mods {
    let mut mods = Mods::new();
    let mut inside = false;
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.replace(' ', "").starts_with("[[mods]]");
            if inside {
                mods.push(Default::default());
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let quoted = (value.chars().next())
            .filter(|quote| matches!(quote, '"' | '\''))
            .and_then(|quote| value[1..].split(quote).next());
        if let (true, Some(last), Some(value)) = (inside, mods.last_mut(), quoted) {
            match key.trim().trim_matches('"') {
                "modId" => last.0 = value.to_owned(),
                "version" => last.1 = value.to_owned(),
                _ => {}
            }
        }
    }
    mods.retain(|(id, _)| !id.is_empty());
    mods
}

fn text(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(MAX_TEXT).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// A value of one of Prism's settings files, `None` if empty.
fn setting(file: &str, key: &str) -> Option<String> {
    let value = (file.lines())
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))?
        .trim()
        .trim_matches('"');
    (!value.is_empty()).then(|| value.to_owned())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    const TOML: &[u8] = br#"
modLoader="javafml"
[[mods]]
modId = "outer" # its id
version="${file.jarVersion}"
[[dependencies.outer]]
    modId="forge"
[[mods]]
modId='second'
version='2'
"#;

    #[test]
    fn a_jars_mods_and_those_inside_it_are_read() {
        let inner = zipped(&[("META-INF/mods.toml", b"[[mods]]\nmodId=\"inner\"\n")]);
        let fabric: &[u8] =
            b"{\"id\": \"a-mod\",\n\"description\": \"two\nlines\", \"version\": \"3\"}";
        let fabric = zipped(&[("fabric.mod.json", fabric)]);
        let outer = zipped(&[
            ("META-INF/mods.toml", TOML),
            (
                "META-INF/MANIFEST.MF",
                b"A: b\r\nImplementation-Version: 1.5\r\n",
            ),
            ("META-INF/jarjar/inner.jar", &inner),
            ("META-INF/jarjar/broken.jar", b"no jar"),
            ("META-INF/jars/fabric.jar", &fabric),
        ]);
        let expected = [
            ("outer", "1.5"),
            ("second", "2"),
            ("inner", ""),
            ("a_mod", "3"),
        ];
        assert_eq!(
            jar(Cursor::new(outer)),
            expected.map(|(id, version)| (id.to_owned(), version.to_owned()))
        );
        assert!(jar(Cursor::new(b"nothing".to_vec())).is_empty());
    }

    #[test]
    fn forge_1_20_1_packs_are_found_from_a_site_or_homemade() {
        let root = tempfile::tempdir().unwrap();
        let write = |name: &str, game: &str, loader: &str, settings: &str| {
            let dir = root.path().join(name);
            std::fs::create_dir_all(dir.join("minecraft/mods")).unwrap();
            let parts = serde_json::json!({"components": [
                {"uid": "net.minecraft", "version": game},
                {"uid": loader, "version": "1"},
            ]});
            std::fs::write(dir.join("mmc-pack.json"), parts.to_string()).unwrap();
            std::fs::write(dir.join("instance.cfg"), settings).unwrap();
            let jar = zipped(&[("META-INF/mods.toml", TOML)]);
            std::fs::write(dir.join("minecraft/mods/a.jar"), jar).unwrap();
        };
        let forge = "net.minecraftforge";
        let managed = "[General]\nManagedPackVersionName=v66.1\nname=Better MC\n";
        write("site", "1.20.1", forge, managed);
        write("home", "1.20.1", forge, "ManagedPackVersionName=\n");
        write("newer", "1.21.1", forge, "");
        write("fabric", "1.20.1", "net.fabricmc.fabric-loader", "");
        write("quince-export-0a1b2c3d", "1.20.1", forge, "");
        std::fs::create_dir(root.path().join(".tmp")).unwrap();

        let mut jars = Jars::new();
        for _ in 0..2 {
            let found = instances(root.path(), &mut jars);
            let seen: Vec<_> = (found.iter())
                .map(|one| (&*one.id, &*one.title, one.version.as_deref()))
                .collect();
            assert_eq!(
                seen,
                [("site", "Better MC", Some("v66.1")), ("home", "home", None)]
            );
            assert!(found.iter().all(|one| one.mods.contains_key("second")));
            assert_eq!(jars.len(), 2);
        }
    }
}
