//! Quark's hotbar changer: a key raises the inventory's three rows over the
//! hotbar, and a number then swaps one with it.

use pomme_item::ItemStack;
use pomme_protocol::serverbound::GamePacket;

use super::common::{FONT_SIZE, WHITE, push_item_icon};
use super::text::TextSpan;
use crate::app::input::{Action, InputState};
use crate::app::phases::in_game::GameState;
use crate::net::sender::PacketSender;
use crate::pack_features::Feature;
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId};

/// `quark:main`'s number for the swap.
const SWAP: u8 = 5;
/// Ticks for the whole way up.
const TICKS: f32 = 7.0;
const RAISED: f32 = 90.0;
const ROW: f32 = 21.0;
/// What of it lies over the hotbar itself.
const OVER_HOTBAR: f32 = 22.0;

#[derive(Default)]
pub struct HotbarChanger {
    open: bool,
    /// From 0 to 1, now and a tick ago.
    height: f32,
    before: f32,
    /// The slot selected before a number was pressed.
    selected: u8,
}

impl HotbarChanger {
    pub fn tick(&mut self) {
        self.before = self.height;
        let step = if self.open { 1.0 } else { -1.0 } / TICKS;
        self.height = (self.height + step).clamp(0.0, 1.0);
    }

    fn raised(&self, partial: f32) -> f32 {
        (self.before + (self.height - self.before) * partial) * RAISED
    }

    /// How far the bars over the hotbar are pushed up, in GUI units.
    pub fn lift(&self, partial: f32) -> f32 {
        (self.raised(partial) - OVER_HOTBAR).max(0.0)
    }

    /// One frame's keys: `pressed` its own, `number` a hotbar's. Returns the
    /// row to swap and the slot to stay on.
    fn keys(&mut self, pressed: bool, number: Option<u8>, selected: u8) -> Option<(u8, u8)> {
        if pressed {
            self.open = !self.open;
        } else if self.open
            && let Some(row) = number.filter(|row| *row < 3)
        {
            self.open = false;
            return Some((row + 1, self.selected));
        }
        self.selected = selected;
        None
    }

    /// The rows, behind the hotbar.
    pub fn draw(
        &self,
        elements: &mut Vec<MenuElement>,
        (w, h, gs): (f32, f32, f32),
        partial: f32,
        rows: &[ItemStack],
        labels: [String; 3],
        width: &dyn Fn(&[TextSpan]) -> f32,
    ) {
        if self.height <= 0.0 {
            return;
        }
        let x = (w / gs / 2.0).floor() - 91.0;
        let top = (h / gs).ceil() - self.raised(partial);
        for (row, (items, label)) in rows.chunks(9).zip(labels).enumerate() {
            let y = top + row as f32 * ROW;
            elements.push(MenuElement::Image {
                x: x * gs,
                y: y * gs,
                w: 182.0 * gs,
                h: 22.0 * gs,
                sprite: SpriteId::Hotbar,
                tint: [1.0, 1.0, 1.0, 0.75],
            });
            let mut key = TextSpan::new(label, WHITE);
            key.bold = true;
            let spans = vec![key];
            elements.push(MenuElement::TextSpans {
                x: (x - width(&spans) - 2.0) * gs,
                y: (y + 7.0) * gs,
                spans,
                scale: FONT_SIZE * gs,
                centered: false,
            });
            for (slot, stack) in items.iter().enumerate() {
                let x = x + 3.0 + slot as f32 * 20.0;
                if let ItemStack::Present(data) = stack {
                    push_item_icon(elements, x * gs, (y + 3.0) * gs, 16.0 * gs, gs, data);
                }
            }
        }
    }
}

/// What the rows are called: the keys they go by, or else their number.
pub fn labels(input: &InputState) -> [String; 3] {
    let keys = [Action::Hotbar1, Action::Hotbar2, Action::Hotbar3];
    std::array::from_fn(|row| {
        let bindings = &input.key_bindings;
        if bindings.is_bound(keys[row]) {
            bindings.key_name(keys[row]).into_owned()
        } else {
            (row + 1).to_string()
        }
    })
}

/// One frame's keys, after the hotbar's own.
pub fn keys(game: &mut GameState, sender: &PacketSender, input: &mut InputState) {
    if !Feature::HotbarChanger.is_on() || !game.input_live() {
        return;
    }
    let pressed = input.take_clicks(Action::HotbarChanger) % 2 == 1;
    let (number, selected) = (input.hotbar_key_just_pressed(), input.selected_slot());
    let Some((row, stay)) = game.hotbar_changer.keys(pressed, number, selected) else {
        return;
    };
    sender.send(GamePacket::CustomPayload {
        id: "quark:main".to_owned(),
        data: vec![SWAP, 0, 0, 0, row],
    });
    input.set_selected_slot(stay);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_swaps_only_while_it_is_open() {
        let mut changer = HotbarChanger::default();
        assert_eq!(changer.keys(false, Some(1), 4), None);
        assert_eq!(changer.keys(true, None, 4), None);
        assert!(changer.open);
        assert_eq!(changer.keys(false, Some(7), 4), None);
        assert_eq!(changer.keys(false, Some(1), 1), Some((2, 4)));
        assert!(!changer.open);
    }

    #[test]
    fn it_takes_seven_ticks_and_pushes_the_bars() {
        let mut changer = HotbarChanger::default();
        changer.keys(true, None, 0);
        changer.tick();
        assert_eq!(changer.lift(1.0), 0.0);
        for _ in 0..7 {
            changer.tick();
        }
        assert_eq!(changer.lift(1.0), 68.0);
        changer.keys(true, None, 0);
        for _ in 0..8 {
            changer.tick();
        }
        assert_eq!(changer.raised(1.0), 0.0);
    }
}
