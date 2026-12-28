//! `map_item_data` (`ClientboundMapItemDataPacket`): the part of a map that
//! changed, and what is marked on it.

use crossbeam_channel::Sender;
use pomme_protocol::codec::{DecodeResult, Reader};
use pomme_protocol::{Direction, PacketTable, Phase};

use super::NetworkEvent;
use super::handler::send_ordered;
use crate::world::maps::{MapUpdate, Marker, Patch, SIDE};

/// More than anyone could tell apart on a map.
const MAX_MARKERS: usize = 1024;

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
    // What a mod (Moonlight) writes after vanilla's part is left alone.
    let update = read(&mut Reader::new(payload));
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
    Ok(MapUpdate { id, markers, patch })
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
