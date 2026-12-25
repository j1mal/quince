//! When a mod's entity does something it has a recorded action for: an arm
//! swing, its death, an entity event, entity data that starts an animation, or
//! the message a few animation libraries send, `animations` of `modded/compat`.

use std::io::Cursor;

use super::modded::{read_bytes, read_utf};
use super::{SessionState, read_u8, var_u32};
use crate::compat;
use crate::entity::recorded::Cue;

/// Native and 1.20.1 `ClientboundAnimatePacket`'s swings.
const SWING_MAIN_HAND: u8 = 0;
const SWING_OFF_HAND: u8 = 3;
/// `LivingEntity.handleEntityEvent`'s death.
const DEATH: u8 = 3;

/// Wire ids of the packets that can start an action.
pub(super) struct Packets {
    pub(super) animate: u32,
    pub(super) entity_event: u32,
    pub(super) custom_payload: u32,
}

impl Packets {
    /// Notes the action that packet `wire_id` starts or ends, if any.
    pub(super) fn note(&self, wire_id: u32, payload: &[u8], state: &mut SessionState) {
        if let Some((entity, cue)) = self.read(wire_id, payload)
            && let Some(placeholder) = state.placeholders.get(&entity)
        {
            match cue {
                None => state.actions.push((entity as i32, None)),
                Some(cue) => {
                    let action = placeholder.action(&cue);
                    let action = action.map(|action| (entity as i32, Some(action)));
                    state.actions.extend(action);
                }
            }
        }
    }

    /// The entity a packet is about and what it does now, `None` for nothing.
    fn read(&self, wire_id: u32, payload: &[u8]) -> Option<(u32, Option<Cue>)> {
        let mut cur = Cursor::new(payload);
        if wire_id == self.animate {
            let entity = var_u32(&mut cur)?;
            let swing = matches!(read_u8(&mut cur)?, SWING_MAIN_HAND | SWING_OFF_HAND);
            swing.then_some((entity, Some(Cue::Swing)))
        } else if wire_id == self.entity_event {
            let entity = int(&mut cur)?;
            let cue = match read_u8(&mut cur)? {
                DEATH => Cue::Death,
                event => Cue::Event(event.into()),
            };
            Some((entity as u32, Some(cue)))
        } else if wire_id == self.custom_payload {
            let message = compat::animation_message(read_utf(&mut cur)?)?;
            if read_u8(&mut cur)? != message.number {
                return None;
            }
            let mut number = || match message.varints {
                true => var_u32(&mut cur).map(|number| number as i32),
                false => int(&mut cur),
            };
            let entity = number()?;
            let animation = u32::try_from(number()?).ok();
            Some((entity as u32, animation.map(Cue::Animation)))
        } else {
            None
        }
    }
}

fn int(cur: &mut Cursor<&[u8]>) -> Option<i32> {
    Some(i32::from_be_bytes(read_bytes(cur, 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKETS: Packets = Packets {
        animate: 1,
        entity_event: 2,
        custom_payload: 3,
    };

    #[test]
    fn the_packets_that_start_an_action_are_read() {
        assert_eq!(PACKETS.read(1, &[7, 0]), Some((7, Some(Cue::Swing))));
        assert_eq!(PACKETS.read(1, &[7, 4]), None);
        let event = |event| PACKETS.read(2, &[0, 0, 1, 0, event]);
        assert_eq!(event(3), Some((256, Some(Cue::Death))));
        assert_eq!(event(70), Some((256, Some(Cue::Event(70)))));
    }

    #[test]
    fn an_animation_librarys_message_is_read() {
        let message = |channel: &str, number: u8, animation: i32| {
            let mut payload = vec![channel.len() as u8];
            payload.extend_from_slice(channel.as_bytes());
            payload.push(number);
            payload.extend_from_slice(&9i32.to_be_bytes());
            payload.extend_from_slice(&animation.to_be_bytes());
            PACKETS.read(3, &payload)
        };
        let citadel = "citadel:main_channel";
        assert_eq!(message(citadel, 1, 2), Some((9, Some(Cue::Animation(2)))));
        assert_eq!(message(citadel, 1, -1), Some((9, None)));
        assert_eq!(message(citadel, 0, 2), None);
        assert_eq!(message("some:channel", 1, 2), None);
        assert_eq!(PACKETS.read(3, &[200]), None);

        // As Mowzie's Mobs sent them.
        let mowzie = |body: &[u8]| {
            let mut payload = vec![15];
            payload.extend_from_slice(b"mowziesmobs:net");
            payload.extend_from_slice(body);
            PACKETS.read(3, &payload)
        };
        assert_eq!(
            mowzie(&[0, 0xAA, 0xBE, 1, 3]),
            Some((24362, Some(Cue::Animation(3))))
        );
        assert_eq!(
            mowzie(&[0, 0xAA, 0xBE, 1, 255, 255, 255, 255, 15]),
            Some((24362, None))
        );
    }
}
