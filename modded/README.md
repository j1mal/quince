# Forge side

Forge 1.20.1 mods for getting a modded server's content into the client, built with JDK 17:

- `exporter`: run it in a pack's server and it writes the pack export described in
  [`docs/modded/pack-format.md`](../docs/modded/pack-format.md).
- `testmod`: a few blocks with known properties, to test against.

```bash
./gradlew build                                   # jars in <mod>/build/libs
./run-server.sh <server folder>                   # start the test server
./run-server.sh <server folder> <export folder>   # export, then stop
node compare.mjs <export folder>                  # check it against Pomme's 1.20.1 tables
node check-assets.mjs <export folder> <folder>   # what the client can draw; <folder> holds vanilla's assets
```

The server folder is a Forge 1.20.1 server (`java -jar forge-1.20.1-47.4.0-installer.jar
--installServer`) with your own accepted `eula.txt`. Keep it out of this repository.

## Adding a pack the easy way

`add-pack/Add Modpack.cmd` (it needs `tools/`, as `tools/make_portable.py` lays it out; from here run
`add-pack/add-pack.ps1`) lists PrismLauncher's Forge 1.20.1 packs, exports the chosen one from a temporary copy and puts
it in Quince's `modpacks` folder. You have to be signed in to PrismLauncher.

## Exporting a pack from a server

Put the exporter jar in the server's `mods` folder and start it. It exports on every start,
once the server is up; remove the jar afterwards.

| JVM property | Effect | Default |
|---|---|---|
| `-Dpomme.export.dir=<folder>` | where to write | `pomme-export` in the server folder |
| `-Dpomme.export.exit=true` | stop the server afterwards | off |

Values a mod's block can't give are replaced and listed in `warnings.txt`. Items get a
generated item definition (`assets/<mod>/items/`), which newer clients need and 1.20.1
mods don't have. The exported assets belong to the mods' authors: don't publish them.

Files several mods ship are merged where the game would merge them (languages, atlases,
sounds, blockstate variants); otherwise the mod loaded last wins, with a warning.

`compare.mjs` reports ten `requires_correct_tool` differences in `behavior`: Pomme has one
behavior table for all versions, and 1.20.1 differs from it.

## Test row

With `-Dpommetest.place=true` (`run-server.sh` sets it) the test mod puts these at z=5 in
a default flat world, where the ground's surface is y=-61, and moves the spawn to 0 -60 0:

| Position | Block |
|---|---|
| -6 -60 5 | `cube` |
| -4 to -1, -60 5 | `panel`, `active=false`, facing north, east, south, west |
| -4 to -1, -58 5 | the same with `active=true` (green arrow) |
| 2 -60 5 | `pedestal`: three boxes, not a full cube |
| 4 -60 5 | `glow`: light level 12 |
| 6 -60 5 | `crate`: a block entity with a chest menu, holding 5 `gear`, 64 `cube`, 3 cobblestone |
| 8 -60 5 | `fussy`: a half block that throws when asked for its shape without a level, so the export has it as a full cube |

State ids with only these mods: `cube` 24135, `panel` 24136-24143, `pedestal` 24144,
`glow` 24145, `crate` 24146, `fussy` 24147.
