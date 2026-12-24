//! Activates a pack, which lasts for the process, so this has its own.

use pomme_item::ItemStackData;
use pomme_item::components::ItemModel;
use pomme_item::defaults::{self, ItemKindExt};
use pomme_modpack::Pack;
use pomme_registry::Identifier;
use pomme_registry::builtin::{DataComponentKind, ItemKind};

#[test]
fn a_modded_item_has_defaults_of_its_own_name() {
    assert!(pomme_modpack::activate(Pack::for_tests(&[
        ("item", &["mod:gear", "mod:press"]),
        ("block", &["mod:press"]),
    ])));
    let gear: ItemKind = "mod:gear".parse().unwrap();
    assert_eq!(gear.max_stack_size(), 64);
    for (name, key) in [
        ("mod:gear", "item.mod.gear"),
        ("mod:press", "block.mod.press"),
    ] {
        let stack = ItemStackData::new(name.parse().unwrap(), 1);
        let model = stack.component::<ItemModel>().unwrap();
        assert_eq!(model.id, Identifier::new(name));
        let shown = defaults::get(stack.kind, DataComponentKind::ItemName).unwrap();
        assert!(shown.windows(key.len()).any(|at| at == key.as_bytes()));
    }
}
