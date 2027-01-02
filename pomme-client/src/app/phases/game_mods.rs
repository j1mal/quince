//! What the game phase has for the pack's mods, kept out of `in_game.rs`.

use super::Gfx;
use super::in_game::{ContainerScreen, GameState, block_state_data_at};
use crate::app::input::Action;
use crate::net::sender::PacketSender;
use crate::pack_features::Feature;
use crate::renderer::pipelines::mod_sky;

impl GameState {
    /// The steered mount when it is a mod's.
    pub fn steered_modded(&self) -> Option<i32> {
        self.controlled_vehicle_id.filter(|&id| {
            let mount = self.non_living_store.get(id).and_then(|e| e.mount.as_ref());
            mount.is_some_and(crate::entity::modded_mount::ModdedMount::is_saddled)
        })
    }

    /// The quest book or recipe viewer is the top screen.
    pub fn mod_screen_on_top(&self) -> bool {
        self.mod_screens.is_open()
            && self.server_dialog.is_none()
            && self.pack_prompt.is_none()
            && !self.chat.has_pending_modal_prompt()
    }

    /// The open crafting grid's inventory slots and its width.
    pub(super) fn crafting_bench(&self) -> Option<(std::ops::Range<usize>, usize)> {
        match &self.open_container {
            Some(open) if open.screen == ContainerScreen::CraftingTable => Some((10..46, 3)),
            None if self.inventory_open => Some((9..45, 2)),
            _ => None,
        }
    }

    pub(super) fn bench(&self) -> Option<crate::player::recipe_fill::Bench<'_>> {
        let (inventory, columns) = self.crafting_bench()?;
        Some(crate::player::recipe_fill::Bench {
            slots: self.menu_slots(),
            inventory,
            columns,
        })
    }

    /// Opens the quest book, on a server that has one.
    pub fn open_quests(&mut self, packet_tx: &PacketSender) {
        if pomme_modpack::active().is_some() && !self.quests.sections().is_empty() {
            packet_tx.send(crate::net::waybound::request("en_us"));
            self.mod_screens.quests_open = true;
        }
    }

    /// Opens the advancements, in a pack whose window for them is known.
    pub fn open_advancements(&mut self) {
        self.mod_screens.advancements.open |= Feature::BetterAdvancements.is_on();
    }

    /// Opens the world map or the waypoints, in a pack that has them.
    pub fn open_map(&mut self, action: Action) {
        let map = &mut self.mod_screens.map;
        let wanted = match action {
            Action::NewWaypoint | Action::Waypoints => Feature::Minimap,
            _ => Feature::WorldMap,
        };
        match action {
            _ if !wanted.is_on() => {}
            Action::NewWaypoint => map.open_new(*self.player.position),
            Action::Waypoints => map.open_list(),
            _ => map.open_world(),
        }
    }

    /// A menu without a recording, or with several, gets its screen when its
    /// slots are known.
    pub fn lay_out_plain_menu(&mut self, slots: usize) {
        if let Some(open) = &mut self.open_container
            && let ContainerScreen::Recorded(screen) = &mut open.screen
            && let Some(sized) = screen.sized_for(slots)
        {
            *screen = sized;
            open.slots.resize(slots, pomme_item::ItemStack::Empty);
        }
    }
}

/// The picture of the block the player's head is in, if that is what they
/// see.
pub(super) fn block_over_view(
    game: &GameState,
    gfx: &Gfx,
) -> Option<crate::renderer::chunk::atlas::AtlasRegion> {
    if !gfx.renderer.is_first_person()
        || crate::player::is_spectator(game.player.game_mode)
        || game.player.is_sleeping()
    {
        return None;
    }
    let width = crate::player::PLAYER_HALF_WIDTH * 2.0;
    let pos = super::in_wall::block_over_view(*game.player.eye_pos(), width, |pos| {
        block_state_data_at(game, pos)
    })?;
    let state = game.chunk_store.get_block_state(pos.x, pos.y, pos.z);
    let registry = game.block_registry.render_view();
    game.particle_store.block_picture(state, registry)
}

/// Whether `sky`'s dimension has thick fog where the player is.
pub(super) fn thick_fog(game: &GameState, sky: &mod_sky::ModSky) -> bool {
    if sky.thick_fog.is_empty() {
        return false;
    }
    let at = game.player.position;
    let block = at.floor().as_ivec3();
    let biome = game.chunk_store.biome_id(block.x, block.y, block.z);
    crate::net::connection::biome_registry(&game.registries)
        .and_then(|registry| registry.map.get_index(biome as usize))
        .and_then(|(name, _)| sky.thick_fog.get(&name.to_string()))
        .is_some_and(|below| below.is_none_or(|height| at.y <= height))
}
