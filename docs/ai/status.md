# Status

Updated 2026-12-24. Keep this short and true: it is what the next session starts from.

**Goal:** play the Better MC [FORGE] BMC4 pack (v66.1, 379 mods, Forge 47.4.20) on a server, properly.
**Now:** it joins, and its blocks, mobs and many of its screens work. Only short scripted bits of survival were tried.
**Priority (owner):** what is needed to play comes first, client-side extras later. Of those, a JEI-like recipe
viewer and a minimap with a world map are wanted most.

## BMC4

Uses a server export plus the [client export](../modded/pack-format.md#the-client-export).

| Area | State |
|---|---|
| Joining | Works on a local server, offline mode. About 25 s from start to in game, terrain a second after joining |
| Blocks | Of about 32,900, 153 have no usable model (listed in the client's log) and 9 no blockstate. About 30 were seen in game, among them recorded chests, beds and BetterEnd blocks |
| Mobs | 765 recorded with an idle and a walk loop. 14 seen in game. No attack or special animations |
| Screens | 47 of 80 menu types recorded. 7 of 8 tried opened; Chipped's workbench didn't. Moving items into Supplementaries' safe was seen to last |
| Screen extras | Progress bars, buttons and lists show as they were recorded and do nothing |
| Survival | Seen to work: mining a modded block and its drop, hunger, eating a modded food, hitting a vanilla and a modded mob, visiting the Nether and the End |
| Clicking blocks | A lever, gates and a trapdoor switch once per click. Not told apart: a mod that passes a click on to the held item |

The pack protects a player for 30 seconds after joining, during which their hits do nothing: wait it out in tests.

Seen beside the real client in a normally generated world (owner's screenshots): terrain, trees and code-drawn
furniture match. Not matching: players show no armour, held items or worn extras, and a dragon was drawn as another
variant (black instead of a pale skeleton), as a mob type has one recording whatever its variant. Falling leaves were
missing too.

Known gaps: item NBT in inventory clicks; menus of changing size show only the recorded slots; canvas sign textures
(Farmer's Delight); `caxton` fonts; `zeta:main`'s login message is only acknowledged.

## Biomes O' Plenty

Compared side by side with real Forge 47.4.10 in six biomes, same spots: terrain, plants, tints, water and fog match.
Ours is slightly brighter (about 3%), not explained yet; the lightmap is the first suspect.

Seen in game: all 345 blocks, the blood fluid with fog, signs and hanging signs with editing, all boats and chest boats,
block sounds, biome music, the music disc, most particles.

Not done or not checked:

- Blood's faint screen overlay. Underwater music goes by biome name, not tag.
- The boat seat is 0.0375 too high. Turning a boat and second passengers weren't tried.
- Emissive blocks at night, slowdown in flesh and webbing, the huge lily pad and cattail.
- `/fillbiome` on an old server needs a chunk reload to show.

## Other mods, tried alone

Only a row of placed blocks was looked at (`look.toml`), before the client export existed: Create (spinning parts and
contraptions don't draw), Farmer's Delight, Macaw's Furniture, Supplementaries, Chipped (textures don't connect),
Sophisticated Storage (barrels only).

## Next

1. Armour and held items on other players and on the player's own model, then mob variants (a recording per texture).
2. Restart by itself after saving a new world's numbering; today the first join ends with a message to restart.
3. Play BMC4 in survival for longer: crafting, sleeping, mobs that fight back, modded armour and tools, structures.
4. Live parts of recorded screens: progress bars and buttons. Then the 33 menu types not recorded.
5. Item NBT in inventory clicks.
6. A recipe viewer, then a minimap and world map.
7. Read compat files from a folder on disk too, so a mod can be fixed without a new build.

## Never tried

- An online-mode server (Microsoft login through Forge's handshake).
- Mods whose own login messages need a real answer.
- Performance against a real modded client. Don't claim it is faster.
- Chunk sections without a palette on 1.20.2 to 1.21.11: 1.20.1 pads them by a byte more, and only it was checked.
