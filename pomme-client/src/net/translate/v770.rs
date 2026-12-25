use super::*;

/// Rewrites a native `player_command` payload (`entityId, action, data`
/// varints) for pre-1.21.6 wires, where PRESS/RELEASE_SHIFT_KEY still head
/// the action enum: every newer ordinal shifts up two.
pub(super) fn translate_player_command(old_id: u32, payload: &[u8]) -> Vec<Vec<u8>> {
    let parse = || {
        let mut pos = 0;
        let entity_id = wire::read_varint(payload, &mut pos)?;
        let action = wire::read_varint(payload, &mut pos)?;
        Some((entity_id, action, pos))
    };
    let Some((entity_id, action, data_at)) = parse() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(payload.len() + 3);
    wire::write_varint(&mut out, old_id);
    wire::write_varint(&mut out, entity_id);
    wire::write_varint(&mut out, action + 2);
    out.extend_from_slice(&payload[data_at..]);
    vec![out]
}

/// `player_input`'s shift bit.
const SHIFT: u8 = 1 << 5;
/// 1.21.5's `ServerboundPlayerCommandPacket.Action`.
const PRESS_SHIFT_KEY: u32 = 0;
const RELEASE_SHIFT_KEY: u32 = 1;

/// The player's sneaking as last told to a pre-1.21.6 server.
#[derive(Debug, Default)]
pub(super) struct Sneak {
    player: u32,
    pressed: bool,
}

impl Sneak {
    /// Starts over for the player a native `login` names.
    pub(super) fn log_in(&mut self, login: &[u8]) {
        let player = login.first_chunk().map(|id| u32::from_be_bytes(*id));
        *self = Self {
            player: player.unwrap_or_default(),
            pressed: false,
        };
    }
}

impl Translation {
    /// The `player_command` a native `player_input` stands for when it starts
    /// or ends sneaking (`LocalPlayer.sendPosition` before 1.21.6).
    pub(super) fn sneak_frame(&self, frame: &[u8], sneak: &mut Sneak) -> Option<Vec<u8>> {
        let ids = self.game_ids.as_ref()?.v770.as_ref()?;
        let mut pos = 0;
        if wire::read_varint(frame, &mut pos)? != ids.player_input_id {
            return None;
        }
        let pressed = frame.get(pos)? & SHIFT != 0;
        if std::mem::replace(&mut sneak.pressed, pressed) == pressed {
            return None;
        }
        let action = match pressed {
            true => PRESS_SHIFT_KEY,
            false => RELEASE_SHIFT_KEY,
        };
        let mut out = Vec::with_capacity(8);
        wire::write_varint(&mut out, ids.player_command_old_id);
        wire::write_varint(&mut out, sneak.player);
        wire::write_varint(&mut out, action);
        wire::write_varint(&mut out, 0); // data
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_server_hears_when_sneaking_starts_and_ends() {
        let tables = cached(763).unwrap();
        let ids = tables.game_ids.as_ref().unwrap().v770.as_ref().unwrap();
        let mut sneak = Sneak::default();
        sneak.log_in(&[0, 0, 0, 9, 1]);
        let mut send = |bits: u8| {
            let mut frame = Vec::new();
            wire::write_varint(&mut frame, ids.player_input_id);
            frame.push(bits);
            tables.sneak_frame(&frame, &mut sneak)
        };
        let command = ids.player_command_old_id as u8;
        assert_eq!(send(1), None);
        assert_eq!(
            send(SHIFT | 1),
            Some(vec![command, 9, PRESS_SHIFT_KEY as u8, 0])
        );
        assert_eq!(send(SHIFT), None);
        assert_eq!(send(0), Some(vec![command, 9, RELEASE_SHIFT_KEY as u8, 0]));
    }
}
