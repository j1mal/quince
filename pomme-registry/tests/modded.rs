//! Activates a pack, which lasts for the process, so this has its own.

use pomme_modpack::Pack;
use pomme_registry::builtin::{ItemKind, MenuKind};
use pomme_registry::{Identifier, Registry};

#[test]
fn a_packs_entries_follow_the_builtin_ones() {
    let end = ItemKind::ALL.len() as u32;
    assert_eq!(ItemKind::from_u32(end), None);
    assert_eq!("mod:gear".parse::<ItemKind>(), Err(()));

    let items = ["air", "mod:gear", "stone", "mod:cog"];
    assert!(pomme_modpack::activate(Pack::for_tests(&[(
        "item", &items
    )])));

    let gear = ItemKind::from_u32(end).unwrap();
    assert_eq!((gear.to_str(), gear.to_u32()), ("mod:gear", end));
    assert_eq!(Identifier::from(gear), Identifier::new("mod:gear"));
    assert_eq!("mod:cog".parse().map(|k: ItemKind| k.to_u32()), Ok(end + 1));
    assert_eq!("mod:nut".parse::<ItemKind>(), Err(()));
    assert_eq!("gear".parse::<ItemKind>(), Err(()));
    assert_eq!(ItemKind::from_u32(end + 2), None);
    assert_eq!("stone".parse(), Ok(ItemKind::Stone));
    assert_eq!(MenuKind::from_u32(MenuKind::ALL.len() as u32), None);
}
