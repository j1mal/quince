//! Chat Heads: the face of who a chat line is from, before their name in it
//! and before the players the command suggestions list.
//!
//! The server says who wrote a player's message. For its other messages the
//! name is looked for in the text, unless it has sent a player's message
//! before: then it is taken to say so whenever there is someone.

use crate::chat_component::ClickEvent;
use crate::player::tab_list::{TabList, TabListPlayer};
use crate::ui::common;
use crate::ui::text::{InlineObject, TextSpan, span_text};

/// What a message from the server itself is addressed with in its names.
const TELL: &str = "/tell ";

#[derive(Default)]
pub struct ChatHeads {
    server_names_senders: bool,
}

impl ChatHeads {
    /// `spans` with the face in it, if the line is from a player.
    pub fn add(
        &mut self,
        spans: Vec<TextSpan>,
        sender: Option<uuid::Uuid>,
        players: &TabList,
    ) -> Vec<TextSpan> {
        let sender = sender.and_then(|uuid| players.players.get(&uuid));
        self.server_names_senders |= sender.is_some();
        let text = shown(&span_text(&spans));
        let known = sender.or_else(|| {
            (!self.server_names_senders)
                .then(|| told(&spans, players))
                .flatten()
        });
        let found = match known {
            // Before the line if their name isn't in it.
            Some(player) => Some((player, find(&text, player).unwrap_or(0))),
            None if self.server_names_senders => None,
            None => players
                .players
                .values()
                .filter_map(|player| Some((player, find(&text, player)?)))
                .min_by_key(|(player, at)| (*at, player.uuid)),
        };
        match found {
            Some((player, at)) => insert(spans, face(player), at),
            None => spans,
        }
    }
}

/// The face as a piece of text, eleven pixels wide with the space around it.
// TODO: the mod leaves the hat off players who are out of sight.
pub fn face(player: &TabListPlayer) -> TextSpan {
    let mut span = TextSpan::new("\u{fffc}".to_owned(), common::WHITE);
    span.inline_object = Some(InlineObject::Face(Box::new(InlineObject::Player {
        uuid: Some(player.uuid),
        name: Some(player.name.clone()),
        textures: player.textures.clone(),
        hat: true,
    })));
    span
}

/// The player a name in the line would write to if clicked.
fn told<'a>(spans: &[TextSpan], players: &'a TabList) -> Option<&'a TabListPlayer> {
    let name = spans.iter().find_map(|span| {
        match span.component_style.as_ref()?.click_event.as_ref()? {
            ClickEvent::SuggestCommand(command) => command.strip_prefix(TELL),
            _ => None,
        }
    })?;
    let name = name.trim();
    players.players.values().find(|player| player.name == name)
}

/// Where the player's name, or the one they're shown under, first stands in
/// `text` as a word of its own.
fn find(text: &[char], player: &TabListPlayer) -> Option<usize> {
    let shown_as = player
        .display_name
        .as_ref()
        .map(|spans| shown(&span_text(spans)));
    [Some(shown(&player.name)), shown_as]
        .into_iter()
        .flatten()
        .filter_map(|name| find_word(text, &name))
        .min()
}

fn find_word(text: &[char], name: &[char]) -> Option<usize> {
    let is_word = |ch: &char| ch.is_alphanumeric() || *ch == '_';
    let (first, last) = (name.first()?, name.last()?);
    text.windows(name.len()).enumerate().position(|(at, here)| {
        let joined_before = is_word(first) && at > 0 && is_word(&text[at - 1]);
        let joined_after = is_word(last) && text.get(at + name.len()).is_some_and(is_word);
        here == name && !joined_before && !joined_after
    })
}

/// The characters of `text` without its formatting codes.
fn shown(text: &str) -> Vec<char> {
    let mut chars = text.chars().peekable();
    let mut out = Vec::new();
    while let Some(ch) = chars.next() {
        if ch == '§' && chars.next_if(is_code).is_some() {
            continue;
        }
        out.push(ch);
    }
    out
}

