# Status

Updated 2026-12-24. Keep this short and true: it is what the next session starts from.

**Goal:** join someone's Forge 1.20.1 modpack server with this client and have it work properly.
**Now:** Biomes O' Plenty 18.0.0.592 (needs TerraBlender) at parity with a real Forge client.

## Works, seen in game

- Joining offline-mode Forge 47.4.0 servers, including one with Create, Farmer's Delight, Supplementaries,
  Sophisticated Storage, Biomes O' Plenty, Chipped and Macaw's Furniture (153,803 block states).
- Joining a server whose ids differ from the export's, after one restart.
- Modded blocks with ordinary, `forge:obj` and `forge:composite` models; sky and day cycle on old servers.
- Biomes O' Plenty's generated biomes (`bop-tour.toml`). Some bushes are grey until their tints land.

## In progress: Biomes O' Plenty

| Part | Branch | State |
|---|---|---|
| Tints, blood fluid, biome colours, shapes | `feat/bop-blocks` | in progress |
| Signs, hanging signs, boats | `feat/bop-signs-boats` | in progress |
| Sounds, item and block properties, particles | `feat/bop-sounds-items` | in progress |

These branches are on the owner's PC until merged, in the worktrees `wt-handshake` (blocks), `wt-registries` (signs,
boats) and `wt-sounds`. Check `git log main..<branch>` and each worktree's `git status` before starting over.

Then: make `--no-default-features` (no SteelMC singleplayer) the default build and drop it from CI, as the owner asked.

## Next

1. Finish Biomes O' Plenty: a walk through its real biomes, not only placed blocks.
2. Screens for modded chests and machines; today they close at once.
3. Item NBT in inventory clicks, then modded mobs.
4. Create's moving parts, connected textures (Athena), Sophisticated Storage's chests.

## Never tried

- An online-mode server (Microsoft login through Forge's handshake).
- A 200+ mod pack, or mods whose own login messages need a real answer.
- Performance against a real modded client. Don't claim it is faster.
