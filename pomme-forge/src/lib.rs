//! Logging in to a Forge 1.20.1 server, which speaks its own handshake (FML3)
//! over vanilla's login queries before it lets a player in.
//!
//! The server lists its mods and network channels, then sends the ids of every
//! synced registry and its config files, one query at a time, and waits for an
//! answer to each. The answers here echo the server's own list. What makes that
//! safe is the pack export: the registry ids are compared with it. A login
//! whose ids differ fails instead of drawing the wrong blocks, and keeps the
//! server's ids so that the next one fits.

mod config;
pub mod messages;
pub mod status;

use std::collections::{HashMap, HashSet};

pub use config::server_setting;
use messages::{Message, ModVersion};
use pomme_modpack::Pack;
use pomme_protocol::codec::DecodeError;

/// Marks the address in the handshake packet as a Forge client's.
const ADDRESS_MARKER: &str = "\0FML3\0";

/// The registries whose ids the client uses, as the export names them.
const CHECKED: [&str; 5] = ["block", "item", "entity_type", "block_entity_type", "menu"];

/// How many login queries one server may send.
const MAX_QUERIES: usize = 16384;
/// How many differences an error names.
const SHOWN: usize = 3;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum Error {
    #[error("The Forge server sent an unreadable {what} ({source})")]
    Malformed {
        what: &'static str,
        source: DecodeError,
    },
    #[error("The Forge server sent too many login messages")]
    TooManyQueries,
    #[error("This server doesn't match the mod pack export: {0}. Export the pack again from it")]
    RegistryMismatch(String),
    #[error(
        "This server numbers the pack's content its own way. That's saved now: restart the game \
         and join again"
    )]
    Renumbered,
    #[error(
        "The server never sent its {0} ids, so they can't be checked against the mod pack \
         export. Is it a Forge server?"
    )]
    Unverified(&'static str),
    #[error("The Forge server refused these channel versions: {0}")]
    ChannelMismatch(String),
}

/// What to do about one login query.
#[derive(Debug, PartialEq)]
pub enum Answer {
    /// Answer with this payload.
    Payload(Vec<u8>),
    /// Not Forge's: answer as vanilla does, not understood.
    NotUnderstood,
    /// Forge expects no answer to it.
    Silent,
}

/// The pack export to log in with on `protocol`, if this run has one for it.
pub fn pack_for(protocol: i32) -> Option<&'static Pack> {
    let pack = pomme_modpack::active()?;
    let manifest = &pack.manifest;
    (manifest.loader == "forge" && manifest.protocol == protocol).then_some(&**pack)
}

/// The server address to put in the handshake packet.
pub fn mark_address(host: &str) -> String {
    format!("{host}{ADDRESS_MARKER}")
}

/// One login's progress through the handshake.
pub struct Handshake<'a> {
    pack: &'a Pack,
    queries: usize,
    verified: HashSet<&'static str>,
    /// The server's names by id, of every registry the export has.
    server_ids: HashMap<String, Vec<Option<String>>>,
    configs: config::Configs,
}

impl<'a> Handshake<'a> {
    pub fn new(pack: &'a Pack) -> Self {
        Self {
            pack,
            queries: 0,
            verified: HashSet::new(),
            server_ids: HashMap::new(),
            configs: Default::default(),
        }
    }

    /// Handles the login query `payload` sent on `channel`.
    pub fn answer(&mut self, channel: &str, payload: &[u8]) -> Result<Answer, Error> {
        self.queries += 1;
        if self.queries > MAX_QUERIES {
            return Err(Error::TooManyQueries);
        }
        if channel != messages::WRAPPER_CHANNEL {
            return Ok(Answer::NotUnderstood);
        }
        let (inner, message) = messages::unwrap(payload).map_err(malformed("login wrapper"))?;
        if inner != messages::HANDSHAKE_CHANNEL {
            // A mod's own login message. Forge ticks off answers by query id
            // alone, so its plain acknowledgement releases the login where
            // "not understood" would end it.
            tracing::warn!("Acknowledging a login message for {inner}, which isn't supported");
            return Ok(Answer::Payload(messages::acknowledge()));
        }
        match Message::read(message).map_err(malformed("handshake message"))? {
            Message::ModData(mods) => {
                self.compare_mods(&mods);
                Ok(Answer::Silent)
            }
            Message::ModList(list) => {
                tracing::info!(
                    "Forge server with {} mods, {} channels and {} synced registries",
                    list.mods.len(),
                    list.channels.len(),
                    list.registries.len()
                );
                Ok(Answer::Payload(messages::mod_list_reply(&list)))
            }
            Message::Registry { name, entries } => {
                if let Some(entries) = entries {
                    self.check_registry(name, &entries)?;
                }
                Ok(Answer::Payload(messages::acknowledge()))
            }
            Message::ConfigData { file, data } => {
                self.configs.add(file, data);
                Ok(Answer::Payload(messages::acknowledge()))
            }
            Message::ChannelMismatch(channels) => Err(Error::ChannelMismatch(shown(
                channels
                    .iter()
                    .map(|(channel, version)| format!("{channel} {version}")),
            ))),
            Message::Unknown(id) => {
                tracing::warn!("Acknowledging unknown Forge handshake message {id}");
                Ok(Answer::Payload(messages::acknowledge()))
            }
        }
    }

