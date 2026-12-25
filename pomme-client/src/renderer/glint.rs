//! The shimmer on enchanted items (vanilla `RenderTypes.glint`): the glint
//! texture sliding over the item, squared and added to it.
//!
//! Whether a stack shines travels as a last entry of its tint palette, so
//! that every place drawing one passes it on as it is.

use std::sync::LazyLock;
use std::time::Instant;

use pomme_item::ItemStackData;
use pomme_item::components::{EnchantmentGlintOverride, Enchantments};

use crate::resources::ResourceId;
use crate::resources::managers::ResourceManager;
use crate::ui::pack_tooltips;

/// No tint: those that matter are opaque.
const MARK: u32 = 0x0047_4C54;
/// `ItemInstance::outline_color`'s bit for item_glint.glsl.
pub const FLAG: u32 = 1 << 24;
/// What [`offset`] adds to a palette.
pub const OFFSET_WORDS: usize = 2;
/// Vanilla's glint speed setting, times the 8 `setupGlintTexturing` adds.
const SPEED: f64 = 0.5 * 8.0;

/// `ItemStack.hasFoil`.
pub fn shines(stack: &ItemStackData) -> bool {
    match stack.component::<EnchantmentGlintOverride>() {
        Some(shown) => shown.glint,
        None => {
            stack
                .component::<Enchantments>()
                .is_some_and(|enchantments| !enchantments.is_empty())
                || pack_tooltips::shines(stack.kind)
                || crate::ui::tag_tooltips::shines(stack)
        }
    }
}

/// `tints` with the mark if `stack` shines.
pub fn mark(mut tints: Vec<u32>, stack: Option<&ItemStackData>) -> Vec<u32> {
    if stack.is_some_and(shines) {
        tints.push(MARK);
    }
    tints
}

pub fn is_marked(tints: &[u32]) -> bool {
    tints.last() == Some(&MARK)
}

/// The tints without the mark, and whether it was there.
pub fn split(tints: &[u32]) -> (&[u32], bool) {
    match tints.split_last() {
        Some((&MARK, tints)) => (tints, true),
        _ => (tints, false),
    }
}

/// `TextureTransform.setupGlintTexturing`'s offset now, as the bits of two
/// floats.
pub fn offset() -> [u32; OFFSET_WORDS] {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    let millis = START.elapsed().as_secs_f64() * 1000.0 * SPEED;
    let part = |period: f64| (millis % period / period) as f32;
    [(-part(110_000.0)).to_bits(), part(30_000.0).to_bits()]
}

/// [`offset`] as the tint armor_glint.glsl reads it from.
pub fn offset_tint() -> [f32; 4] {
    let [x, y] = offset().map(f32::from_bits);
    [x, y, 0.0, 1.0]
}

/// The glint texture's pixels, or a black one that adds nothing.
pub fn load(resources: &dyn ResourceManager) -> (Vec<u8>, u32, u32) {
    load_named(resources, "item")
}

/// The same for the glint over worn armour.
pub fn load_armor(resources: &dyn ResourceManager) -> (Vec<u8>, u32, u32) {
    load_named(resources, "armor")
}

fn load_named(resources: &dyn ResourceManager, kind: &str) -> (Vec<u8>, u32, u32) {
    let path = format!("textures/misc/enchanted_glint_{kind}.png");
    ResourceId::from_parts("minecraft", &path)
        .ok()
        .and_then(|id| super::util::load_asset_png(resources, &id))
        .unwrap_or_else(|| (vec![0; 4], 1, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enchanted_stacks_carry_the_mark() {
        use pomme_registry::builtin::ItemKind;

        let plain = ItemStackData::new(ItemKind::IronSword, 1);
        assert_eq!(mark(vec![1], Some(&plain)), [1]);
        assert_eq!(mark(vec![1], None), [1]);
        let shown = plain.with(&EnchantmentGlintOverride { glint: true });
        let marked = mark(vec![1], Some(&shown));
        assert!(is_marked(&marked));
        assert_eq!(split(&marked), (&[1][..], true));
        assert_eq!(split(&[1]), (&[1][..], false));
        // A book of enchantments shines by default.
        let book = ItemStackData::new(ItemKind::EnchantedBook, 1);
        assert!(is_marked(&mark(Vec::new(), Some(&book))));
    }
}
