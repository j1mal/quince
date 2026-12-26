//! The mod pack exports on this computer, and which of them a server needs.
//!
//! A pack is a folder in `modpacks/`, beside the program or in the data
//! folder. A server's entry in the list names one, none, or (the default)
//! leaves it to the mods the server names in its ping.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use pomme_forge::status::ServerMod;
use pomme_modpack::Manifest;
use serde_json::{Value, json};

use crate::ui::server_list::{PingState, ServerEntry};

const FOLDER: &str = "modpacks";
/// Added to the folder of a pack that is still being written.
const PARTIAL: &str = "partial";
/// The field of a server's entry that is ours.
const FIELD: &str = "quince";
/// In every Forge server's list, so they tell packs apart no better than
/// nothing. The last is our exporter.
const BASE: [&str; 3] = ["minecraft", "forge", "pommeexport"];
/// The least share of the server's mods a pack must have, in percent. Two
/// versions of Better MC share 96.
const LEAST_SHARED: usize = 90;
/// A pack this many times the server's size is another one that happens to
/// contain it.
const MOST_EXTRA: usize = 3;

#[derive(Clone, Debug)]
pub struct InstalledPack {
    pub name: String,
    pub dir: PathBuf,
    /// Versions by mod id.
    mods: HashMap<String, String>,
    /// The pack this run was started with.
    active: bool,
}

/// What a server's entry says about its pack.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Choice {
    #[default]
    Auto,
    Vanilla,
    /// The pack of this name.
    Pack(String),
}

/// What joining a server takes.
#[derive(Debug)]
pub enum Needed<'a> {
    Vanilla,
    Pack(&'a InstalledPack),
    /// This pack was chosen, but isn't here.
    Gone(String),
    /// The server has mods that no pack here fits.
    Unmatched,
    /// The server says it's modded, but not with what.
    Hidden,
    /// Its ping hasn't answered yet.
    Unknown,
}

/// How a pack's mods compare with a server's.
#[derive(Debug, Default, PartialEq)]
pub struct Fit {
    /// The server's mods the pack has.
    pub shared: usize,
    /// Those of them in the server's version, and in another.
    pub same: usize,
    pub other: usize,
    /// The ids of those it lacks. One that only servers need isn't counted.
    pub missing: Vec<String>,
}

impl Fit {
    /// `have` is versions by mod id.
    pub fn of(have: &HashMap<String, String>, server: &[ServerMod]) -> Self {
        let mut fit = Self::default();
        for entry in server.iter().filter(|entry| !BASE.contains(&&*entry.id)) {
            // Some mods give an empty version: any will do, or none at all.
            let version = entry.version.as_ref().filter(|version| !version.is_empty());
            match (have.get(&entry.id), version) {
                (Some(ours), version) => {
                    fit.shared += 1;
                    match version {
                        Some(theirs) if ours == theirs => fit.same += 1,
                        Some(_) => fit.other += 1,
                        None => {}
                    }
                }
                (None, Some(_)) => fit.missing.push(entry.id.clone()),
                // One without a version is the server's own business.
                (None, None) => {}
            }
        }
        fit
    }

    /// How many of the server's mods a player surely needs, the same for every
    /// pack.
    pub fn wanted(&self) -> usize {
        self.same + self.other + self.missing.len()
    }

    /// Whether so many versions differ that it isn't just a mod or two giving
    /// a wrong one.
    pub fn outdated(&self) -> bool {
        self.other * 20 > self.wanted()
    }

    /// Whether enough is shared for this to be the server's pack.
    pub fn enough(&self) -> bool {
        self.shared > 0 && self.shared * 100 >= (self.shared + self.missing.len()) * LEAST_SHARED
    }
}

#[derive(Default)]
pub struct Packs(Vec<InstalledPack>);

