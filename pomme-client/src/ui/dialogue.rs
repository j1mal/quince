//! Talking to a mod's character in a window only its client code knows: the
//! server names the character, the player's answer goes back as a number.
//! `dialogues` in `modded/compat/<mod>.json` describes each one
//! (docs/modded/entities.md).

use std::sync::LazyLock;

use pomme_protocol::serverbound::GamePacket;
use serde::Deserialize;

use super::mod_screens::{Action, Frame, TITLE};
use crate::compat::FILES;

const WIDTH: f32 = 260.0;
const BUTTON_HEIGHT: f32 = 20.0;
const GAP: f32 = 4.0;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Dialogue {
    /// The mod's Forge channel, and its messages' numbers there.
    channel: String,
    opens: u8,
    reply: u8,
    /// The answer sent by closing the window.
    leave: u8,
    pages: Vec<Page>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    text: String,
    choices: Vec<Choice>,
}

/// An answer: a number for the server, or another page.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    text: String,
    says: Option<u8>,
    page: Option<usize>,
}

static ALL: LazyLock<Vec<Dialogue>> = LazyLock::new(load);

fn load() -> Vec<Dialogue> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        dialogues: Vec<Dialogue>,
    }
    let read = |(name, json): &(&str, &str)| match serde_json::from_str::<File>(json) {
        Ok(file) => file.dialogues,
        Err(error) => {
            tracing::error!("Dialogues of {name}: {error}");
            Vec::new()
        }
    };
    FILES.iter().flat_map(read).collect()
}

/// A conversation with entity `with`.
#[derive(Debug)]
pub struct Conversation {
    dialogue: &'static Dialogue,
    with: i32,
    page: usize,
    pub leaving: bool,
}

/// The conversation that message `kind` of `channel` starts.
pub fn opened(channel: &str, kind: u8, body: &[u8]) -> Option<Conversation> {
    let dialogue = ALL
        .iter()
        .find(|dialogue| dialogue.channel == channel && dialogue.opens == kind)?;
    Some(Conversation {
        dialogue,
        with: i32::from_be_bytes(body.try_into().ok()?),
        page: 0,
        leaving: false,
    })
}

impl Conversation {
    fn answer(&self, answer: u8) -> Action {
        let mut data = vec![self.dialogue.reply];
        data.extend(self.with.to_be_bytes());
        data.push(answer);
        Action::Send(GamePacket::CustomPayload {
            id: self.dialogue.channel.clone(),
            data,
        })
    }

    /// False once it is over.
    pub fn build(&mut self, frame: &mut Frame, actions: &mut Vec<Action>) -> bool {
        let page = self.dialogue.pages.get(self.page);
        let Some(page) = page.filter(|_| !self.leaving) else {
            actions.push(self.answer(self.dialogue.leave));
            return false;
        };
        let words = |key: &str| crate::lang::translate(key).unwrap_or(key).to_owned();
        let x = (frame.w - WIDTH) / 2.0;
        let mut y = frame.h * 0.35;
        y += frame.paragraph(x, y, WIDTH, &words(&page.text), TITLE) + 2.0 * GAP;
        for choice in &page.choices {
            if frame.button([x, y, WIDTH, BUTTON_HEIGHT], &words(&choice.text), true) {
                if let Some(next) = choice.page {
                    self.page = next;
                    return true;
                }
                actions.push(self.answer(choice.says.unwrap_or(self.dialogue.leave)));
                return false;
            }
            y += BUTTON_HEIGHT + GAP;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_answer_leads_somewhere() {
        assert!(!load().is_empty());
        for dialogue in load() {
            for choice in dialogue.pages.iter().flat_map(|page| &page.choices) {
                assert!(choice.says.is_some() != choice.page.is_some());
                assert!(choice.page.is_none_or(|page| page < dialogue.pages.len()));
            }
        }
    }

    #[test]
    fn answers_name_the_character() {
        let Some(talk) = opened("aether:main", 17, &[0, 0, 1, 2]) else {
            panic!("not opened");
        };
        let Action::Send(GamePacket::CustomPayload { id, data }) = talk.answer(1) else {
            panic!("no packet");
        };
        assert_eq!(
            (id.as_str(), data),
            ("aether:main", vec![29, 0, 0, 1, 2, 1])
        );
        assert!(opened("aether:main", 17, &[0]).is_none());
        assert!(opened("aether:main", 16, &[0, 0, 1, 2]).is_none());
    }
}
