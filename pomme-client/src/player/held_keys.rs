//! Keys a mod acts on while they are held. Its server half can't see them, so
//! the mod's client says when one goes down or up; `held_keys` in
//! `modded/compat/<mod>.json` says how.

use std::sync::LazyLock;

use pomme_protocol::serverbound::GamePacket;
use serde::Deserialize;

use crate::app::input::Action;
use crate::compat::FILES;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HeldKey {
    /// The mod's Forge channel, and its message's number there.
    channel: String,
    message: u8,
    key: Key,
    /// Repeated after this many ticks, for a mod that forgets it.
    every: Option<u32>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Key {
    Sneak,
    MineVein,
}

/// Those of the pack's own mods.
static ALL: LazyLock<Vec<HeldKey>> = LazyLock::new(|| {
    let Some(pack) = pomme_modpack::active() else {
        return Vec::new();
    };
    let has = |name: &str| pack.manifest.mods.iter().any(|known| known.id == name);
    load(has)
});

fn load(has: impl Fn(&str) -> bool) -> Vec<HeldKey> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        held_keys: Vec<HeldKey>,
    }
    let read = |(name, json): &(&str, &str)| match serde_json::from_str::<File>(json) {
        Ok(file) => file.held_keys,
        Err(error) => {
            tracing::error!("Held keys of {name}: {error}");
            Vec::new()
        }
    };
    FILES
        .iter()
        .filter(|(name, _)| has(name))
        .flat_map(read)
        .collect()
}

/// What the server was last told.
#[derive(Debug, Default)]
pub struct HeldKeys(Vec<bool>);

impl HeldKeys {
    /// Runs once per tick; `held` is whether an action's key is down.
    pub fn tick(&mut self, tick: u64, held: impl Fn(Action) -> bool, send: impl Fn(GamePacket)) {
        self.update(&ALL, tick, held, send);
    }

    fn update(
        &mut self,
        keys: &[HeldKey],
        tick: u64,
        held: impl Fn(Action) -> bool,
        send: impl Fn(GamePacket),
    ) {
        self.0.resize(keys.len(), false);
        for (key, told) in keys.iter().zip(&mut self.0) {
            let down = held(match key.key {
                Key::Sneak => Action::Sneak,
                Key::MineVein => Action::MineVein,
            });
            let again = down
                && key
                    .every
                    .is_some_and(|every| tick.is_multiple_of(every.max(1).into()));
            if down != *told || again {
                *told = down;
                send(GamePacket::CustomPayload {
                    id: key.channel.clone(),
                    data: vec![key.message, down.into()],
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn a_key_is_told_when_it_changes_and_again_when_asked() {
        let keys = load(|name| name == "carryon" || name == "veinmining");
        assert_eq!(keys.len(), 2);
        let sent = RefCell::new(Vec::new());
        let send = |packet| {
            if let GamePacket::CustomPayload { id, data } = packet {
                sent.borrow_mut().push((id, data[1]));
            }
        };
        let mut state = HeldKeys::default();
        for tick in 1..=10 {
            state.update(&keys, tick, |_| (3..9).contains(&tick), send);
        }
        let of = |channel: &str| -> Vec<u8> {
            let sent = sent.borrow();
            let own = sent.iter().filter(|(id, _)| id.starts_with(channel));
            own.map(|(_, down)| *down).collect()
        };
        assert_eq!(of("carryon"), [1, 0]);
        assert_eq!(of("veinmining"), [1, 1, 0]);
        assert!(load(|_| false).is_empty());
    }
}
