# Decisions

Newest first. Each says what was chosen and why; add to it rather than rewriting it.

- **2026-12-24: mod support is general features plus one small data file per mod** (`modded/compat/<mod>.json`), in this
  repository. A separate, downloadable compat repository can come once three to five mods work and the format is stable.
  Mods needing real code get general building blocks ("spin this model"), and a small module in the client if that isn't
  enough. No downloadable native code: it is unsafe, and needs a build per system and release. Sandboxed WebAssembly
  plugins are the option if others want to add mods.
- **2026-12-24: singleplayer (SteelMC) is off by default** and out of CI, at the owner's wish. The submodule and the
  mobile crates stay, since removing them makes upstream merges harder.
- **2026-12-24: one mod at a time, starting with Biomes O' Plenty.** It has many blocks but almost no custom
  screens or machines, so it exercises the basics every mod needs.
- **2026-12-24: `main` is our branch, `master` mirrors Pomme.** Merges stay easy to reason about.
- **2026-12-24: Pomme's "Release client" and "Steel bump" workflows are disabled on GitHub.** They run on a
  schedule and would publish Pomme releases from this repository. The files are untouched to avoid merge
  conflicts.
- **2026-12-24: renumber the export instead of refusing.** Ids differ per world, and nobody hands a stranger
  their world. The restart it needs comes from the tables being built once per process.
- **2026-12-24: export from a server rather than parse jars.** Registries, block states and shapes only exist
  once the mods' Java has run. The cost: a dedicated server has no client classes, so tints, renderers and
  screens can't be exported this way.
- **2026-12-24: soft fork of Pomme, not a new client.** Pomme already renders and plays vanilla well. The
  owner's earlier client, ferrite, is separate; don't copy code between them (Pomme is GPL-3.0).
- **2026-12-24: Forge 1.20.1 only.** It is where the big modpacks are. NeoForge, Fabric and other versions
  wait until this one is solid.
