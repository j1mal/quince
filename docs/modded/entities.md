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

- Some mobs are painted in layers whose colour is in their data, so a recording shows them black. `painted` in
  `modded/compat/<mod>.json` lists a type's layers: the `texture`, the data index of its `color`, and for a texture with
  `{}` in its name the index of its `pattern` and how many `patterns` there are.
- Whips and necks are chains of boxes drawn from one entity to another, which no recording can hold. `tethers` in
  `modded/compat/<mod>.json` gives a type's: the data index of the other entity's id (`from`), how the chain grows (`reach`),
  one `link`, the claw at its `tip`, and either the whip it is `held` by or the `neck`'s place on its body. Indexes are as
  with no other mod there. A mod asks who made a whip's segment; we take whoever holds the whip.
- Mods give vanilla's mobs textures by rules only their client knows. `looks_by_id` in `modded/compat/<mod>.json` picks one
  by the mob's id (Quark's animals), `looks_by_health` by its health (Nether Expansion's blazes). `big_headed_babies`
  is Guard Villagers' own.
- Vanilla's mobs look as in 1.20.1 (`entity_renderer/old_mobs.rs`): babies are their parents' model shrunk, cows and pigs
  have their old models, glowing eyes are added whole. Its numbers are 1.20.1's own.
- Name tags follow vanilla's rule: always when the mob says so, else for the named mob under the crosshair.

## Mods' animations of the player

Mowzie's Mobs plays GeckoLib animations on the player in place of the usual pose. `player_animations` in
`modded/compat/<mod>.json` gives, by channel, the numbers of the messages that `start` and `stop` one, the two rigs, and for
each animation its length in `ticks` and its name by main arm and in first person. `entity/player_action.rs` reads the
rigs and keyframes from the export (`geo/`, `animations/`) and blends in walking, looking and crouching as the mod does.
Only the Axe of a Thousand Metals' two swings are listed; other abilities need a row each.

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

## Riding them

A mob a player steers is moved by the player's client, so the server leaves it standing if that doesn't know how. `mounts` in
`modded/compat/<mod>.json` has the `animals` by entity type:

| Key | |
|---|---|
| `saddle`, `sitting` | the data entries saying it is saddled, and that it sits and won't go |
| `seat` | `getPassengersRidingOffset`, if not three quarters of its height |
| `speed` | what its movement speed attribute is multiplied by |
| `breeds` | instead of `speed`: the entry with its breed (`data`), the `speeds` by name, and that of any `other`; `gathering` names a `breed` that has to gather some of its `speed` by flying straight |
| `air` | the share of its speed it has in the air |
| `jump`, `ground_jump` | the speed upwards of a jump, and of one from the ground if that differs |
| `flaps` | jumps in the air: the entry with how many are `left` and the ticks from one to the next (`every`) |
| `fall` | the fastest it falls unless the rider sneaks |
| `flight` | for one that flies where it is told: below |

Entries are numbered as with no other mod installed; `entity_data.json` says how many the pack's mods put before them. `tells` has
what the mod's client says to its server: the `channel`, the message and field for the `jumping` key, and the message asking for the
mount's `step_height`, without which the server throws it back at every block.

`flight` is Dragon Mounts' dragon (`entity/flying_mount.rs`). Jump takes it off the ground and, aloft, up; the descend key (Z) takes it down; it flies as soon as
nothing is within `clearance` times its size below. Its keys: `speed` in the air while the server hasn't sent the attribute; the `age` entry and the ticks of `growth`,
from `hatched` of its size to all of it (under half grown it can't fly); where the rider sits `above` its height and `ahead` of its middle; the degrees it may
`turn` a tick and the share of the rider's `pitch`; its `step`; how much further the camera is (`camera_back`, `camera_up`, the mod's default settings), and the
`hint` shown three seconds after mounting. A young one is also drawn and picked at its size. Breeds with a size or growth of their own are not covered; the mod has none.

Its wings beat with the export's `fly` action, half as fast at speed as when it hovers; folding and spreading them has no movement between. Not covered: its
head following its look, gliding.

Not covered: swets, the hop count above the hotbar, wings that beat in flight, and armour or effects that add jumps until the server
has told of them once. Other mods' mounts need their own movement rules.

## Talking to them

Some characters open a window that only the mod's client code knows, such as the Aether's Valkyrie
Queen, who doesn't fight before she is asked to. `dialogues` in `modded/compat/<mod>.json` describes
these: the Forge `channel`, the number of the message that `opens` one (its body is the character's
entity id as an int), and the `reply` message (that id and one byte). Each page has a `text` and
`choices`, by translation key: a choice `says` a number to the server or turns to another `page`.
Closing the window says `leave`. An answer that changes its words with what you carry always has the
same words here; the server checks what you carry either way.
