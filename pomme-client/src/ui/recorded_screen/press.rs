//! What a mod's button sends, as the exporter overheard it: messages with
//! gaps for what belongs to one menu or player, which are filled in here.

use std::collections::HashMap;

use pomme_item::ItemStack;
use pomme_protocol::serverbound::GamePacket;
use pomme_protocol::wire::{write_block_pos, write_utf, write_varint};

use crate::net::old_items;
use crate::position::BlockPos;

/// The most messages one button sends, and pieces one message has.
const MAX_MESSAGES: usize = 16;
const MAX_PARTS: usize = 64;

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Message {
    Payload {
        channel: String,
        data: Vec<Part>,
    },
    /// Vanilla's own button message.
    Button {
        button: i32,
    },
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Part {
    Hex(String),
    /// Written with its length before it; `%index` is the choice's place in
    /// the list and `%player` the player's UUID.
    Text {
        text: String,
    },
    Gap {
        is: Is,
        r#as: As,
    },
    /// What the screen's setting of that name has.
    Setting {
        setting: String,
        r#as: As,
    },
}

#[derive(serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Is {
    Block,
    Entity,
    Menu,
    Player,
    /// The stack on the cursor.
    Cursor,
    /// No stack at all.
    Nothing,
    /// The stack chosen from a list.
    Choice,
    /// Its place in the list.
    Index,
    /// The mouse button: 0 for left, 1 for right.
    Mouse,
    Shift,
    Control,
}

#[derive(serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum As {
    Long,
    Ints,
    Int,
    Varint,
    Byte,
    Uuid,
    Name,
    /// A 1.20.1 stack as a tag, `{id, Count, tag}`.
    Tag,
    /// A 1.20.1 stack as the game's own messages have it.
    Item,
    /// The number of its item, as a varint.
    Kind,
}