    /// Called once the server accepts the login: refuses it if the block and
    /// item ids were never checked.
    pub fn finish(&self) -> Result<(), Error> {
        for registry in CHECKED {
            if self.verified.contains(registry) {
                continue;
            }
            if matches!(registry, "block" | "item") {
                return Err(Error::Unverified(registry));
            }
            tracing::warn!("The server didn't send its {registry} ids; they are unchecked");
        }
        let registries = &self.pack.registries;
        let differs = |(registry, ids): (&String, &Vec<_>)| registries.names(registry) != ids;
        if self.server_ids.iter().any(differs) {
            return Err(match self.pack.save_server_ids(&self.server_ids) {
                Ok(()) => Error::Renumbered,
                Err(error) => Error::RegistryMismatch(format!(
                    "its ids differ and couldn't be saved ({error})"
                )),
            });
        }
        self.configs.publish();
        tracing::info!("Forge handshake complete; ids match the mod pack export");
        Ok(())
    }

    fn compare_mods(&self, server: &[ModVersion]) {
        for difference in mod_differences(self.pack, server) {
            tracing::warn!("Mod pack export differs from the server: {difference}");
        }
    }

    fn check_registry(&mut self, name: &str, entries: &[(&str, u32)]) -> Result<(), Error> {
        let registry = short_name(name);
        let ours: HashSet<&str> = self
            .pack
            .registries
            .names(registry)
            .iter()
            .flatten()
            .map(String::as_str)
            .collect();
        let checked = CHECKED.into_iter().find(|r| *r == registry);
        if ours.is_empty() && checked.is_none() {
            return Ok(());
        }
        let entries = entries.iter().map(|&(name, id)| (short_name(name), id));
        let mut unknown: Vec<_> = entries
            .clone()
            .filter(|(name, _)| !ours.contains(name))
            .collect();
        unknown.sort_unstable_by_key(|&(_, id)| id);
        let ids = pomme_modpack::names_by_id(entries);
        let (Some(ids), true) = (ids, unknown.is_empty()) else {
            let Some(registry) = checked else {
                tracing::warn!("{registry} ids don't fit the mod pack export; keeping its own");
                return Ok(());
            };
            if unknown.is_empty() {
                return Err(Error::RegistryMismatch(format!(
                    "its {registry} ids are unusable"
                )));
            }
            let names = unknown.iter().map(|(name, _)| name.to_string());
            return Err(Error::RegistryMismatch(format!(
                "the export has no {registry} {}",
                shown(names)
            )));
        };
        self.server_ids.insert(registry.to_owned(), ids);
        self.verified.extend(checked);
        Ok(())
    }
}

fn malformed(what: &'static str) -> impl FnOnce(DecodeError) -> Error {
    move |source| Error::Malformed { what, source }
}

/// An id as the export writes it.
fn short_name(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// The first few of `items`, and how many more there are.
fn shown(items: impl ExactSizeIterator<Item = String>) -> String {
    let more = items.len().saturating_sub(SHOWN);
    let mut text = items.take(SHOWN).collect::<Vec<_>>().join(", ");
    if more > 0 {
        text.push_str(&format!(", and {more} more"));
    }
    text
}

fn mod_differences(pack: &Pack, server: &[ModVersion]) -> Vec<String> {
    let server: HashMap<&str, &str> = server.iter().map(|m| (m.id, m.version)).collect();
    let export: HashMap<&str, &str> = pack
        .manifest
        .mods
        .iter()
        .map(|m| (m.id.as_str(), m.version.as_str()))
        .collect();
    let mut differences: Vec<String> = server
        .iter()
        .filter_map(|(id, version)| match export.get(id) {
            None => Some(format!("{id} {version} is only on the server")),
            Some(ours) if ours != version => {
                Some(format!("{id} is {version}, the export has {ours}"))
            }
            Some(_) => None,
        })
        .chain(
            export
                .iter()
                .filter(|(id, _)| !server.contains_key(*id))
                .map(|(id, version)| format!("{id} {version} is only in the export")),
        )
        .collect();
    differences.sort_unstable();
    differences
}

#[cfg(test)]
mod tests;
