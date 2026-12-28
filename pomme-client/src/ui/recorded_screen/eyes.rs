//! The eyes beside Curios' slots, which show or hide what is worn there. The
//! recording has them as they were for its player; how they are for ours is
//! what the server says of the slots (`net/curios.rs`).

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_protocol::serverbound::GamePacket;

use super::{Image, State as Screen, View, place_of};
use crate::net::curios::Eye;
use crate::renderer::pipelines::menu_overlay::TooltipLine;
use crate::ui::text::TextSpan;
use crate::ui::{common, pack_tooltips};

/// The section `slot_eyes` of a mod's file, by the menu.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Kind {
    texture: String,
    /// The menu's first slot that can have one.
    first: usize,
    /// Where it is from its slot, and its size.
    at: [f32; 4],
    shown: [f32; 4],
    hidden: [f32; 4],
    /// What it says, as a translation key.
    says: String,
}

#[derive(Default)]
pub struct State {
    kind: Option<&'static Kind>,
    /// Of each of those slots; empty until the server told of them.
    eyes: Vec<Option<Eye>>,
}

impl State {
    pub fn of_menu(name: &str) -> Self {
        static KINDS: LazyLock<HashMap<String, Kind>> =
            LazyLock::new(|| pack_tooltips::section("slot_eyes").unwrap_or_default());
        Self {
            kind: KINDS.get(name),
            eyes: Vec::new(),
        }
    }

    /// Takes the eyes as they are now, if the screen has any.
    pub fn follow(&mut self, eyes: impl FnOnce() -> Vec<Option<Eye>>) {
        if self.kind.is_some() {
            self.eyes = eyes();
        }
    }

    fn known(&self) -> Option<(&'static Kind, u16)> {
        let kind = self.kind.filter(|_| !self.eyes.is_empty())?;
        Some((kind, place_of(&kind.texture)?))
    }

    /// The recording's own pictures of them, which then aren't drawn.
    pub fn pictures(&self) -> Vec<(u16, [f32; 4])> {
        let known = self.known().into_iter();
        known
            .flat_map(|(kind, texture)| [(texture, kind.shown), (texture, kind.hidden)])
            .collect()
    }

    /// Whether the recording's button at `rect` is one.
    pub fn replaces(&self, rect: [f32; 4]) -> bool {
        let known = self.known();
        known.is_some_and(|(kind, _)| rect[2..] == kind.at[2..])
    }
}

impl View<'_> {
    /// Presses the eye under the cursor, and tells what goes over the slots.
    pub(super) fn eyes(&mut self, state: &mut Screen) -> Vec<Image> {
        let Some((kind, texture)) = state.eyes.known() else {
            return Vec::new();
        };
        let mut images = Vec::new();
        let slots = state.shown(self.screen).slots.iter().skip(kind.first);
        for (slot, eye) in slots.zip(&state.eyes.eyes) {
            let Some(eye) = eye.as_ref().filter(|_| slot.active) else {
                continue;
            };
            let [x, y, w, h] = kind.at;
            let rect = [slot.x + x, slot.y + y, w, h];
            images.push(Image {
                texture,
                rect,
                uv: if eye.hidden { kind.hidden } else { kind.shown },
            });
            if !self.panel.holds(self.cursor, rect) {
                continue;
            }
            self.pointer = true;
            let says = crate::lang::translate(&kind.says).unwrap_or(&kind.says);
            let span = TextSpan::new(says.to_owned(), common::WHITE);
            self.tooltip = Some(vec![TooltipLine::from_spans(vec![span])]);
            if self.input.left_pressed && self.press().is_some() {
                let (id, data) = eye.press();
                state.outbox.push(GamePacket::CustomPayload {
                    id: id.to_owned(),
                    data,
                });
                state.pressed = true;
            }
        }
        images
    }
}
