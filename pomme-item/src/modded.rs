//! Default components for the active mod pack's items. The export doesn't
//! carry the mods' own, so each has what a plain item does under its own name
//! and model.
// TODO: export stack sizes and durability; until then a modded tool predicts
// as stacking to 64 and the server corrects the slot.

use std::collections::HashSet;
use std::sync::OnceLock;

use pomme_protocol::wire::write_utf;
use pomme_registry::Registry;
use pomme_registry::builtin::{DataComponentKind, ItemKind};

type Defaults = Vec<(DataComponentKind, Box<[u8]>)>;

/// `item`'s defaults, `item` being past the builtin ones.
pub(crate) fn defaults(item: ItemKind) -> &'static [(DataComponentKind, Box<[u8]>)] {
    static TABLE: OnceLock<Vec<Defaults>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let blocks: HashSet<&str> = pomme_modpack::active()
            .into_iter()
            .flat_map(|pack| pack.registries.modded("block"))
            .collect();
        (ItemKind::ALL.len() as u32..)
            .map_while(ItemKind::from_u32)
            .map(|item| plain(item.to_str(), blocks.contains(item.to_str())))
            .collect()
    });
    table
        .get(item.to_u32() as usize - ItemKind::ALL.len())
        .map_or(&[], Vec::as_slice)
}

/// A stick's defaults as the item `name`, which is one of a block if `block`.
fn plain(name: &str, block: bool) -> Defaults {
    crate::defaults::of(ItemKind::Stick)
        .iter()
        .filter(|(kind, _)| *kind != DataComponentKind::CookingFuel)
        .map(|(kind, value)| {
            let value = match kind {
                DataComponentKind::ItemModel => {
                    let mut value = Vec::new();
                    write_utf(&mut value, name);
                    value.into()
                }
                DataComponentKind::ItemName => translated(&description_id(name, block)),
                _ => value.clone(),
            };
            (*kind, value)
        })
        .collect()
}

/// Vanilla `Util.makeDescriptionId`.
fn description_id(name: &str, block: bool) -> String {
    let prefix = if block { "block" } else { "item" };
    format!("{prefix}.{}", name.replace([':', '/'], "."))
}

/// The network NBT of the component `{translate: key}`.
fn translated(key: &str) -> Box<[u8]> {
    const COMPOUND: u8 = 10;
    const STRING: u8 = 8;
    let mut out = vec![COMPOUND, STRING];
    for text in ["translate", key] {
        out.extend_from_slice(&(text.len() as u16).to_be_bytes());
        out.extend_from_slice(text.as_bytes());
    }
    out.push(0);
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_translated_name_is_written_as_the_games() {
        let stone = crate::defaults::get(ItemKind::Stone, DataComponentKind::ItemName);
        assert_eq!(
            Some(&*translated(&description_id("minecraft:stone", true))),
            stone
        );
    }
}
