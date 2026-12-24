# Modded registry ids

With a pack active, a 1.20.1 session uses the server's registries rather than
vanilla's. Without one nothing here applies.

## Ids

`RegistryTable` gets the change once, when it is built
(`pomme-protocol/src/registries/modded.rs`):

- the 1.20.1 table takes the pack's names, so a vanilla entry is found at
  whatever id the server gave it
- the native table gets the modded items, block entities, menus, entity types
  and sounds past its end, in the pack's order

The remaps match by name, so both directions follow. `ItemKind`,
`BlockEntityKind` and `MenuKind` accept the ids past their end
(`open_registry!` in `pomme-registry`) and name them (`mod:gear`). The pack has
to be activated before anything reads a table.

## Packets

`pomme-client/src/net/translate/modded.rs` holds the rest:

| Sent | Becomes |
| --- | --- |
| Forge's `fml:play` spawn and open-menu messages | `add_entity`, `open_screen` |
| an item's NBT | a `custom_data` component, written back by `set_creative_mode_slot` |
| a modded entity its mod's compat file declares | the vanilla kind it is like ([entities.md](entities.md)) |
| any other modded entity | an `interaction`: invisible, 1x1, hittable |
| a modded block entity | kept under its own kind, with its NBT; only signs are drawn ([entities.md](entities.md)) |
| a modded menu | opened and closed again, as any menu without a screen |
| entity data from a mod's serializer | left out, with the entries after it |
| an unknown attribute, effect | left out |
| a mod's command argument | a single word |

## Not done

- **Modded entity kinds.** `EntityKind` is a closed enum that two files import
  with `use EntityKind::*`, which constants can't be, and the entity stores
  choose by it. The export has no entity sizes either, so the placeholder's box
  is a guess: it can take a click meant for what is behind it.
- **NBT in clicks.** The client hashes the stacks of a `container_click`, so
  1.20.1 gets them without NBT and sends those slots again. Fixing it means
  carrying whole stacks to the translation.
- **NBT meaning.** Names, enchantments and damage are carried, not shown, as on
  any pre-1.20.5 server.
- **Item properties.** The export has no stack sizes or durability; a modded
  item predicts as stacking to 64 until the server corrects it.
- **Arguments with properties.** The network doesn't say how long a mod's are,
  so a command tree with one is dropped, losing completion but not commands.
- **Recipes and advancements** are dropped for every server this old.