fn is_code(ch: &char) -> bool {
    matches!(ch.to_ascii_lowercase(), '0'..='9' | 'a'..='f' | 'k'..='o' | 'r')
}

/// Puts `face` before the shown character `at`.
fn insert(spans: Vec<TextSpan>, face: TextSpan, at: usize) -> Vec<TextSpan> {
    let mut left = at;
    let mut face = Some(face);
    let mut out = Vec::with_capacity(spans.len() + 2);
    for span in spans {
        let length = shown(&span.text).len();
        if face.is_none() || left >= length {
            left = left.saturating_sub(length);
            out.push(span);
            continue;
        }
        // The codes before the face still count after it.
        let mut codes = String::new();
        let mut split = 0;
        let mut chars = span.text.char_indices().peekable();
        while let Some((index, ch)) = chars.next() {
            split = index;
            if ch == '§'
                && let Some((_, code)) = chars.next_if(|(_, code)| is_code(code))
            {
                codes.extend([ch, code]);
                continue;
            }
            if left == 0 {
                break;
            }
            left -= 1;
        }
        let (before, after) = span.text.split_at(split);
        if !before.is_empty() {
            out.push(span.with_text(before.to_owned()));
        }
        out.extend(face.take());
        out.push(span.with_text(codes + after));
    }
    out.extend(face);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(id: u128, name: &str) -> TabListPlayer {
        TabListPlayer::named(uuid::Uuid::from_u128(id), name)
    }

    fn players(names: &[&str]) -> TabList {
        let mut list = TabList::new();
        for (id, name) in names.iter().enumerate() {
            let player = player(id as u128, name);
            list.players.insert(player.uuid, player);
        }
        list
    }

    /// The line with `@` for the face.
    fn line(heads: &mut ChatHeads, text: &str, sender: Option<u128>, list: &TabList) -> String {
        let spans = vec![TextSpan::new(text.to_owned(), common::WHITE)];
        let spans = heads.add(spans, sender.map(uuid::Uuid::from_u128), list);
        span_text(&spans).replace('\u{fffc}', "@")
    }

    #[test]
    fn the_face_stands_before_the_senders_name() {
        let list = players(&["Ann", "Anna"]);
        let mut heads = ChatHeads::default();
        assert_eq!(
            line(&mut heads, "<Anna> hi Ann", Some(1), &list),
            "<@Anna> hi Ann"
        );
        assert_eq!(
            line(&mut heads, "someone: hi", Some(1), &list),
            "@someone: hi"
        );
        assert_eq!(line(&mut heads, "", Some(1), &list), "@");
    }

    #[test]
    fn a_servers_own_message_is_searched_until_it_names_a_sender() {
        let list = players(&["Ann", "Bob"]);
        let mut heads = ChatHeads::default();
        assert_eq!(
            line(&mut heads, "[x] Bob saw Ann", None, &list),
            "[x] @Bob saw Ann"
        );
        assert_eq!(
            line(&mut heads, "Bobby and Joann", None, &list),
            "Bobby and Joann"
        );
        assert_eq!(line(&mut heads, "[Server] hi", None, &list), "[Server] hi");
        line(&mut heads, "<Ann> hi", Some(0), &list);
        assert_eq!(line(&mut heads, "Bob left", None, &list), "Bob left");
    }

    #[test]
    fn colour_codes_neither_count_nor_end_at_the_face() {
        let list = players(&["Ann"]);
        let mut heads = ChatHeads::default();
        assert_eq!(
            line(&mut heads, "§c<Ann> hi", Some(0), &list),
            "§c<@§cAnn> hi"
        );
        assert_eq!(
            line(&mut heads, "§c§lAnn hi", Some(0), &list),
            "§c§l@§c§lAnn hi"
        );
    }
}
