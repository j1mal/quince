//! Opens the screens of mods built on LDLib, which come without the game's
//! own message for a menu, and carries what is done on them to the server.

use std::time::Instant;

use pomme_item::ItemStack;

use crate::app::phases::in_game::{ContainerScreen, GameState, OpenContainer};
use crate::audio::AudioEngine;
use crate::net::sender::PacketSender;
use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::ui::container::{ContainerInput, ContainerResult, DragState};
use crate::ui::ldlib_screen::{self, Message, Screen, State};
use crate::ui::recorded_screen::Around;

pub enum Taken {
    Opened(Box<OpenContainer>),
    /// The menu of a screen the pack doesn't have, which the server should
    /// close again.
    Unknown(i32),
    Changed,
}

/// Takes in what the server says about a screen.
pub fn take(game: &mut GameState, message: Message) -> Taken {
    match message {
        Message::Update { menu, data } => {
            let Some(open) = game.open_container.as_mut().filter(|open| open.id == menu) else {
                return Taken::Changed;
            };
            if let (ContainerScreen::Ldlib(screen), Some(state)) = (open.screen, &mut open.ldlib) {
                state.update(screen, &data);
                if let (Some(count), ItemStack::Present(held)) =
                    (state.cursor_count.take(), &mut game.cursor_item)
                {
                    held.count = count;
                    if count <= 0 {
                        game.cursor_item = ItemStack::Empty;
                    }
                }
            }
            Taken::Changed
        }
        Message::Open { menu, block, data } => {
            let name = block.map(|at| {
                let state = game.chunk_store.get_block_state(at.x, at.y, at.z);
                game.block_registry.block_state_data(state).id()
            });
            let screen = name.and_then(ldlib_screen::of_block);
            let Some(screen) = screen else {
                tracing::warn!("The pack has no LDLib screen for {name:?}");
                return Taken::Unknown(menu);
            };
            tracing::info!("The server opened LDLib menu {menu}");
            Taken::Opened(Box::new(open(menu, screen, &data)))
        }
    }
}

fn open(menu: i32, screen: &'static Screen, data: &[u8]) -> OpenContainer {
    OpenContainer {
        id: menu,
        title: String::new(),
        #[cfg(feature = "test-harness")]
        menu: pomme_registry::builtin::MenuKind::Generic9x1,
        screen: ContainerScreen::Ldlib(screen),
        slots: vec![ItemStack::Empty; screen.menu().slot_count()],
        data: [0; 10],
        anvil: None,
        enchant: None,
        smithing: None,
        stonecutter: None,
        merchant: None,
        recorded: Default::default(),
        ldlib: Some(State::new(screen, data)),
        state_id: 0,
    }
}

/// Puts an opened screen before the player.
pub fn show(game: &mut GameState, open: OpenContainer) {
    game.inventory_open = false;
    game.inv_drag = None;
    game.inv_last_click = None;
    game.open_container = Some(open);
    game.sync_container_from_inventory();
}

/// Draws the screen and sends what was pressed.
#[allow(clippy::too_many_arguments)]
pub fn build(
    elements: &mut Vec<MenuElement>,
    size: (f32, f32, f32),
    cursor: (f32, f32),
    input: &ContainerInput,
    screen: &'static Screen,
    around: &Around,
    open: &mut OpenContainer,
    (held, drag, last_click): (
        &ItemStack,
        &mut Option<DragState>,
        &mut Option<(u16, Instant)>,
    ),
    (sender, audio): (&PacketSender, &AudioEngine),
) -> ContainerResult {
    let state = open.ldlib.get_or_insert_with(|| State::new(screen, &[]));
    let slots = &mut open.slots;
    let result = ldlib_screen::build(
        elements, size, cursor, input, screen, state, around, slots, held, drag, last_click,
    );
    if let Some(next) = state.turned(screen) {
        // The player's own slots stay; the server fills the others anew.
        let (old, new) = (screen.menu(), next.menu());
        slots.resize(new.slot_count(), ItemStack::Empty);
        for (at, slot) in slots.iter_mut().enumerate() {
            let own = new.player_menu_slot(at);
            if own.is_none() || own != old.player_menu_slot(at) {
                *slot = ItemStack::Empty;
            }
        }
        open.screen = ContainerScreen::Ldlib(next);
        *drag = None;
    }
    for packet in state.outbox.drain(..) {
        sender.send(packet);
    }
    if std::mem::take(&mut state.pressed) {
        audio.play_ui_sound("ui.button.click", 1.0, 1.0);
    }
    result
}
