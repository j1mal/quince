//! The mods a Forge server names in its answer to the server list's ping
//! (`net.minecraftforge.network.ServerStatusPing`).

use pomme_protocol::codec::{DecodeResult, Reader};
use serde_json::Value;

/// Vanilla `FriendlyByteBuf.readUtf`'s limit, which Forge uses here.
const MAX_NAME: usize = i16::MAX as usize;
/// More mods than any pack has. The count is a `u16` on the wire.
const MAX_MODS: usize = 8192;
/// Bits in each character of the packed form.
const BITS: u32 = 15;

/// A mod the server has. Forge leaves out the version of one that only
/// servers need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerMod {
    pub id: String,
    pub version: Option<String>,
}

/// The mods in a status's `forgeData`; `None` if it lists none readably.
pub fn mods(forge_data: &Value) -> Option<Vec<ServerMod>> {
    let mods = match forge_data.get("d").and_then(Value::as_str) {
        Some(packed) => read_mods(&unpack(packed)?)
            .inspect_err(|error| tracing::debug!("Unreadable mod list in a ping: {error}"))
            .ok()?,
        None => listed(forge_data.get("mods")?.as_array()?),
    };
    (!mods.is_empty()).then_some(mods)
}

/// The form of Forge versions before the packed one.
fn listed(mods: &[Value]) -> Vec<ServerMod> {
    mods.iter()
        .take(MAX_MODS)
        .filter_map(|entry| {
            Some(ServerMod {
                id: entry.get("modId")?.as_str()?.to_owned(),
                version: entry
                    .get("modmarker")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
        .collect()
}

/// `ServerStatusPing.decodeOptimized`: the byte count in two characters, then
/// the bytes, 15 bits to a character, lowest first.
fn unpack(packed: &str) -> Option<Vec<u8>> {
    let mut chars = packed.chars().map(|c| u32::from(c) & 0x7FFF);
    let size = (chars.next()? | chars.next()? << BITS) as usize;
    // The text is already here, so it bounds what is allocated.
    let mut bytes = Vec::with_capacity(size.min(packed.len() * 2));
    let (mut buffer, mut held) = (0u32, 0);
    for c in chars {
        buffer |= c << held;
        held += BITS;
        while held >= 8 && bytes.len() < size {
            bytes.push(buffer as u8);
            buffer >>= 8;
            held -= 8;
        }
        if bytes.len() == size {
            break;
        }
    }
    if bytes.len() < size && held > 0 {
        bytes.push(buffer as u8);
    }
    (bytes.len() == size).then_some(bytes)
}

/// `ServerStatusPing.deserializeOptimized`, up to the channels of no mod. A
/// list too long for the ping is cut short there, and still useful.
fn read_mods(bytes: &[u8]) -> DecodeResult<Vec<ServerMod>> {
    let r = &mut Reader::new(bytes);
    let _truncated = r.bool()?;
    let count = usize::from(r.u16()?);
    if count > MAX_MODS {
        return Err(r.error("too many mods"));
    }
    let mut mods = Vec::new();
    for _ in 0..count {
        let flags = r.varint()?;
        let id = r.utf(MAX_NAME)?.to_owned();
        let version = match flags & 1 {
            0 => Some(r.utf(MAX_NAME)?.to_owned()),
            _ => None,
        };
        // Each channel takes bytes, so a false count runs out of them.
        for _ in 0..flags >> 1 {
            r.utf(MAX_NAME)?;
            r.utf(MAX_NAME)?;
            r.bool()?;
        }
        mods.push(ServerMod { id, version });
    }
    Ok(mods)
}

#[cfg(test)]
mod tests {
    use pomme_protocol::wire::{write_utf, write_varint};
    use serde_json::json;

    use super::*;

    /// `ServerStatusPing.encodeOptimized`.
    fn pack(bytes: &[u8]) -> String {
        let mut units = vec![bytes.len() as u32 & 0x7FFF, bytes.len() as u32 >> BITS];
        let (mut buffer, mut held) = (0u32, 0);
        for &byte in bytes {
            if held >= BITS {
                units.push(buffer & 0x7FFF);
                buffer >>= BITS;
                held -= BITS;
            }
            buffer |= u32::from(byte) << held;
            held += 8;
        }
        if held > 0 {
            units.push(buffer & 0x7FFF);
        }
        units.into_iter().filter_map(char::from_u32).collect()
    }

    fn wire() -> Vec<u8> {
        let mut out = vec![0, 0, 2];
        write_varint(&mut out, 1 << 1);
        for text in ["examplemod", "1.2.3", "main", "7"] {
            write_utf(&mut out, text);
        }
        out.push(1);
        write_varint(&mut out, 1);
        write_utf(&mut out, "serveronly");
        write_varint(&mut out, 0);
        out
    }

    fn expected() -> Vec<ServerMod> {
        vec![
            ServerMod {
                id: "examplemod".into(),
                version: Some("1.2.3".into()),
            },
            ServerMod {
                id: "serveronly".into(),
                version: None,
            },
        ]
    }

    #[test]
    fn packing_round_trips_at_every_length() {
        for length in 0..64u8 {
            let bytes: Vec<u8> = (0..length).map(|i| i.wrapping_mul(37) ^ 0xA5).collect();
            let read = unpack(&pack(&bytes)).unwrap();
            assert_eq!(read.len(), bytes.len());
            // Forge's encoder writes one character for up to 22 leftover bits,
            // so the last byte can lose its highest ones.
            let kept = bytes.len().saturating_sub(1);
            assert_eq!(read[..kept], bytes[..kept], "{length} bytes");
        }
    }

    #[test]
    fn both_forms_are_read() {
        let packed = json!({"fmlNetworkVersion": 3, "d": pack(&wire()), "mods": []});
        assert_eq!(mods(&packed), Some(expected()));
        let plain = json!({"mods": [
            {"modId": "examplemod", "modmarker": "1.2.3"},
            {"modId": "serveronly"},
            {"nothing": 1},
        ]});
        assert_eq!(mods(&plain), Some(expected()));
    }

    #[test]
    fn broken_lists_are_none() {
        for data in [
            json!(null),
            json!({}),
            json!({"mods": []}),
            json!({"mods": 5}),
            json!({"d": ""}),
            json!({"d": "\u{7fff}\u{7fff}x"}),
        ] {
            assert_eq!(mods(&data), None, "{data}");
        }
        let bytes = wire();
        // The last byte counts channels of no mod, which aren't read.
        for end in 0..bytes.len() - 1 {
            assert_eq!(mods(&json!({"d": pack(&bytes[..end])})), None, "{end}");
        }
        let mut many = vec![0, 0xFF, 0xFF];
        many.extend([0; 32]);
        assert!(read_mods(&many).is_err());
        let mut channels = vec![0, 0, 1];
        write_varint(&mut channels, u32::MAX);
        write_utf(&mut channels, "a");
        assert!(read_mods(&channels).is_err());
    }
}
