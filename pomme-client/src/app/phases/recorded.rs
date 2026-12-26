//! What a recorded screen has to do with the world around it: the block or
//! entity its menu belongs to, and what its buttons send.

use pomme_item::components::CustomData;
use pomme_protocol::codec::Reader;
use simdnbt::owned::NbtCompound;

use crate::app::phases::in_game::{ContainerScreen, GameState, OpenContainer};
use crate::audio::AudioEngine;
use crate::net::sender::PacketSender;
use crate::player::interaction::HitResult;
use crate::position::BlockPos;
use crate::ui::recorded_screen::{Place, State, stock};

/// How far from the player a menu's block may be.
const REACH: f64 = 32.0;

/// The state of the menu type `menu` as it opens with `data`: its block or
/// entity is the one `data` starts with, as most mods' does, or else the one
/// last used.
pub fn opened(game: &GameState, menu: &str, data: &[u8]) -> State {
    let mut state = State::default();
    state.list = stock::of_menu(menu);
    // A plain screen has its slots where the player would stand.
    let recorded = crate::ui::recorded_screen::of_menu(menu).is_some();
    state.player = crate::compat::player_in_menu(menu).filter(|_| recorded);
    let first = Reader::new(data).block_pos().ok();
    let named = first.map(|(x, y, z)| BlockPos::new(x, y, z)).filter(|at| {
        let near = at.center().distance(*game.player.position) < REACH;
        near && !(game.chunk_store.get_block_state(at.x, at.y, at.z)).is_air()
    });
    match game.interaction.last_used {
        _ if named.is_some() => state.block = named,
        Some(HitResult::Block(hit)) => state.block = Some(hit.block_pos),
        Some(HitResult::Entity(hit)) => state.entity = Some(hit.entity_id),
        None => {}
    }
    state
}

/// Has the open recorded screen look as the world and its menu say.
pub fn follow(game: &mut GameState, selected: u8) {
    let Some(OpenContainer {
        screen: ContainerScreen::Recorded(screen),
        recorded: state,
        slots,
        data,
        ..
    }) = &mut game.open_container
    else {
        return;
    };
    let (follows, held) = screen.follows();
    if !follows {
        return;
    }
    let mut place = Place {
        held: held.then(|| held_tag(&game.player, selected)).flatten(),
        ..Place::default()
    };
    if let Some(at) = state.block {
        let block = game.chunk_store.get_block_state(at.x, at.y, at.z);
        let block = game.block_registry.block_state_data(block);
        place.properties = block.properties().entries().collect();
        let entity = game.chunk_store.block_entities.get(&at);
        place.tag = entity.map(|entity| &entity.nbt);
    }
    state.follow(screen, &place, data, slots);
}

fn held_tag(player: &crate::player::LocalPlayer, selected: u8) -> Option<NbtCompound> {
    let stack = player.inventory.held_stack(selected)?;
    stack.component::<CustomData>()?.nbt.compound()
}

/// Sends what was pressed; whether the screen closes.
pub fn send(state: &mut State, sender: &PacketSender, audio: &AudioEngine) -> bool {
    for packet in state.outbox.drain(..) {
        sender.send(packet);
    }
    if std::mem::take(&mut state.pressed) {
        audio.play_ui_sound("ui.button.click", 1.0, 1.0);
    }
    std::mem::take(&mut state.closing)
}
