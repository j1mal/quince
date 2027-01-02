//! Crawl on Demand: lying down with a key. The server is told, and its word
//! on it counts.

use pomme_protocol::codec::Reader;
use pomme_protocol::serverbound::GamePacket;

use crate::app::input::{Action, InputState};
use crate::app::phases::in_game::GameState;
use crate::net::NetworkEvent;
use crate::net::sender::PacketSender;
use crate::pack_features::Feature;

const CHANNEL: &str = "crawlondemand:main";

/// The held key, as the last tick saw it.
#[derive(Default)]
pub struct Hold {
    down: bool,
    /// A screen was open; what the key did meanwhile doesn't count.
    covered: bool,
}

impl Hold {
    /// Whether the key starts or ends a crawl now.
    fn tick(&mut self, down: bool, covered: bool) -> Option<bool> {
        if covered {
            self.covered = true;
            return None;
        }
        let was_covered = std::mem::take(&mut self.covered);
        let changed = std::mem::replace(&mut self.down, down) != down;
        (changed && !(was_covered && down)).then_some(down)
    }
}

/// A tick of the two keys.
pub fn tick(game: &mut GameState, sender: &PacketSender, input: &mut InputState) {
    if !Feature::Crawl.is_on() {
        return;
    }
    let covered = !game.input_live();
    let held = game.crawl.tick(input.action_held(Action::Crawl), covered);
    let toggles = input.take_clicks(Action::ToggleCrawl) % 2 == 1;
    let toggled = (toggles && !covered).then_some(!game.player.crawling);
    for crawls in [toggled, held].into_iter().flatten() {
        if crawls || game.player.crawling {
            game.player.crawling = crawls;
            sender.send(GamePacket::CustomPayload {
                id: CHANNEL.to_owned(),
                data: vec![0, u8::from(crawls)],
            });
        }
    }
}

/// The server's word, for a `custom_payload` that is one.
pub fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    let mut data = Reader::new(payload);
    if data.utf(256).ok()? != CHANNEL || data.u8().ok()? != 0 {
        return None;
    }
    let crawls = data.bool().map_err(|e| e.to_string());
    Some(crawls.map(NetworkEvent::Crawling))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_counts_while_no_screen_is_open() {
        let mut hold = Hold::default();
        assert_eq!(hold.tick(true, false), Some(true));
        assert_eq!(hold.tick(true, false), None);
        assert_eq!(hold.tick(false, true), None);
        // Let go behind a screen: it ends after it.
        assert_eq!(hold.tick(false, false), Some(false));
        // Pressed behind one: nothing.
        assert_eq!(hold.tick(true, true), None);
        assert_eq!(hold.tick(true, false), None);
        assert_eq!(hold.tick(false, false), Some(false));
    }

    #[test]
    fn the_servers_word_is_read() {
        let mut payload = Vec::new();
        pomme_protocol::wire::write_utf(&mut payload, CHANNEL);
        payload.extend([0, 1]);
        assert!(matches!(
            event(&payload),
            Some(Ok(NetworkEvent::Crawling(true)))
        ));
        payload.pop();
        assert!(matches!(event(&payload), Some(Err(_))));
        payload.truncate(3);
        assert!(event(&payload).is_none());
    }
}
