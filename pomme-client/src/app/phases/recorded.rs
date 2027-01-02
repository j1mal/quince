//! What a recorded screen has to do with the world around it: the block or
//! entity its menu belongs to, and what its buttons send.

use pomme_item::ItemStack;
use pomme_item::components::CustomData;
use pomme_protocol::codec::Reader;
use pomme_protocol::serverbound::GamePacket;
use simdnbt::owned::{NbtCompound, NbtTag};

use crate::app::phases::in_game::{ContainerScreen, GameState, OpenContainer};
use crate::audio::AudioEngine;
use crate::net::sender::PacketSender;
use crate::player::interaction::HitResult;
use crate::position::BlockPos;
use crate::renderer::pipelines::menu_overlay::{MenuElement, TooltipLine};
use crate::ui::common::SLOT_STRIDE;
use crate::ui::container::{ContainerInput, Panel, panel_at};
use crate::ui::recipe_book::RecipeBookScreenSpec;
use crate::ui::recorded_screen::links::{self, Leads, State as Links};
use crate::ui::recorded_screen::{
    Below, ChoiceTools, Fact, OfferList, Place, RecordedScreen, SlotEyes, State, Station,
    UpgradePanel, sorting, stock,
};

/// How far from the player a menu's block may be.
const REACH: f64 = 32.0;

/// The state of the menu type `menu` as it opens with `data`: its block or
/// entity is the one `data` starts with, as most mods' does, or else the one
/// last used.
pub fn opened(game: &GameState, menu: &str, data: &[u8]) -> State {
    let mut state = State::default();
    let yaw = game.player.look_dir.y_rot_deg();
    state.facing = ((yaw + 45.0).rem_euclid(360.0) / 90.0) as usize % 4;
    state.list = stock::of_menu(menu);
    state.tools = ChoiceTools::of_menu(menu);
    state.eyes = SlotEyes::of_menu(menu);
    state.upgrades = UpgradePanel::of_menu(menu, data);
    state.links = Links::of_screen(menu);
    state.station = Station::of_menu(menu);
    // A plain screen has its slots where the player would stand.
    let recorded = crate::ui::recorded_screen::of_menu(menu).is_some();
    state.player = crate::compat::player_in_menu(menu).filter(|_| recorded);
    state.book = crate::compat::menu_book(menu).filter(|_| recorded);
    state.offers = OfferList::of_menu(menu).filter(|_| recorded).into();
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
    state.choices.block = state.block.map(|at| {
        let block = game.chunk_store.get_block_state(at.x, at.y, at.z);
        game.block_registry.block_state_data(block).id().to_owned()
    });
    state
}

/// Closes the recipe book as a screen opens that wants it closed.
pub fn close_book(game: &mut GameState, sender: &PacketSender) {
    let container = game.open_container.as_mut();
    let book = container.and_then(|container| container.recorded.book.as_mut());
    if book.is_some_and(|book| std::mem::take(&mut book.closed)) {
        game.recipe_book_ui.close(&mut game.recipe_book, sender);
    }
}

/// The recipe book beside the open screen, if it has one, and the menu's
/// slots for it.
pub fn recipe_book(
    container: &OpenContainer,
    screen: &RecordedScreen,
    game_mode: u8,
) -> Option<(RecipeBookScreenSpec, Vec<ItemStack>)> {
    let book = container.recorded.book?;
    if book.survival && crate::player::is_creative(game_mode) {
        return None;
    }
    let [toggle_x, toggle_y] = book.button;
    let mut spec = RecipeBookScreenSpec::player(container.id);
    (spec.toggle_x, spec.toggle_y) = (toggle_x, toggle_y);
    spec.panel_w = container.recorded.shown(screen).width();
    spec.grid_x = screen.slot_x(1)?;
    spec.alone = book.alone;
    Some((spec, container.slots.clone()))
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
    let (curios, player) = (&game.curios, game.player.entity_id);
    state.eyes.follow(|kinds| curios.slots(player, kinds));
    let (follows, held) = screen.follows();
    if !follows && state.list.is_none() {
        return;
    }
    let held = held || state.list.is_some_and(|(_, layout)| layout.held);
    for (fact, value) in state.stock.changed.drain(..) {
        if let Some(at) = state.block
            && let Some(entity) = game.chunk_store.block_entities.get_mut(&at)
        {
            keep(&mut entity.nbt, &fact, value);
        }
    }
    let mut place = Place {
        held: held.then(|| held_tag(&game.player, selected)).flatten(),
        slots,
        tags: Some(game.block_registry.tags()),
        ..Place::default()
    };
    if let Some(at) = state.block {
        let block = game.chunk_store.get_block_state(at.x, at.y, at.z);
        let block = game.block_registry.block_state_data(block);
        place.properties = block.properties().entries().collect();
        let below = [1, 2].map(|down| {
            let state = game.chunk_store.get_block_state(at.x, at.y - down, at.z);
            let block = game.block_registry.block_state_data(state);
            let lit = block.properties().get("lit");
            Below {
                name: block.id(),
                lit: lit.map(|lit| lit == "true"),
            }
        });
        place.below = below.into();
        let entity = game.chunk_store.block_entities.get(&at);
        place.tag = entity.map(|entity| &entity.nbt);
    }
    if let Some((kind, layout)) = state.list {
        let value = |fact: &str| Fact::parse(fact).map(|fact| place.value(&fact, data, false));
        let value = |fact: &str| value(fact).unwrap_or_default();
        state.stock.hear_settings(kind, layout.held, value);
    }
    if follows {
        state.follow(screen, &place, data, slots);
    }
}

