//! The eyes beside Curios' slots, which show or hide what is worn there. The
//! recording has them as they were for its player; how they are for ours is
//! what the server says of the slots (`net/curios.rs`).

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_protocol::serverbound::GamePacket;

use super::{Image, Slot, State as Screen, Text, View, place_of};
use crate::net::curios::Shown;
use crate::renderer::pipelines::menu_overlay::{SpriteId, TooltipLine};
use crate::resources::ResourceId;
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
    /// Where the menu's name is.
    title: [f32; 2],
    /// The kinds of slots it has, in its order; those of Curios' own menus
    /// if none.
    #[serde(default)]
    kinds: Vec<String>,
    /// The pictures empty slots may have; which kind of slot has which, the
    /// server says.
    icons: Vec<String>,
}

static KINDS: LazyLock<HashMap<String, Kind>> = LazyLock::new(|| {
    let mods = pack_tooltips::sections::<HashMap<String, Kind>>("slot_eyes");
    mods.flatten().collect()
});

/// The texture of a picture on 1.20.1's block atlas.
fn texture_of(icon: &str) -> Option<String> {
    let (namespace, path) = icon.split_once(':')?;
    Some(format!("{namespace}:textures/{path}.png"))
}

/// The images drawn here, for the screens' own list of them.
pub fn textures() -> Vec<ResourceId> {
    let icons = KINDS.values().flat_map(|kind| &kind.icons);
    let id = |icon: &String| {
        let name = texture_of(icon)?;
        let (namespace, path) = name.split_once(':')?;
        ResourceId::from_parts(namespace, path).ok()
    };
    icons.filter_map(id).collect()
}

#[derive(Default)]
pub struct State {
    kind: Option<&'static Kind>,
    /// Empty until the server told of them.
    slots: Vec<Shown>,
}

impl State {
    pub fn of_menu(name: &str) -> Self {
        Self {
            kind: KINDS.get(name),
            slots: Vec::new(),
        }
    }

    /// Takes the slots as they are now, if the screen has eyes.
    pub fn follow(&mut self, slots: impl FnOnce(&[String]) -> Vec<Shown>) {
        if let Some(kind) = self.kind {
            self.slots = slots(&kind.kinds);
        }
    }

    fn slot(&self, num: usize) -> Option<&Shown> {
        self.slots.get(num.checked_sub(self.kind?.first)?)
    }

    /// What the slot `num` is called, which is said of an empty one.
    pub(super) fn name(&self, num: usize) -> Option<Vec<TooltipLine>> {
        let key = format!("curios.identifier.{}", self.slot(num)?.kind);
        let name = crate::lang::translate(&key)?;
        let span = TextSpan::new(name.to_owned(), common::WHITE);
        Some(vec![TooltipLine::from_spans(vec![span])])
    }

    fn known(&self) -> Option<(&'static Kind, u16)> {
        let kind = self.kind.filter(|_| !self.slots.is_empty())?;
        Some((kind, place_of(&kind.texture)?))
    }

    /// The recording's own pictures of them, which then aren't drawn.
    pub fn pictures(&self) -> Vec<(u16, [f32; 4])> {
        let known = self.known().into_iter();
        known
            .flat_map(|(kind, texture)| [(texture, kind.shown), (texture, kind.hidden)])
            .collect()
    }

    /// The picture in the slot `num`, `slot`, while it is empty.
    pub(super) fn empty(&self, num: usize, slot: &Slot) -> Option<SpriteId> {
        self.kind?;
        match slot.inventory {
            Some(39) => Some(SpriteId::EmptyHelmet),
            Some(38) => Some(SpriteId::EmptyChestplate),
            Some(37) => Some(SpriteId::EmptyLeggings),
            Some(36) => Some(SpriteId::EmptyBoots),
            Some(40) => Some(SpriteId::EmptyShield),
            Some(_) => None,
            None => {
                let texture = texture_of(self.slot(num)?.icon.as_ref()?)?;
                place_of(&texture).map(SpriteId::Recorded)
            }
        }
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
        let [x, y] = kind.title;
        let title = Text {
            text: self.title.to_owned(),
            x,
            y,
            color: 0x40_4040,
            ..Text::default()
        };
        self.texts(&[title], state);
        let mut images = Vec::new();
        let slots = state.shown(self.screen).slots.iter().skip(kind.first);
        for (slot, shown) in slots.zip(&state.eyes.slots) {
            let Some(eye) = shown.eye.as_ref().filter(|_| slot.active) else {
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