impl Packs {
    /// Looks through the pack folders, reading only the packs' manifests.
    pub fn scan() -> Self {
        let beside = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join(FOLDER)));
        let folders = [beside, Some(pomme_dirs::layout().modpacks())];
        let active = pomme_modpack::active().map(|pack| pack.root().to_owned());
        Self::find(folders.into_iter().flatten(), active)
    }

    fn find(folders: impl Iterator<Item = PathBuf>, active: Option<PathBuf>) -> Self {
        let real = |dir: &Path| dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
        let active_real = active.as_deref().map(real);
        let mut dirs: Vec<PathBuf> = folders
            .filter_map(|folder| std::fs::read_dir(folder).ok())
            .flat_map(|entries| entries.flatten().map(|entry| entry.path()))
            .filter(|dir| dir.extension().is_none_or(|ext| ext != PARTIAL))
            .collect();
        dirs.sort();
        dirs.extend(active);
        let mut packs: Vec<InstalledPack> = Vec::new();
        for dir in dirs {
            if packs.iter().any(|pack| real(&pack.dir) == real(&dir)) || !dir.is_dir() {
                continue;
            }
            let manifest = match Manifest::read(&dir) {
                Ok(manifest) => manifest,
                Err(error) => {
                    tracing::warn!("Not a usable mod pack: {error}");
                    continue;
                }
            };
            let Some(name) = dir.file_name().map(|name| name.to_string_lossy()) else {
                continue;
            };
            // The folder beside the program comes first, and wins.
            if packs.iter().any(|pack| pack.name == name) {
                continue;
            }
            packs.push(InstalledPack {
                name: name.into_owned(),
                active: active_real.as_ref() == Some(&real(&dir)),
                mods: (manifest.mods.into_iter())
                    .map(|entry| (entry.id, entry.version))
                    .collect(),
                dir,
            });
        }
        Self(packs)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn named(&self, name: &str) -> Option<&InstalledPack> {
        self.0.iter().find(|pack| pack.name == name)
    }

    /// Whether this run was started with a pack.
    pub fn any_active(&self) -> bool {
        self.0.iter().any(|pack| pack.active)
    }

    /// The choice after `choice`, or before it: automatic, none, each pack.
    pub fn cycle(&self, choice: &Choice, forward: bool) -> Choice {
        let mut all = vec![Choice::Auto, Choice::Vanilla];
        all.extend(self.0.iter().map(|pack| Choice::Pack(pack.name.clone())));
        // A pack that is gone counts as standing before the first.
        let at = all.iter().position(|other| other == choice);
        let step = if forward { 1 } else { all.len() - 1 };
        let next = at.map_or(0, |at| (at + step) % all.len());
        all.swap_remove(next)
    }

    /// What joining the server of `entry` takes, `ping` being its answer.
    pub fn needed(&self, entry: Option<&ServerEntry>, ping: Option<&PingState>) -> Needed<'_> {
        match entry.map(Choice::of).unwrap_or_default() {
            Choice::Vanilla => return Needed::Vanilla,
            Choice::Pack(name) => {
                return match self.named(&name) {
                    Some(pack) => Needed::Pack(pack),
                    None => Needed::Gone(name),
                };
            }
            Choice::Auto => {}
        }
        match ping {
            Some(PingState::Success { forge_mods, .. }) => match forge_mods.as_deref() {
                None => Needed::Vanilla,
                Some([]) => Needed::Hidden,
                Some(mods) if mods.iter().all(|entry| BASE.contains(&&*entry.id)) => {
                    Needed::Vanilla
                }
                Some(mods) => self.matching(mods).map_or(Needed::Unmatched, Needed::Pack),
            },
            _ => entry
                .and_then(|entry| self.named(entry.extra.get(FIELD)?.get("detected")?.as_str()?))
                .map_or(Needed::Unknown, Needed::Pack),
        }
    }

    /// The pack a server with `mods` runs: the one with the most of them, then
    /// the most in the same version, then the fewest others. Packs that still
    /// tie can't be told apart, unless one is loaded already.
    fn matching(&self, mods: &[ServerMod]) -> Option<&InstalledPack> {
        let score = |pack: &InstalledPack| {
            let fit = Fit::of(&pack.mods, mods);
            let fits = fit.enough() && pack.mods.len() <= (fit.shared + BASE.len()) * MOST_EXTRA;
            fits.then_some((fit.shared, fit.same, std::cmp::Reverse(pack.mods.len())))
        };
        let scored: Vec<_> = (self.0.iter())
            .filter_map(|pack| Some((score(pack)?, pack)))
            .collect();
        let best = scored.iter().map(|(score, _)| *score).max()?;
        let mut tied = scored.into_iter().filter(|(score, _)| *score == best);
        let (_, first) = tied.next()?;
        let rest: Vec<_> = tied.map(|(_, pack)| pack).collect();
        if rest.is_empty() || first.active {
            return Some(first);
        }
        rest.into_iter().find(|pack| pack.active)
    }

    /// Keeps the pack `ping` shows the server to run, for a join before the
    /// next one answers. Whether `entry` changed.
    pub fn remember(&self, entry: &mut ServerEntry, ping: Option<&PingState>) -> bool {
        if !matches!(ping, Some(PingState::Success { .. })) || Choice::of(entry) != Choice::Auto {
            return false;
        }
        let detected = match self.needed(Some(entry), ping) {
            Needed::Pack(pack) => Some(pack.name.clone()),
            _ => None,
        };
        let kept = entry.extra.get(FIELD).and_then(|ours| ours.get("detected"));
        if kept.and_then(Value::as_str) == detected.as_deref() {
            return false;
        }
        match detected {
            Some(name) => entry
                .extra
                .insert(FIELD.to_owned(), json!({ "detected": name })),
            None => entry.extra.remove(FIELD),
        };
        true
    }

    /// What the server list says about the server's pack, and whether that is
    /// a problem.
    pub fn label(&self, entry: &ServerEntry, ping: Option<&PingState>) -> Option<(String, bool)> {
        match self.needed(Some(entry), ping) {
            Needed::Pack(pack) => Some((pack.name.clone(), false)),
            Needed::Gone(name) => Some((format!("{name} not installed"), true)),
            Needed::Unmatched => Some(("Modpack not installed".to_owned(), true)),
            Needed::Hidden => Some(("Unknown modpack".to_owned(), true)),
            Needed::Vanilla | Needed::Unknown => None,
        }
    }
}

