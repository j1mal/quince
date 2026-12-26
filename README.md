<h1 align="center">Quince</h1>
<p align="center">Join <b>Forge 1.20.1 modpack servers</b> with a native Minecraft client, written in Rust and Vulkan</p>
<p align="center">
  <a href="https://github.com/j1mal/quince/actions/workflows/ci.yml"><img src="https://github.com/j1mal/quince/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <img src="https://img.shields.io/badge/Forge-1.20.1-5D9C3F" alt="Forge 1.20.1">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-blue" alt="GPL-3.0 license"></a>
</p>
<p align="center">
  <a href="https://discord.gg/W6PMmFGkCW"><b>Our Discord</b></a> · <a href="#build-and-play"><b>Build and play</b></a> · <a href="./docs/ai/status.md"><b>Status</b></a> · <a href="#contributing"><b>Contributing</b></a>
</p>

---

Quince plays on modded servers without running Java or any mod's code. A small Forge mod, the
exporter, records what a pack contains: blocks, items, models, mobs, screens, recipes. Quince reads
that recording and joins the server with it. The aim is to show and do what a real Forge client
with the same mods would.

> [!WARNING]
> Quince is experimental. There are no downloads yet, so you build it yourself, and each pack has to
> be exported before you can join with it.

## What works

We test mainly with **Better MC [FORGE] BMC4** (v66.1, 379 mods), on a local server and often side by
side with the real Forge client.

- **World**: modded blocks, biomes, skies, light, weather and seasons
- **Mobs**: 775 modded entities with recorded idle and walk animations, most with attacks and other actions too
- **Survival**: mining, crafting, modded tools and armour, sleeping, structures, loot and bosses
- **Quests**: the pack's quest book, with progress, claiming and rewards
- **Built-in versions of common mods' features**: recipe viewer, minimap and world map, waypoints,
  block info, vein mining, Carry On, Waystones

All 144 BMC4 quests have been completed by test players, who used commands to skip travel and grinding.

**What doesn't work yet:**

- Many modded screens. 47 of BMC4's 80 menu types are recorded; the rest open as a plain window, and
  most buttons and lists in recorded screens do nothing.
- Quest boards and parties.
- Moving machine parts, such as Create's.
- Online-mode servers with Forge are untested.
- Other packs. Biomes O' Plenty was checked closely on its own; most mods haven't been tried.

The full list, kept up to date, is in [docs/ai/status.md](./docs/ai/status.md).

## Build and play

You need [Rust](https://rustup.rs), the [Vulkan SDK](https://vulkan.lunarg.com/), and Python for
sound. [BUILDING.md](./BUILDING.md) has the details for each system.

**1. Build Quince**

```bash
git clone --recurse-submodules https://github.com/j1mal/quince.git
cd quince
cargo build -p pomme-client
python tools/fetch_openal.py target/debug   # sound
```

On Windows, run `git config --global core.longpaths true` before cloning.

**2. Export the pack**

Build the exporter with JDK 17 (`cd modded && ./gradlew build`), put its jar in the server's `mods`
folder and start the server. It writes a `pomme-export` folder; remove the jar afterwards.
See [modded/README.md](./modded/README.md).

A second export from the real Forge client adds mobs, screens, tooltips and generated models. Without
it, much of a big pack is missing. See [the client export](./docs/modded/pack-format.md#the-client-export).

Exports contain the mod authors' assets, so please don't publish them.

**3. Join**

```bash
target/debug/pomme-client --username Steve --mod-pack path/to/pomme-export \
  --quick-access-multiplayer 127.0.0.1:25565
```

This is for a local server with `online-mode=false`. The first join may restart the game once, to take
over the server's block and item numbering.

Without `--mod-pack`, Quince behaves like Pomme and joins vanilla servers.

**Or without flags:** put the export in a `modpacks` folder beside the program (`modpacks/My pack/pack.json`) and start
Quince. In the server list it finds the pack a server runs by itself, or you pick one in Edit Server; joining then
restarts the game with it. On Windows, `tools/make_portable.py` builds a folder to play from. There, joining a server whose
pack you don't have offers **Set Up**: it finds the pack in [PrismLauncher](https://prismlauncher.org), or tells you how to
install it there, records it once and joins.

## Contributing

Questions, bugs and ideas are welcome on [our Discord](https://discord.gg/W6PMmFGkCW). For code, start with
the [status](./docs/ai/status.md) and [architecture](./docs/ai/architecture.md), then open a pull request
against `main`. Never include pack exports, mod jars, or Mojang's or mods' assets.

## Thanks

Quince is an unofficial fork of [Pomme](https://github.com/PommeMC/Client) by Purdze and contributors, who
wrote the client it is built on. Thank you! Please bring Quince's problems to us, not to them.

## License

[GPL-3.0-or-later](./LICENSE). Pomme is copyright (C) 2026 Purdze. Builds with the optional `singleplayer`
feature link [SteelMC](https://github.com/Steel-Foundation/SteelMC) and are AGPL-3.0-or-later. Other
third-party code is listed in [THIRD_PARTY_LICENSES.md](./THIRD_PARTY_LICENSES.md).

Not affiliated with or endorsed by Mojang Studios, Microsoft, Forge or any mod's authors. Minecraft is a
trademark of Mojang Studios.
