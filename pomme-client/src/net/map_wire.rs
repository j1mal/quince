//! `map_item_data` (`ClientboundMapItemDataPacket`): the part of a map that
//! changed, and what is marked on it.

use crossbeam_channel::Sender;
use pomme_protocol::codec::{DecodeResult, Reader};
use pomme_protocol::{Direction, PacketTable, Phase};

use super::NetworkEvent;
use super::handler::send_ordered;
use crate::world::block::synced::named_nbt;
use crate::world::map_tints::TintUpdate;
use crate::world::maps::{MapUpdate, Marker, Patch, SIDE};

/// More than anyone could tell apart on a map.
const MAX_MARKERS: usize = 1024;
/// `FriendlyByteBuf.readComponent`'s.
const MAX_NAME: usize = 262_144;

/// Decodes a map's update; `None` for any other packet.
pub(super) fn handle_raw_map_packet(
    packet_id: u32,
    payload: &[u8],
    event_tx: &Sender<NetworkEvent>,
) -> Option<DecodeResult<()>> {
    let name = PacketTable::native().name_of(Phase::Game, Direction::Clientbound, packet_id);
    if name != Some("map_item_data") {
        return None;
    }
    let mut r = Reader::new(payload);
    let update = read(&mut r).map(|update| MapUpdate {
        tints: read_tints(&mut r),
        ..update
    });
    Some(update.map(|update| send_ordered(event_tx, NetworkEvent::Map(update))))
}

fn read(r: &mut Reader) -> DecodeResult<MapUpdate> {
    let id = r.var_i32()?;
    let _scale = r.u8()?;
    let _locked = r.bool()?;
    let markers = r.optional(|r| {
        r.list(MAX_MARKERS, |r| {
            let kind = r.varint()?;
            let (x, y, turn) = (r.i8()?, r.i8()?, r.i8()?);
            r.optional(|r| {
                // The name, a component.
                let tag = r.u8()?;
                r.skip_nbt_payload(tag, 0)
            })?;
            Ok(Marker { kind, x, y, turn })
        })
    })?;
    let width = r.u8()?;
    let patch = if width == 0 {
        None
    } else {
        let (height, x, z) = (r.u8()?, r.u8()?, r.u8()?);
        let colors = r.byte_array(SIDE * SIDE)?;
        let patch = Patch::new([x, z], [width, height], colors);
        Some(patch.ok_or_else(|| r.error("map patch out of bounds"))?)
    };
    Ok(MapUpdate {
        id,
        markers,
        patch,
        tints: None,
    })
}

/// What Moonlight writes after vanilla's part (`MapItemDataPacketMixin`): the
/// map's place, mods' own markers and mods' data. Anything else there is left
/// alone, as is a marker with more to it than the usual.
fn read_tints(r: &mut Reader) -> Option<TintUpdate> {
    if r.remaining() == 0 {
        return None;
    }
    r.optional(|r| {
        r.identifier()?;
        Ok((r.varint()?, r.varint()?))
    })
    .ok()?;
    r.optional(|r| {
        r.list(MAX_MARKERS, |r| {
            r.identifier()?;
            r.bytes(3)?;
            r.optional(|r| r.utf(MAX_NAME))
        })
    })
    .ok()?;
    if !r.bool().ok()? {
        return None;
    }
    TintUpdate::read(&named_nbt(r)??)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: [u8; 3] = [7, 2, 0];

    fn update(body: &[u8]) -> DecodeResult<MapUpdate> {
        read(&mut Reader::new(&[&HEAD[..], body].concat()))
    }

    #[test]
    fn a_part_of_a_map_and_its_markers_are_read() {
        let named = [1, 2, 0, 0xF6, 10, 8, 0, 10, 1, 2, 3, 1, 8, 0, 1, b'x'];
        let read = update(&[&named[..], &[2, 1, 5, 6, 2, 40, 41, 9]].concat()).unwrap();
        assert_eq!(read.id, 7);
        let markers = read.markers.unwrap();
        assert_eq!(
            markers[0],
            Marker {
                kind: 0,
                x: -10,
                y: 10,
                turn: 8
            }
        );
        assert_eq!((markers.len(), markers[1].kind), (2, 10));
        assert_eq!(read.patch, Patch::new([5, 6], [2, 1], &[40, 41]));
    }

    #[test]
    fn mods_data_after_the_map_is_read_or_left() {
        let tints = |body: &[u8]| read_tints(&mut Reader::new(body));
        let place = [1, 3, b'a', b':', b'b', 5, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F];
        let marker = [1, 1, 3, b'm', b':', b'x', 1, 2, 3, 1, 2, b'"', b'"'];
        let mut data = vec![1, 10, 0, 0, 10, 0, 9];
        data.extend_from_slice(b"positions");
        data.extend_from_slice(&[7, 0, 5]);
        data.extend_from_slice(b"pos_4");
        data.extend_from_slice(&[0, 0, 0, 1, 17, 0, 0]);
        let whole = [&place[..], &marker, &data].concat();
        assert!(tints(&whole).is_some());
        assert!(tints(&[&[0, 0][..], &data].concat()).is_some());
        for end in 0..whole.len() {
            assert!(tints(&whole[..end]).is_none(), "cut at {end}");
        }
        assert!(tints(&[0, 0, 0]).is_none(), "nothing told");
    }

    #[test]
    fn a_part_that_does_not_fit_is_refused() {
        assert!(update(&[0, 0]).unwrap().patch.is_none());
        assert!(
            update(&[0, 2, 1, 127, 0, 2, 1, 1]).is_err(),
            "past the edge"
        );
        assert!(update(&[0, 2, 2, 0, 0, 3, 1, 1, 1]).is_err(), "too short");
        assert!(update(&[1, 0xFF, 0xFF, 0x7F]).is_err(), "too many markers");
    }
}