/// Has the block entity's own tag say what the player just set.
fn keep(tag: &mut NbtCompound, fact: &str, value: i32) {
    let Some(name) = fact.strip_prefix("tag.") else {
        return;
    };
    match tag.get_mut(name) {
        Some(NbtTag::Byte(old)) => *old = value as i8,
        Some(NbtTag::Int(old)) => *old = value,
        _ => {}
    }
}

fn held_tag(player: &crate::player::LocalPlayer, selected: u8) -> Option<NbtCompound> {
    let stack = player.inventory.held_stack(selected)?;
    stack.component::<CustomData>()?.nbt.compound()
}

/// The mods' buttons on the player's own inventory, whose window is `panel`.
/// They go in `elements`, and take their presses out of `input`.
#[allow(clippy::too_many_arguments)]
pub fn inventory_buttons(
    game: &mut GameState,
    elements: &mut Vec<MenuElement>,
    panel: &Panel,
    cursor: (f32, f32),
    input: &mut ContainerInput,
    user: (uuid::Uuid, &str),
    sender: &PacketSender,
    audio: &AudioEngine,
) -> Option<Vec<TooltipLine>> {
    let menu = sorting::Menu {
        id: 0,
        slots: game.player.inventory.slots(),
        chest: sorting::Chest::Other,
        main: (crate::player::inventory::MAIN_START, 84.0),
    };
    let packets = sorting::buttons(elements, panel, cursor, input, &menu);
    press_sort(packets, sender, audio);
    let state = &mut game.mod_screens.inventory_buttons;
    let carried = &game.cursor_item;
    let pointed = links::on_inventory(state, elements, panel, cursor, input, user, carried);
    if let Some((leads, packets)) = pointed.pressed {
        for packet in packets {
            sender.send(packet);
        }
        audio.play_ui_sound("ui.button.click", 1.0, 1.0);
        if leads == Leads::Quests {
            game.open_quests(sender);
        }
    }
    pointed.tooltip.filter(|_| game.cursor_item.is_empty())
}

/// The mods' buttons beside the game's own menus, as [`inventory_buttons`].
/// A recipe book moves the window by `moved`.
pub fn chest_buttons(
    container: &OpenContainer,
    moved: f32,
    (sw, sh, gs): (f32, f32, f32),
    cursor: (f32, f32),
    input: &mut ContainerInput,
    sender: &PacketSender,
    audio: &AudioEngine,
) -> Vec<MenuElement> {
    let mut elements = Vec::new();
    use sorting::Chest::{Hopper, Other, Slots};
    let plain = |own| (Other, own, [176.0, 166.0], 84.0);
    let (chest, own, [width, height], main_y) = match container.screen {
        ContainerScreen::Chest { rows } => {
            let (own, rows_h) = (usize::from(rows) * 9, f32::from(rows) * SLOT_STRIDE);
            (
                Slots(own, 18.0),
                own,
                [176.0, 114.0 + rows_h],
                rows_h + 31.0,
            )
        }
        ContainerScreen::ShulkerBox => (Slots(27, 18.0), 27, [176.0, 167.0], 84.0),
        ContainerScreen::Hopper => (Hopper(5, 20.0), 5, [176.0, 133.0], 51.0),
        ContainerScreen::Merchant => (Other, 3, [276.0, 166.0], 84.0),
        ContainerScreen::CraftingTable => plain(10),
        ContainerScreen::Furnace(_) | ContainerScreen::Anvil => plain(3),
        ContainerScreen::Enchantment | ContainerScreen::Stonecutter => plain(2),
        ContainerScreen::Dispenser => plain(9),
        ContainerScreen::BrewingStand => plain(5),
        ContainerScreen::Smithing => plain(4),
        ContainerScreen::Crafter | ContainerScreen::Recorded(_) | ContainerScreen::Ldlib(_) => {
            return elements;
        }
    };
    let menu = sorting::Menu {
        id: container.id,
        slots: &container.slots,
        chest,
        main: (own, main_y),
    };
    let panel = panel_at(sw, sh, gs, width, height, moved);
    let packets = sorting::buttons(&mut elements, &panel, cursor, input, &menu);
    press_sort(packets, sender, audio);
    elements
}

fn press_sort(packets: Vec<GamePacket>, sender: &PacketSender, audio: &AudioEngine) {
    if packets.is_empty() {
        return;
    }
    for packet in packets {
        sender.send(packet);
    }
    audio.play_ui_sound("ui.button.click", 1.0, 1.0);
}

/// Has the player's own inventory follow the open menu, which the server was
/// told of: it closes that menu itself.
pub fn back_to_inventory(game: &mut GameState) {
    let carried = std::mem::take(&mut game.cursor_item);
    game.close_menu();
    game.cursor_item = carried;
    game.container_was_open = None;
    if crate::player::is_creative(game.player.game_mode) {
        game.open_creative_inventory();
    } else {
        game.inventory_open = true;
    }
}

/// Sends what was pressed; whether the screen closes.
pub fn send(state: &mut State, sender: &PacketSender, audio: &AudioEngine) -> bool {
    for packet in state.outbox.drain(..) {
        sender.send(packet);
    }
    if let Some(sound) = state.station.sound.take() {
        audio.play_ui_sound(sound, 1.0, 1.0);
    }
    if std::mem::take(&mut state.pressed) {
        audio.play_ui_sound("ui.button.click", 1.0, 1.0);
    }
    std::mem::take(&mut state.closing)
}
