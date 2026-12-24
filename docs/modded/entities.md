# Modded signs and entities

## Signs

`world/modded_signs.rs` recognises a mod's sign by its block name, as vanilla
names its own: `mod:<wood>_sign`, `_wall_sign`, `_hanging_sign` and
`_wall_hanging_sign`. The textures follow from the wood:

- `mod:textures/entity/signs/<wood>.png` and `.../signs/hanging/<wood>.png`
- `mod:textures/gui/hanging_signs/<wood>.png` for the hanging sign's editor

The block entity is then treated as vanilla's sign or hanging sign, whatever
type the mod registers. A sign that doesn't follow the names isn't drawn.

A sign's lines are JSON strings in the NBT of versions before protocol 770.
That cutoff is from memory, not checked against a reference.

## Entities

`EntityKind` is closed, so a modded entity is drawn and behaves as a vanilla
kind with its own size and texture. The `entities` section of
`modded/compat/<mod>.json` declares it, by entity type:

| Key | |
|---|---|
| `like` | the vanilla entity type it behaves as |
| `size` | width and height |
| `texture` | path in the mod's assets; `{}` stands for the variant |
| `variants` | optional: the variants, in the order of the mod's ids |
| `variant_index` | optional: the entity data index holding the variant's id |

An undeclared entity stays an invisible `interaction`.

- `entity/modded.rs` holds the table; `LivingEntity::look` is an entity's own
  `Look` (size and texture variant).
- The translation moves the entity data at `variant_index` to
  `VARIANT_INDEX`, out of the way of the vanilla kind's own entries, and closes
  the gap. Vanilla boats before 1.21.2 go the same way: one entity type, the
  wood in entry 11.
- Modded textures are numbered from the end of a pool
  (`renderer/texture_pool.rs`), because the vanilla part varies in length.

## Limits

- Only the adult texture is replaced: babies and overlays keep vanilla's, and
  so do kinds outside the living entity store.
- A player sits 0.0375 higher in a boat than on 1.20.1 (26.3's rule).

`modded/client-tests/signs.toml` and `boats.toml` check both on a live server.
