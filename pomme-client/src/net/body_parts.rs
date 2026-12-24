//! Where the pieces of Twilight Forest's bosses are. Forge has entities made
//! of pieces but no packet for them, so the mod has its own on
//! `twilightforest:channel`.

use pomme_protocol::codec::{DecodeResult, Reader};

use super::NetworkEvent;
use crate::entity::body_parts::Placed;

const CHANNEL: &str = "twilightforest:channel";
/// `UpdateTFMultipartPacket`, the 17th message Twilight Forest 4.3 registers.
const PLACES: u8 = 16;
/// The most pieces of one entity.
const MAX_PARTS: usize = 256;
/// The largest piece, in blocks.
const MAX_SIZE: f32 = 64.0;

/// The event for a `custom_payload`, if it is one of these.
pub(super) fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    pomme_modpack::active()?;
    let mut reader = Reader::new(payload);
    if reader.utf(32767).ok()? != CHANNEL || reader.u8().ok()? != PLACES {
        return None;
    }
    Some(read(&mut reader).map_err(|error| format!("{error:?}")))
}

fn read(reader: &mut Reader<'_>) -> DecodeResult<NetworkEvent> {
    let entity_id = reader.i32()?;
    let count = usize::try_from(reader.i32()?).unwrap_or(0);
    let mut parts = Vec::new();
    for _ in 0..count.min(MAX_PARTS) {
        if !reader.bool()? {
            parts.push(None);
            continue;
        }
        let position = glam::DVec3::new(reader.f64()?, reader.f64()?, reader.f64()?);
        let [y_rot, x_rot, width, height] =
            [reader.f32()?, reader.f32()?, reader.f32()?, reader.f32()?];
        reader.bool()?; // a size that doesn't scale
        let has_data = reader.bool()?;
        let usable =
            position.is_finite() && [y_rot, x_rot, width, height].iter().all(|v| v.is_finite());
        parts.push(usable.then(|| Placed {
            position,
            y_rot,
            x_rot,
            width: width.clamp(0.0, MAX_SIZE),
            height: height.clamp(0.0, MAX_SIZE),
        }));
        // Data of a kind not known here ends what can be read; the next
        // packet, a tick later, rarely has any.
        if has_data && !skip_data(reader)? {
            break;
        }
    }
    Ok(NetworkEvent::BodyParts { entity_id, parts })
}

/// Passes 1.20.1 entity data; false at a value whose length isn't known.
fn skip_data(reader: &mut Reader<'_>) -> DecodeResult<bool> {
    while reader.u8()? != 0xFF {
        match reader.varint()? {
            0 | 8 => drop(reader.u8()?),
            1 | 20 => drop(reader.varint()?),
            3 => drop(reader.f32()?),
            // An optional component, a name nobody gives a piece.
            6 if !reader.bool()? => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message() -> Vec<u8> {
        let mut bytes = 7i32.to_be_bytes().to_vec();
        bytes.extend(3i32.to_be_bytes());
        for data in [&[1u8, 0, 8, 1, 9, 3, 0, 0, 0, 0, 0xFF][..], &[0]] {
            bytes.push(1);
            bytes.extend([1.0f64, 2.0, 3.0].iter().flat_map(|v| v.to_be_bytes()));
            bytes.extend(
                [90.0f32, 10.0, 4.0, 5.0]
                    .iter()
                    .flat_map(|v| v.to_be_bytes()),
            );
            bytes.push(0);
            bytes.extend(data);
        }
        bytes.push(0);
        bytes
    }

    #[test]
    fn places_are_read_past_entity_data() {
        let Ok(NetworkEvent::BodyParts {
            entity_id: 7,
            parts,
        }) = read(&mut Reader::new(&message()))
        else {
            panic!("not read");
        };
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0], parts[1]);
        assert_eq!(
            parts[1].map(|part| (part.y_rot, part.height)),
            Some((90.0, 5.0))
        );
        assert_eq!(parts[2], None);
    }

    #[test]
    fn a_message_cut_short_is_refused() {
        let message = message();
        for length in 0..message.len() {
            assert!(read(&mut Reader::new(&message[..length])).is_err());
        }
    }
}
