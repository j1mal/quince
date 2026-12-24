# Status

Updated 2026-12-24. Keep this short and true: it is what the next session starts from.

**Goal:** join someone's Forge 1.20.1 modpack server with this client and have it work properly.
**Now:** Biomes O' Plenty 18.0.0.592 is nearly done; modded container screens come next.

## Mods

| Mod | State |
|---|---|
| Biomes O' Plenty | Nearly complete, see below |
| Create | Joins. Plain, obj and composite block models draw; spinning parts, machine screens and contraptions don't |
| Farmer's Delight, Macaw's Furniture, Supplementaries | Join, most blocks draw. No screens; Supplementaries' own model loaders and code-drawn blocks are missing |
| Chipped | Joins, blocks draw, connected textures don't connect |
| Sophisticated Storage | Joins, barrels draw. Chests and shulkers don't, nor does any screen |

Other than Biomes O' Plenty, only a row of placed blocks was looked at (`look.toml`).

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

## Next

1. Screens for modded chests and machines; today they close at once. Build general parts (slots, background, progress
   bars) that a compat file arranges.
2. Item NBT in inventory clicks, then modded mobs.
3. Read compat files from a folder on disk too, so a mod can be fixed without a new build. Give the format a version then.
4. General spinning models for Create, connected textures (Athena), Sophisticated Storage's chests.

## Never tried

- An online-mode server (Microsoft login through Forge's handshake).
- A 200+ mod pack, or mods whose own login messages need a real answer.
- Performance against a real modded client. Don't claim it is faster.
