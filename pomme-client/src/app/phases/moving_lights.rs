//! Which entities give light where they are, and how much, as the dynamic
//! lights mod of Better MC (Sodium Dynamic Lights) has it with that pack's
//! settings. Other packs with the mod get the same.

use pomme_item::ItemStack;
use pomme_registry::builtin::EntityKind;

use super::in_game::GameState;
use crate::compat::{ItemGives, item_light};
use crate::entity::dimensions::EntityDimensions;
use crate::entity::light::is_on_fire;
use crate::entity::non_living::NonLivingEntity;
use crate::entity::{LivingEntity, is_boat};
use crate::pack_features::Feature;
use crate::player::inventory::item_resource_name;
use crate::renderer::moving_lights::MovingLight;
use crate::world::block::BlockStateTable;

/// Every light this frame; none without the mod. `player_eye` is the local
/// player's.
pub fn find(
    game: &GameState,
    selected_slot: u8,
    player_eye: glam::DVec3,
    partial: f32,
) -> Vec<MovingLight> {
    if !Feature::MovingLights.is_on() {
        return Vec::new();
    }
    let finder = Finder {
        game,
        table: game.block_registry.block_state_table(),
    };
    let player = (player_eye, finder.player(selected_slot, player_eye));
    let living = game.entity_store.living.iter().map(|(&id, e)| {
        let eye = *e.eye_position(partial);
        (eye, finder.living(id, e, eye))
    });
    let things = game.non_living_store.entities().map(|(_, e)| {
        let eye = *e.eye_at(e.lerped_position(partial));
        (eye, finder.thing(e, eye))
    });
    let item_eye = f64::from(EntityDimensions::eye_height(EntityKind::Item));
    let items = game.item_entity_store.items().map(|(_, e)| {
        let at = e.prev_position.lerp(e.position, f64::from(partial));
        let eye = *at + glam::DVec3::Y * item_eye;
        (eye, finder.item(&e.item_name, eye))
    });
    std::iter::once(player)
        .chain(living)
        .chain(things)
        .chain(items)
        .filter(|&(_, level)| level > 0)
        .map(|(at, level)| MovingLight { at, level })
        .collect()
}

struct Finder<'a> {
    game: &'a GameState,
    table: BlockStateTable,
}

impl Finder<'_> {
    fn block(&self, name: &str) -> u8 {
        self.table.default_state_of(name).map_or(0, |state| {
            self.table.block_state_data(state).light_props().emission
        })
    }

    /// An item where the eye of what holds it is at `eye`.
    // TODO: a block item's own `BlockStateTag`.
    fn item(&self, name: &str, eye: glam::DVec3) -> u8 {
        let Some(light) = item_light(name) else {
            return self.block(name);
        };
        let level = match &light.gives {
            ItemGives::Light(level) => *level,
            ItemGives::AsBlock(block) => self.block(block),
        };
        // TODO: lava puts them out too.
        let out = level > 0
            && light.dry_only
            && crate::player::eye_in_water(&self.game.chunk_store, self.table, eye);
        if out { 0 } else { level }
    }

    fn stacks<'s>(&self, stacks: impl Iterator<Item = &'s ItemStack>, eye: glam::DVec3) -> u8 {
        stacks
            .filter_map(ItemStack::as_present)
            .map(|stack| self.item(&item_resource_name(stack.kind), eye))
            .max()
            .unwrap_or(0)
    }

    fn player(&self, selected_slot: u8, eye: glam::DVec3) -> u8 {
        let player = &self.game.player;
        if crate::player::is_spectator(player.game_mode) {
            return 0;
        }
        if player.on_fire || player.glowing {
            return 15;
        }
        let inventory = &player.inventory;
        let held = inventory.hotbar_slots().get(usize::from(selected_slot));
        let worn = inventory.armor_slots().iter();
        self.stacks(worn.chain(held).chain([inventory.offhand()]), eye)
            .max(self.belt(player.entity_id))
    }

    /// The lantern on a player's belt.
    fn belt(&self, entity: i32) -> u8 {
        super::belt_lantern::carried(self.game, entity).map_or(0, |state| {
            self.table.block_state_data(state).light_props().emission
        })
    }

    fn living(&self, id: i32, e: &LivingEntity, eye: glam::DVec3) -> u8 {
        if self.game.tab_list.is_spectator(e) {
            return 0;
        }
        let fire = is_on_fire(e.entity_type, e.on_fire_flag());
        // Boats aren't living to the game, which only asks those about a glow.
        if fire || e.is_glowing && !is_boat(e.entity_type) {
            return 15;
        }
        let own = if e.look.is_none() { self.own(e) } else { 0 };
        let belt = if e.entity_type == EntityKind::Player {
            self.belt(id)
        } else {
            0
        };
        own.max(belt).max(self.stacks(e.equipment.values(), eye))
    }

    /// What a vanilla kind gives by itself.
    // TODO: a blaze gives none under water.
    fn own(&self, e: &LivingEntity) -> u8 {
        match e.entity_type {
            EntityKind::Blaze => 10,
            EntityKind::Enderman => e
                .carried_block
                .and_then(|id| self.table.try_state(id))
                .map_or(0, |state| {
                    self.table.block_state_data(state).light_props().emission
                }),
            EntityKind::MagmaCube if e.squish > 0.6 => 11,
            EntityKind::MagmaCube => 8,
            EntityKind::GlowSquid => {
                let lit = 1.0 - e.dark_ticks as f32 / 10.0;
                (lit.clamp(0.0, 1.0) * 12.0) as u8
            }
            _ => 0,
        }
    }

    fn thing(&self, e: &NonLivingEntity, eye: glam::DVec3) -> u8 {
        use EntityKind::*;
        let living = e.recording.is_some_and(|recording| recording.living);
        if e.is_on_fire() || living && e.is_glowing() {
            return 15;
        }
        let shown = || {
            let stack = e.item.as_ref()?;
            Some(self.item(&item_resource_name(stack.kind), eye))
        };
        match e.kind {
            _ if e.recording.is_some() => 0,
            // `AbstractHurtingProjectile`, whatever it is.
            Fireball | SmallFireball | DragonFireball | WitherSkull | WindCharge
            | BreezeWindCharge => 14,
            Tnt => 10,
            SpectralArrow => 8,
            GlowItemFrame => shown().unwrap_or(0).max(14),
            ItemFrame => shown().unwrap_or(0),
            kind if crate::entity::minecart::is_minecart(kind) => e
                .minecart
                .display_state(kind, self.table)
                .map_or(0, |state| {
                    self.table.block_state_data(state).light_props().emission
                }),
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A carried block gives what its default state does, not its brightest.
    #[test]
    fn blocks_that_start_unlit_give_no_light() {
        let table = BlockStateTable::native();
        for (name, level) in [
            ("torch", 14),
            ("campfire", 15),
            ("redstone_torch", 7),
            ("glowstone", 15),
            ("redstone_lamp", 0),
            ("candle", 0),
            ("furnace", 0),
            ("stone", 0),
        ] {
            let state = table.default_state_of(name).unwrap();
            let light = table.block_state_data(state).light_props().emission;
            assert_eq!(light, level, "{name}");
        }
    }
}
