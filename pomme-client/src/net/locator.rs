//! VanillaBackport's channel: the newer game's locator bar for 1.20.1. The
//! message is that game's `waypoint` but for how it writes colours.

use pomme_protocol::codec::{DecodeResult, Reader};
use pomme_protocol::waypoint::{TrackedWaypoint, WaypointData, WaypointId, WaypointOperation};

use super::NetworkEvent;

const CHANNEL: &str = "vanillabackport:network";
/// The message's number, in the order the mod registers them.
const TRACKED_WAYPOINT: u8 = 2;
const MAX_STRING: usize = 256;

/// The event for a `custom_payload`, if it is about a waypoint.
pub(super) fn event(payload: &[u8]) -> Option<DecodeResult<NetworkEvent>> {
    let mut data = Reader::new(payload);
    if data.utf(MAX_STRING).ok()? != CHANNEL || data.u8().ok()? != TRACKED_WAYPOINT {
        return None;
    }
    Some(waypoint(&mut data))
}

fn waypoint(r: &mut Reader) -> DecodeResult<NetworkEvent> {
    let operation = match r.varint()? {
        0 => WaypointOperation::Track,
        1 => WaypointOperation::Untrack,
        2 => WaypointOperation::Update,
        _ => return Err(r.error("unknown waypoint operation")),
    };
    let id = if r.bool()? {
        WaypointId::Uuid(r.uuid()?)
    } else {
        WaypointId::Name(r.utf(MAX_STRING)?.to_owned())
    };
    let style = r.identifier()?.to_owned();
    let color = if r.bool()? {
        let [_, rgb @ ..] = r.var_i32()?.to_be_bytes();
        Some(rgb)
    } else {
        None
    };
    let data = match r.varint()? {
        0 => WaypointData::Empty,
        1 => WaypointData::Position {
            x: r.var_i32()?,
            y: r.var_i32()?,
            z: r.var_i32()?,
        },
        2 => WaypointData::Chunk {
            x: r.var_i32()?,
            z: r.var_i32()?,
        },
        3 => WaypointData::Azimuth { angle: r.f32()? },
        _ => return Err(r.error("unknown waypoint type")),
    };
    Ok(NetworkEvent::Waypoint {
        operation,
        waypoint: TrackedWaypoint {
            id,
            style,
            color,
            data,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(end: &[u8]) -> Vec<u8> {
        let mut payload = vec![CHANNEL.len() as u8];
        payload.extend_from_slice(CHANNEL.as_bytes());
        payload.extend_from_slice(&[TRACKED_WAYPOINT, 0, 0, 1, b'a', 3, b'm', b':', b's']);
        payload.extend_from_slice(end);
        payload
    }

    #[test]
    fn a_waypoint_reads_with_and_without_a_color() {
        let read = |end: &[u8]| match event(&message(end)) {
            Some(Ok(NetworkEvent::Waypoint { waypoint, .. })) => (waypoint.color, waypoint.data),
            _ => panic!("no waypoint"),
        };
        let chunk = WaypointData::Chunk { x: 5, z: -1 };
        let minus_one = [0xff, 0xff, 0xff, 0xff, 0x0f];
        let far = [&[0, 2, 5][..], &minus_one].concat();
        assert_eq!(read(&far), (None, chunk));
        // 0xff123456, as the game keeps colours.
        let red = [&[1, 0xd6, 0xe8, 0xc8, 0xf8, 0x0f, 2, 5][..], &minus_one].concat();
        assert_eq!(read(&red), (Some([0x12, 0x34, 0x56]), chunk));
    }

    #[test]
    fn anything_else_is_left_or_an_error() {
        assert!(event(b"\x03a:b\x02").is_none());
        assert!(matches!(event(&message(&[0, 9])), Some(Err(_))));
        assert!(matches!(event(&message(&[0, 2, 5])), Some(Err(_))));
    }
}
