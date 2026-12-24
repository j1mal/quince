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

## Recorded mobs and gear

With a client export, a modded mob is drawn from its recording instead ([pack-format.md](pack-format.md)):

- A mob has several *looks*, one per value of a synced field that changed how it was drawn;
  `entity/recorded.rs` picks the one matching the entity's data.
- Mods also add synced values to vanilla mobs. `entity_data.json` says where, and the translation
  drops them so the rest reads as vanilla's.
- Armour and Curios items are recorded on a player and follow its limbs (`entity/worn.rs`,
  `phases/worn.rs`). `net/curios.rs` reads what Curios tells the client of others and ourselves.

Not covered:

- Recorded mobs don't show what they hold or wear, and code-drawn items don't move.
- Looks are capped at 160 a mob, and values the exporter didn't try fall back to the usual look.
- Gear is recorded on the wide player model and drawn so on slim ones. Its size on babies is a guess.
- In first person, modded gear casts no shadow under a shader pack.

## Limits

- Only the adult texture is replaced: babies and overlays keep vanilla's, and
  so do kinds outside the living entity store.
- A player sits 0.0375 higher in a boat than on 1.20.1 (26.3's rule).

`modded/client-tests/signs.toml` and `boats.toml` check both on a live server.

## Talking to them

Some characters open a window that only the mod's client code knows, such as the Aether's Valkyrie
Queen, who doesn't fight before she is asked to. `dialogues` in `modded/compat/<mod>.json` describes
these: the Forge `channel`, the number of the message that `opens` one (its body is the character's
entity id as an int), and the `reply` message (that id and one byte). Each page has a `text` and
`choices`, by translation key: a choice `says` a number to the server or turns to another `page`.
Closing the window says `leave`. An answer that changes its words with what you carry always has the
same words here; the server checks what you carry either way.
