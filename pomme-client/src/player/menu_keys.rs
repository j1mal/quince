//! Keys that open a mod's menu. Its client half only says that the key was
//! pressed; `menu_keys` in `modded/compat/<mod>.json` says how.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_protocol::serverbound::GamePacket;
use serde::Deserialize;

use crate::app::input::Action;
use crate::compat::FILES;
use crate::net::sender::PacketSender;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
enum Key {
    WornItems,
    Backpack,
    StorageRemote,
    Accessories,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    channel: String,
    data: Vec<u8>,
}

/// Those of the pack's own mods.
static ALL: LazyLock<Vec<(Key, Message)>> = LazyLock::new(|| {
    let Some(pack) = pomme_modpack::active() else {
        return Vec::new();
    };
    load(|name| pack.manifest.mods.iter().any(|known| known.id == name))
});

fn load(has: impl Fn(&str) -> bool) -> Vec<(Key, Message)> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        menu_keys: HashMap<Key, Message>,
    }
    let read = |(name, json): &(&str, &str)| match serde_json::from_str::<File>(json) {
        Ok(file) => file.menu_keys,
        Err(error) => {
            tracing::error!("Menu keys of {name}: {error}");
            HashMap::new()
        }
    };
    let own = FILES.iter().filter(|(name, _)| has(name));
    own.flat_map(read).collect()
}

/// Tells the server of the keys `pressed` finds pressed.
pub fn send(sender: &PacketSender, mut pressed: impl FnMut(Action) -> bool) {
    for (key, message) in ALL.iter() {
        let action = match key {
            Key::WornItems => Action::WornItems,
            Key::Backpack => Action::Backpack,
            Key::StorageRemote => Action::StorageRemote,
            Key::Accessories => Action::Accessories,
        };
        if pressed(action) {
            sender.send(GamePacket::CustomPayload {
                id: message.channel.clone(),
                data: message.data.clone(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_are_those_of_the_packs_mods() {
        assert_eq!(load(|_| true).len(), 4);
        let one = load(|name| name == "curios");
        assert_eq!(one[0].0, Key::WornItems);
        assert_eq!(one[0].1.data, [0, 0]);
    }
}
