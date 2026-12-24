//! The `fml:handshake` messages, each a one-byte id and then its fields, and
//! the `fml:loginwrapper` envelope they travel in.

use pomme_protocol::codec::{DecodeResult, Reader};
use pomme_protocol::wire::{write_utf, write_varint};

/// The login query channel Forge sends everything over.
pub const WRAPPER_CHANNEL: &str = "fml:loginwrapper";
/// The wrapped channel of the handshake itself.
pub const HANDSHAKE_CHANNEL: &str = "fml:handshake";

/// The longest mod id, version or channel version Forge reads or writes.
const MAX_NAME: usize = 0x100;
const MAX_MODS: usize = 8192;
const MAX_CHANNELS: usize = 16384;
const MAX_REGISTRIES: usize = 4096;
/// Entries of one registry. The frame's size bounds it well before this.
const MAX_ENTRIES: usize = 1 << 22;

const MOD_LIST: u8 = 1;
const MOD_LIST_REPLY: u8 = 2;
const REGISTRY: u8 = 3;
const CONFIG_DATA: u8 = 4;
const MOD_DATA: u8 = 5;
const CHANNEL_MISMATCH: u8 = 6;
const ACKNOWLEDGE: u8 = 99;

/// What the server sends on [`HANDSHAKE_CHANNEL`].
#[derive(Clone, Debug, PartialEq)]
pub enum Message<'a> {
    ModList(ModList<'a>),
    /// A registry's ids; `None` when the server sends only its name.
    Registry {
        name: &'a str,
        entries: Option<Vec<(&'a str, u32)>>,
    },
    /// A server config file. Its contents are for the mod that owns it.
    ConfigData {
        file: &'a str,
        size: usize,
    },
    ModData(Vec<ModVersion<'a>>),
    /// The channels, with their versions, whose version the server refused.
    ChannelMismatch(Vec<(&'a str, &'a str)>),
    Unknown(u8),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModList<'a> {
    pub mods: Vec<&'a str>,
    /// Channel names and the version string each speaks.
    pub channels: Vec<(&'a str, &'a str)>,
    /// The registries the server is about to send.
    pub registries: Vec<&'a str>,
    pub data_pack_registries: Vec<&'a str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModVersion<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub version: &'a str,
}

impl<'a> Message<'a> {
    pub fn read(bytes: &'a [u8]) -> DecodeResult<Self> {
        let r = &mut Reader::new(bytes);
        Ok(match r.u8()? {
            MOD_LIST => Self::ModList(ModList {
                mods: r.list(MAX_MODS, |r| r.utf(MAX_NAME))?,
                channels: r.list(MAX_CHANNELS, |r| Ok((r.identifier()?, r.utf(MAX_NAME)?)))?,
                registries: r.list(MAX_REGISTRIES, Reader::identifier)?,
                data_pack_registries: r.list(MAX_REGISTRIES, Reader::identifier)?,
            }),
            REGISTRY => Self::Registry {
                name: r.identifier()?,
                entries: r.optional(snapshot)?,
            },
            CONFIG_DATA => Self::ConfigData {
                file: r.identifier()?,
                size: r.byte_array(usize::MAX)?.len(),
            },
            MOD_DATA => Self::ModData(r.list(MAX_MODS, |r| {
                Ok(ModVersion {
                    id: r.utf(MAX_NAME)?,
                    name: r.utf(MAX_NAME)?,
                    version: r.utf(MAX_NAME)?,
                })
            })?),
            CHANNEL_MISMATCH => Self::ChannelMismatch(
                r.list(MAX_CHANNELS, |r| Ok((r.utf(MAX_NAME)?, r.utf(MAX_NAME)?)))?,
            ),
            id => Self::Unknown(id),
        })
    }
}

/// A registry snapshot's name-to-id map. The aliases, overrides and blocked
/// ids after it only matter to a server loading an old world.
fn snapshot<'a>(r: &mut Reader<'a>) -> DecodeResult<Vec<(&'a str, u32)>> {
    let entries = r.list(MAX_ENTRIES, |r| Ok((r.identifier()?, r.varint()?)))?;
    r.list(MAX_ENTRIES, |r| {
        r.identifier()?;
        r.identifier()
    })?;
    r.list(MAX_ENTRIES, |r| {
        r.identifier()?;
        r.utf(MAX_NAME)
    })?;
    r.list(MAX_ENTRIES, Reader::varint)?;
    Ok(entries)
}

/// The channel and message inside a [`WRAPPER_CHANNEL`] payload.
pub fn unwrap(payload: &[u8]) -> DecodeResult<(&str, &[u8])> {
    let mut r = Reader::new(payload);
    Ok((r.identifier()?, r.byte_array(usize::MAX)?))
}

pub fn wrap(channel: &str, message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(channel.len() + message.len() + 8);
    write_utf(&mut out, channel);
    write_varint(&mut out, message.len() as u32);
    out.extend_from_slice(message);
    out
}

/// The wrapped reply to a mod list: the server's own mods and channel
/// versions, and no cached registry hashes, so it sends every registry.
pub fn mod_list_reply(list: &ModList) -> Vec<u8> {
    let mut out = vec![MOD_LIST_REPLY];
    write_varint(&mut out, list.mods.len() as u32);
    for id in &list.mods {
        write_utf(&mut out, id);
    }
    write_varint(&mut out, list.channels.len() as u32);
    for (channel, version) in &list.channels {
        write_utf(&mut out, channel);
        write_utf(&mut out, version);
    }
    write_varint(&mut out, 0);
    wrap(HANDSHAKE_CHANNEL, &out)
}

/// The wrapped acknowledgement of any other message.
pub fn acknowledge() -> Vec<u8> {
    wrap(HANDSHAKE_CHANNEL, &[ACKNOWLEDGE])
}
