//! Immersive Lanterns: a lantern in one of Curios' slots hangs at a player's
//! hip and lights its way, and so does one in the local player's hotbar.

use pomme_block::BlockState;
use pomme_item::ItemStack;

use super::in_game::GameState;
use crate::pack_features::in_pack;
use crate::player::inventory::item_resource_name;
use crate::world::block::BlockStateTable;

/// The lantern that `entity` carries, whether it shows or not.
// TODO: the mod's settings ("Hotbar Lanterns" is on by default).
pub(super) fn carried(game: &GameState, entity: i32) -> Option<BlockState> {
    if !in_pack("immersivelanterns") {
        return None;
    }
    let table = game.block_registry.block_state_table();
    let worn = game
        .curios
        .worn(entity)
        .find_map(|name| lantern(table, name));
    worn.or_else(|| {
        let hotbar =
            (entity == game.player.entity_id).then(|| game.player.inventory.hotbar_slots());
        hotbar?
            .iter()
            .filter_map(ItemStack::as_present)
            .find_map(|stack| lantern(table, &item_resource_name(stack.kind)))
    })
}

/// The block `name` if it is a `LanternBlock`, as far as its looks tell.
fn lantern(table: BlockStateTable, name: &str) -> Option<BlockState> {
    let (_, path) = name.split_once(':').unwrap_or(("minecraft", name));
    let state = path
        .contains("lantern")
        .then(|| table.default_state_of(name))??;
    let properties = table.block_state_data(state).properties();
    ["hanging", "waterlogged"]
        .iter()
        .all(|key| properties.get(key).is_some())
        .then_some(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lanterns_that_hang_count() {
        let table = BlockStateTable::native();
        let light = |name| {
            let state = lantern(table, name)?;
            Some(table.block_state_data(state).light_props().emission)
        };
        assert_eq!(light("lantern"), Some(15));
        assert_eq!(light("soul_lantern"), Some(10));
        for other in ["sea_lantern", "jack_o_lantern", "torch"] {
            assert_eq!(light(other), None, "{other}");
        }
    }
}