impl InstalledPack {
    pub fn is_active(&self) -> bool {
        self.active
    }
}

impl Choice {
    pub fn of(entry: &ServerEntry) -> Self {
        let field = |name: &str| entry.extra.get(FIELD)?.get(name);
        match field("modpack") {
            Some(Value::String(name)) => Self::Pack(name.clone()),
            Some(Value::Bool(false)) => Self::Vanilla,
            _ => Self::Auto,
        }
    }

    /// Writes the choice to `entry`, dropping what was detected before.
    pub fn store(&self, entry: &mut ServerEntry) {
        let value = match self {
            Self::Auto => {
                entry.extra.remove(FIELD);
                return;
            }
            Self::Vanilla => json!(false),
            Self::Pack(name) => json!(name),
        };
        let ours = json!({ "modpack": value });
        entry.extra.insert(FIELD.to_owned(), ours);
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Auto => "Auto",
            Self::Vanilla => "None (vanilla)",
            Self::Pack(name) => name,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::server_list::Compat;

    fn pack(name: &str, mods: &[(&str, &str)]) -> InstalledPack {
        InstalledPack {
            name: name.into(),
            dir: name.into(),
            mods: (mods.iter())
                .map(|(id, version)| (id.to_string(), version.to_string()))
                .collect(),
            active: false,
        }
    }

    fn server(mods: &[(&str, Option<&str>)]) -> Vec<ServerMod> {
        let entry = |&(id, version): &(&str, Option<&str>)| ServerMod {
            id: id.into(),
            version: version.map(str::to_owned),
        };
        mods.iter().map(entry).collect()
    }

    fn answer(forge_mods: Option<Vec<ServerMod>>) -> PingState {
        PingState::Success {
            motd: Vec::new(),
            players: None,
            latency_ms: 1,
            version: "1.20.1".into(),
            protocol: 763,
            compat: Compat::Translated,
            favicon_rgba: None,
            player_names: Vec::new(),
            forge_mods,
        }
    }

    fn entry() -> ServerEntry {
        ServerEntry {
            name: "Server".into(),
            address: "example.com".into(),
            protocol: None,
            accept_textures: None,
            extra: Default::default(),
        }
    }

    fn matched<'a>(packs: &'a Packs, mods: &[(&str, Option<&str>)]) -> Option<&'a str> {
        packs.matching(&server(mods)).map(|pack| &*pack.name)
    }

    #[test]
    fn the_closest_pack_matches() {
        let packs = Packs(vec![
            pack("old", &[("forge", "47"), ("a", "1"), ("b", "1")]),
            pack("new", &[("forge", "47"), ("a", "2"), ("b", "1")]),
            pack("other", &[("forge", "47"), ("c", "1")]),
        ]);
        assert_eq!(
            matched(&packs, &[("a", Some("2")), ("b", Some("1"))]),
            Some("new")
        );
        assert_eq!(
            matched(&packs, &[("a", Some("1")), ("b", Some("1"))]),
            Some("old")
        );
        // Neither version is a better guess than the other.
        assert_eq!(matched(&packs, &[("a", Some("3")), ("b", Some("1"))]), None);
        assert_eq!(matched(&packs, &[("c", Some("1"))]), Some("other"));
        assert_eq!(matched(&packs, &[("x", Some("1")), ("c", Some("1"))]), None);
        // What only the server needs may be missing.
        assert_eq!(
            matched(&packs, &[("x", None), ("c", Some("1"))]),
            Some("other")
        );
        assert_eq!(matched(&packs, &[("x", None)]), None);
    }

    #[test]
    fn a_fit_names_what_is_missing() {
        let have = pack("p", &[("forge", "47"), ("a", "1"), ("b", "1"), ("c", "1")]).mods;
        let wanted = server(&[
            ("forge", Some("48")),
            ("a", Some("1")),
            ("b", Some("2")),
            ("c", None),
            ("d", Some("1")),
            ("e", None),
            ("f", Some("")),
        ]);
        let fit = Fit::of(&have, &wanted);
        let expected = Fit {
            shared: 3,
            same: 1,
            other: 1,
            missing: vec!["d".into()],
        };
        assert_eq!(fit, expected);
        assert_eq!(fit.wanted(), 3);
        assert!(!fit.enough());
    }

    #[test]
    fn a_tie_goes_to_the_loaded_pack() {
        let mut packs = Packs(vec![pack("a", &[("m", "1")]), pack("b", &[("m", "1")])]);
        assert_eq!(matched(&packs, &[("m", Some("1"))]), None);
        packs.0[1].active = true;
        assert_eq!(matched(&packs, &[("m", Some("1"))]), Some("b"));
    }

    #[test]
    fn a_big_pack_doesnt_stand_for_a_small_server() {
        let names: Vec<String> = (0..40).map(|i| format!("mod{i}")).collect();
        let mods: Vec<_> = names.iter().map(|name| (&**name, "1")).collect();
        let packs = Packs(vec![pack("big", &mods)]);
        assert_eq!(matched(&packs, &[("mod1", Some("1"))]), None);
    }

    #[test]
    fn choices_are_kept_in_the_entry() {
        let packs = Packs(vec![pack("p", &[("m", "1")])]);
        let modded = answer(Some(server(&[("m", Some("1"))])));
        let mut entry = entry();
        entry.extra.insert("category".into(), json!("mine"));
        for choice in [Choice::Vanilla, Choice::Pack("p".into()), Choice::Auto] {
            choice.store(&mut entry);
            let json = serde_json::to_string(&entry).unwrap();
            let read: ServerEntry = serde_json::from_str(&json).unwrap();
            assert_eq!(Choice::of(&read), choice);
            assert_eq!(read.extra["category"], "mine");
        }
        assert!(matches!(packs.needed(Some(&entry), None), Needed::Unknown));
        assert!(packs.remember(&mut entry, Some(&modded)));
        assert!(!packs.remember(&mut entry, Some(&modded)));
        assert_eq!(Choice::of(&entry), Choice::Auto);
        assert!(matches!(packs.needed(Some(&entry), None), Needed::Pack(_)));
        // The server dropped its mods.
        assert!(packs.remember(&mut entry, Some(&answer(None))));
        assert!(matches!(packs.needed(Some(&entry), None), Needed::Unknown));
        Choice::Pack("gone".into()).store(&mut entry);
        assert!(!packs.remember(&mut entry, Some(&modded)));
        assert!(matches!(
            packs.needed(Some(&entry), Some(&modded)),
            Needed::Gone(_)
        ));
    }

    #[test]
    fn a_ping_tells_what_a_server_needs() {
        let packs = Packs(vec![pack("p", &[("m", "1")])]);
        let needed = |mods| packs.needed(None, Some(&answer(mods)));
        assert!(matches!(needed(None), Needed::Vanilla));
        assert!(matches!(needed(Some(Vec::new())), Needed::Hidden));
        let base = server(&[("minecraft", Some("1.20.1")), ("forge", None)]);
        assert!(matches!(needed(Some(base)), Needed::Vanilla));
        assert!(matches!(
            needed(Some(server(&[("x", Some("1"))]))),
            Needed::Unmatched
        ));
        assert!(matches!(
            needed(Some(server(&[("m", Some("1"))]))),
            Needed::Pack(_)
        ));
    }

    #[test]
    fn the_button_steps_through_every_choice() {
        let packs = Packs(vec![pack("a", &[]), pack("b", &[])]);
        let mut choice = Choice::Auto;
        for expected in ["None (vanilla)", "a", "b", "Auto"] {
            let next = packs.cycle(&choice, true);
            assert_eq!(next.label(), expected);
            assert_eq!(packs.cycle(&next, false), choice);
            choice = next;
        }
        assert_eq!(
            packs.cycle(&Choice::Pack("gone".into()), true),
            Choice::Auto
        );
    }

    #[test]
    fn only_finished_packs_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, format: u32| {
            let pack = dir.path().join(name);
            std::fs::create_dir(&pack).unwrap();
            let manifest = json!({"format": format, "minecraft": "1.20.1", "protocol": 763,
                "loader": "forge", "loader_version": "47", "mods": [{"id": "m", "version": "1"}]});
            std::fs::write(pack.join("pack.json"), manifest.to_string()).unwrap();
            pack
        };
        write("Good pack 1.5", pomme_modpack::FORMAT);
        write("Good.partial", pomme_modpack::FORMAT);
        write("Newer", pomme_modpack::FORMAT + 1);
        std::fs::create_dir(dir.path().join("Empty")).unwrap();
        let loaded = write("Loaded", pomme_modpack::FORMAT);
        let packs = Packs::find([dir.path().to_owned()].into_iter(), Some(loaded));
        let found: Vec<_> = (packs.0.iter()).map(|p| (&*p.name, p.active)).collect();
        assert_eq!(found, [("Good pack 1.5", false), ("Loaded", true)]);
    }
}