/// What the gaps are filled with.
pub struct Fill<'a> {
    pub menu: i32,
    pub block: Option<BlockPos>,
    pub entity: Option<i32>,
    pub player: (uuid::Uuid, &'a str),
    pub cursor: &'a ItemStack,
    pub choice: Option<(usize, &'a ItemStack)>,
    pub right: bool,
    pub shift: bool,
    pub control: bool,
    pub settings: &'a HashMap<String, i32>,
}

impl Fill<'_> {
    /// The messages to send, or none if one can't be made: a mod's button
    /// may count on all of them.
    pub fn messages(&self, messages: &[Message]) -> Vec<GamePacket> {
        if messages.len() > MAX_MESSAGES {
            return Vec::new();
        }
        let all: Option<Vec<_>> = messages
            .iter()
            .map(|message| self.message(message))
            .collect();
        all.unwrap_or_else(|| {
            tracing::warn!("A button's message can't be filled in: {messages:?}");
            Vec::new()
        })
    }

    fn message(&self, message: &Message) -> Option<GamePacket> {
        match message {
            Message::Button { button } => {
                let button_id = match self.choice {
                    Some((index, _)) => i32::try_from(index).ok()?,
                    None => *button,
                };
                Some(GamePacket::ContainerButtonClick {
                    container_id: self.menu,
                    button_id,
                })
            }
            Message::Payload { channel, data } => {
                let mut out = Vec::new();
                for part in data.iter().take(MAX_PARTS) {
                    match part {
                        Part::Hex(text) => read_hex(text, &mut out)?,
                        Part::Text { text } => write_utf(&mut out, &self.text(text)?),
                        Part::Gap { is, r#as } => self.gap(*is, *r#as, &mut out)?,
                        Part::Setting { setting, r#as } => {
                            number(*self.settings.get(setting)?, *r#as, &mut out)?;
                        }
                    }
                }
                Some(GamePacket::CustomPayload {
                    id: channel.clone(),
                    data: out,
                })
            }
        }
    }

    fn text(&self, text: &str) -> Option<String> {
        let text = text.replace("%player", &self.player.0.to_string());
        if !text.contains("%index") {
            return Some(text);
        }
        Some(text.replace("%index", &self.choice?.0.to_string()))
    }

    fn gap(&self, is: Is, form: As, out: &mut Vec<u8>) -> Option<()> {
        let number = match is {
            Is::Block => {
                let at = self.block?;
                match form {
                    As::Long => write_block_pos(out, (at.x, at.y, at.z)),
                    As::Ints => [at.x, at.y, at.z]
                        .iter()
                        .for_each(|axis| out.extend(axis.to_be_bytes())),
                    _ => return None,
                }
                return Some(());
            }
            Is::Player => {
                match form {
                    As::Uuid => out.extend(self.player.0.as_bytes()),
                    As::Name => write_utf(out, self.player.1),
                    _ => return None,
                }
                return Some(());
            }
            Is::Cursor | Is::Nothing | Is::Choice => {
                let stack = match is {
                    Is::Cursor => self.cursor,
                    Is::Nothing => &ItemStack::Empty,
                    _ => self.choice?.1,
                };
                match form {
                    As::Tag => old_items::write_tag(stack, out),
                    As::Item => old_items::write(stack, out)?,
                    As::Kind => write_varint(out, old_items::number(stack)?),
                    _ => return None,
                }
                return Some(());
            }
            Is::Entity => self.entity?,
            Is::Menu => self.menu,
            Is::Index => i32::try_from(self.choice?.0).ok()?,
            Is::Mouse => self.right.into(),
            Is::Shift => self.shift.into(),
            Is::Control => self.control.into(),
        };
        self::number(number, form, out)
    }
}

fn number(number: i32, form: As, out: &mut Vec<u8>) -> Option<()> {
    match form {
        As::Int => out.extend(number.to_be_bytes()),
        As::Varint => write_varint(out, number as u32),
        As::Byte => out.push(number as u8),
        _ => return None,
    }
    Some(())
}

fn read_hex(text: &str, out: &mut Vec<u8>) -> Option<()> {
    let digits = text.as_bytes();
    if !digits.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    for pair in digits.as_chunks::<2>().0 {
        let pair = std::str::from_utf8(pair).ok()?;
        out.push(u8::from_str_radix(pair, 16).ok()?);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buttons_message_is_filled_in() {
        let messages: Vec<Message> = serde_json::from_str(
            r#"[{"channel":"a:b","data":["0501",{"is":"block","as":"long"},{"is":"menu","as":"byte"},
                  {"is":"entity","as":"varint"},"ff",{"setting":"down","as":"byte"}]},{"button":3}]"#,
        )
        .unwrap();
        let at = BlockPos::new(1, 2, 3);
        let mut fill = Fill {
            menu: 7,
            block: Some(at),
            entity: Some(300),
            player: (uuid::Uuid::nil(), "Me"),
            cursor: &ItemStack::Empty,
            choice: None,
            right: false,
            shift: false,
            control: false,
            settings: &HashMap::from([("down".to_owned(), 1)]),
        };
        let sent = fill.messages(&messages);
        let [
            GamePacket::CustomPayload { id, data },
            GamePacket::ContainerButtonClick { button_id: 3, .. },
        ] = &sent[..]
        else {
            panic!("{sent:?}");
        };
        let mut expected = vec![5, 1];
        write_block_pos(&mut expected, (1, 2, 3));
        expected.extend([7, 0xAC, 2, 0xFF, 1]);
        assert_eq!((id.as_str(), data), ("a:b", &expected));
        // Nothing goes out half.
        fill.entity = None;
        assert!(fill.messages(&messages).is_empty());
    }

    #[test]
    fn a_written_message_names_the_choice() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../../../../modded/compat/bountiful.json")).unwrap();
        let choose = file["offer_lists"]["bountiful:board"]["choose"].clone();
        let choose: Vec<Message> = serde_json::from_value(choose).unwrap();
        let mut fill = Fill {
            menu: 1,
            block: None,
            entity: None,
            player: (uuid::Uuid::nil(), "Me"),
            cursor: &ItemStack::Empty,
            choice: Some((12, &ItemStack::Empty)),
            right: false,
            shift: false,
            control: false,
            settings: &HashMap::new(),
        };
        let sent = fill.messages(&choose);
        let [GamePacket::CustomPayload { id, data }] = &sent[..] else {
            panic!("{sent:?}");
        };
        assert_eq!(id, "bountiful:select_bounty");
        let text = r#"{"index":12,"uuidString":"00000000-0000-0000-0000-000000000000"}"#;
        assert_eq!(data[..2], [1, text.len() as u8]);
        assert_eq!(&data[2..], text.as_bytes());
        fill.choice = None;
        assert!(fill.messages(&choose).is_empty());
    }

    #[test]
    fn bad_hexadecimal_is_refused() {
        let mut out = Vec::new();
        assert!(read_hex("0g", &mut out).is_none());
        assert!(read_hex("012", &mut out).is_none());
        assert!(read_hex("é", &mut out).is_none());
    }
}
