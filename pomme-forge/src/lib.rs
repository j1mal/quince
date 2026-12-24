//! Logging in to a Forge 1.20.1 server, which speaks its own handshake (FML3)
//! over vanilla's login queries before it lets a player in.
//!
//! The server lists its mods and network channels, then sends the ids of every
//! synced registry and its config files, one query at a time, and waits for an
//! answer to each. The answers here echo the server's own list. What makes that
//! safe is the pack export: the registry ids are compared with it, and a login
//! whose ids differ fails instead of drawing the wrong blocks.

pub mod messages;

use std::collections::{HashMap, HashSet};

use messages::{Message, ModVersion};
use pomme_modpack::{Pack, Registries};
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
}

impl<'a> Handshake<'a> {
    pub fn new(pack: &'a Pack) -> Self {
        Self {
            pack,
            queries: 0,
            verified: HashSet::new(),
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
            Message::ConfigData { file, size } => {
                tracing::debug!("Server config {file} ({size} bytes)");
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
        tracing::info!("Forge handshake complete; ids match the mod pack export");
        Ok(())
    }

    fn compare_mods(&self, server: &[ModVersion]) {
        for difference in mod_differences(self.pack, server) {
            tracing::warn!("Mod pack export differs from the server: {difference}");
        }
    }

    fn check_registry(&mut self, name: &str, entries: &[(&str, u32)]) -> Result<(), Error> {
        let Some(registry) = CHECKED.into_iter().find(|r| *r == short_name(name)) else {
            return Ok(());
        };
        let differences = registry_differences(&self.pack.registries, registry, entries);
        if !differences.is_empty() {
            for difference in differences.iter().take(50) {
                tracing::error!("{registry} ids differ: {difference}");
            }
            let count = differences.len();
            return Err(Error::RegistryMismatch(format!(
                "{count} {registry} id{} differ{} ({})",
                if count == 1 { "" } else { "s" },
                if count == 1 { "s" } else { "" },
                shown(differences.into_iter())
            )));
        }
        self.verified.insert(registry);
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

fn registry_differences(
    export: &Registries,
    registry: &str,
    server: &[(&str, u32)],
) -> Vec<String> {
    let mut differences = Vec::new();
    let mut seen = HashSet::with_capacity(server.len());
    for &(name, id) in server {
        let name = short_name(name);
        seen.insert(id);
        match export.name_of(registry, id) {
            Some(ours) if ours == name => {}
            Some(ours) => differences.push((id, format!("{id} is {name}, not {ours}"))),
            None => differences.push((id, format!("{id} is {name}, not in the export"))),
        }
    }
    for (id, ours) in (0u32..).zip(export.names(registry)) {
        if let Some(ours) = ours
            && !seen.contains(&id)
        {
            differences.push((id, format!("{id} ({ours}) isn't on the server")));
        }
    }
    differences.sort_unstable();
    differences.into_iter().map(|(_, text)| text).collect()
}

#[cfg(test)]
mod tests;
