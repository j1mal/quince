//! The game's own items that are held in use, besides food, shields and bows:
//! crossbows, tridents, spyglasses and goat horns.

use glam::DVec3;
use pomme_item::ItemStackData;
use pomme_item::components::{Damage, ItemUseAnimation, MaxDamage};
use pomme_item::modded::is_crossbow;
use pomme_registry::builtin::ItemKind;

use super::{
    ActiveUse, HELD_USE_DURATION, HandItem, InteractionHand, InteractionState, UseResult,
    is_charged_crossbow,
};
use crate::audio::{AudioEngine, CATEGORY_PLAYERS, SoundRef};
use crate::entity::components::Position;

/// `CrossbowItem.getUseDuration` goes on this long once it is loaded.
pub const CROSSBOW_EXTRA: i32 = 3;
/// `SpyglassItem.getUseDuration`.
const SPYGLASS_TICKS: i32 = 1200;
/// Every horn's `useDuration`, and its `range` as a volume.
const HORN_TICKS: i32 = 140;
const HORN_VOLUME: f32 = 16.0;
/// The horns' instruments, by the number of their sound.
const HORNS: [&str; 8] = [
    "ponder", "sing", "seek", "feel", "admire", "call", "yearn", "dream",
];

/// What a stack's enchantments and the weather make of holding it in use.
#[derive(Debug, Clone, Copy, Default)]
pub struct Enchanted {
    pub quick_charge: i32,
    /// A riptide trident out of water and rain, which can't be drawn.
    pub dry_riptide: bool,
}

/// Starts holding `stack` in use, if it is one of these.
pub(super) fn hold(
    state: &mut InteractionState,
    hand: InteractionHand,
    stack: &ItemStackData,
    held: &HandItem,
    creative: bool,
    audio: &AudioEngine,
    at: DVec3,
) -> Option<UseResult> {
    // A mod's crossbow is loaded like the game's own.
    let kind = if is_crossbow(stack.kind) {
        ItemKind::Crossbow
    } else {
        stack.kind
    };
    let (animation, ticks) = match kind {
        // Loaded, it shoots.
        ItemKind::Crossbow if is_charged_crossbow(stack) => {
            return Some(UseResult::Success { swing: false });
        }
        ItemKind::Crossbow if creative || held.projectile => (
            ItemUseAnimation::Crossbow,
            charge_ticks(held.enchanted.quick_charge) + CROSSBOW_EXTRA,
        ),
        ItemKind::Trident if !held.enchanted.dry_riptide && !nearly_broken(stack) => {
            (ItemUseAnimation::Trident, HELD_USE_DURATION)
        }
        ItemKind::Crossbow | ItemKind::Trident => return Some(UseResult::Fail),
        ItemKind::Spyglass => {
            play(audio, "item.spyglass.use", at, 1.0);
            (ItemUseAnimation::Spyglass, SPYGLASS_TICKS)
        }
        ItemKind::GoatHorn => {
            // TODO: the instrument of newer servers, which is a component of
            // its own, and those of data packs.
            if let Some(horn) = horn(stack) {
                let sound = format!("item.goat_horn.sound.{horn}");
                play(audio, &sound, at, HORN_VOLUME);
            }
            (ItemUseAnimation::TootHorn, HORN_TICKS)
        }
        // `LocalPlayer.openItemGui`; without a pack there is no such screen.
        ItemKind::WritableBook if pomme_modpack::active().is_some() => {
            state.writing = Some(hand);
            return Some(UseResult::Success { swing: true });
        }
        _ => return None,
    };
    state.using_item = Some(ActiveUse::new(hand, stack, animation, ticks));
    Some(UseResult::Success { swing: false })
}

/// The sound of letting go of `kind`.
pub(super) fn released(kind: ItemKind, audio: &AudioEngine, at: DVec3) {
    if kind == ItemKind::Spyglass {
        play(audio, "item.spyglass.stop_using", at, 1.0);
    }
}

/// `CrossbowItem.getChargeDuration`.
fn charge_ticks(quick_charge: i32) -> i32 {
    25 - 5 * quick_charge.clamp(0, 5)
}

/// How far a crossbow is pulled, `elapsed` into a use of `duration` ticks.
pub fn crossbow_pull(elapsed: f32, duration: i32) -> f32 {
    (elapsed / (duration - CROSSBOW_EXTRA).max(1) as f32).clamp(0.0, 1.0)
}

/// A trident's last use isn't thrown away.
fn nearly_broken(stack: &ItemStackData) -> bool {
    let max = stack.component::<MaxDamage>().map_or(0, |max| max.amount);
    let damage = stack
        .component::<Damage>()
        .map_or(0, |damage| damage.amount);
    max > 0 && damage >= max - 1
}

fn horn(stack: &ItemStackData) -> Option<usize> {
    let tag = crate::ui::tag_tooltips::tag_of(stack)?;
    let name = tag["instrument"].as_str()?;
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let name = name.strip_suffix("_goat_horn")?;
    HORNS.iter().position(|horn| *horn == name)
}

pub fn play(audio: &AudioEngine, event: &str, at: DVec3, volume: f32) {
    audio.play_world_sound(
        &SoundRef::event(event),
        CATEGORY_PLAYERS,
        Position::new(at.x, at.y, at.z),
        volume,
        1.0,
        fastrand::u64(..),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_charge_loads_faster() {
        assert_eq!(
            (charge_ticks(0), charge_ticks(3), charge_ticks(9)),
            (25, 10, 0)
        );
        assert_eq!(crossbow_pull(5.0, 13), 0.5);
        assert_eq!(crossbow_pull(40.0, 3), 1.0);
    }
}
