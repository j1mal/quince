//! Holding a mod's item in use, as the pack export says it is held.

use pomme_item::ItemStackData;
use pomme_item::components::ItemUseAnimation;
use pomme_item::modded::held_use;

use super::{ActiveUse, InteractionHand, InteractionState, UseResult};

/// Runs what one of our keys does, if that is what the mod's item does. The
/// arm swings, as for `InteractionResultHolder.sidedSuccess`.
pub(super) fn run_key(state: &mut InteractionState, stack: &ItemStackData) -> Option<UseResult> {
    state.item_key = Some(crate::compat::item_key(stack.kind)?);
    Some(UseResult::Success { swing: true })
}

/// Starts holding `stack` in use, if it is a mod's that is held. What else the
/// mod asks of its user before it starts isn't known: only a bow's ammo.
pub(super) fn hold(
    state: &mut InteractionState,
    hand: InteractionHand,
    stack: &ItemStackData,
    has_ammo: bool,
) -> Option<UseResult> {
    // Crossbows are held like the game's own.
    let held = held_use(stack.kind).filter(|held| held.animation != ItemUseAnimation::Crossbow)?;
    if held.needs_ammo && !has_ammo {
        return Some(UseResult::Fail);
    }
    state.using_item = Some(ActiveUse::new(hand, stack, held.animation, held.ticks));
    Some(UseResult::Success { swing: false })
}
