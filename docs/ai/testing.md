# Building and testing

Commands are for Git Bash in the repository root. The toolchain is pinned; don't override it.

```bash
export VULKAN_SDK='C:/VulkanSDK/1.4.370.0'   # your installed version
export CARGO_BUILD_JOBS=8                    # leaves the PC usable; fewer when agents share it
cargo build -p pomme-client --no-default-features --features test-harness
```

Singleplayer is off by default, but `third_party/SteelMC` must still be checked out. On
Windows set `git config core.longpaths true` first. The client is silent until OpenAL is staged:
`py tools/fetch_openal.py target/debug target/release` (what `just openal` runs).

## Checks before merging into `main`

```bash
cargo fmt --all --check
cargo test -p pomme-client --no-default-features --features test-harness --lib
cargo test -p pomme-block -p pomme-protocol -p pomme-registry -p pomme-item -p pomme-modpack -p pomme-forge
cargo clippy -p pomme-client --all-targets --no-default-features --features test-harness,cpu-bench -- -D warnings
cargo clippy -p pomme-forge -p pomme-modpack -p pomme-protocol -p pomme-item -p pomme-registry -p pomme-block --all-targets -- -D warnings
```

Give clippy and tests their own `CARGO_TARGET_DIR` (`target/lint`, `target/unit`) to run them beside a build.
GitHub runs Pomme's CI on `main` as well. If a push starts no run, start it: `gh workflow run CI --ref main`.
A release build asks for a Microsoft account that owns the game; tests use the debug build with `--username`.

## Joining a real Forge server

You need a Forge 1.20.1 server folder with accepted EULA, on 127.0.0.1 with `online-mode=false`. Keep servers and
exports **outside the repository**. [modded/README.md](../../modded/README.md) has the details.

```bash
(cd modded && JAVA_HOME='C:/Program Files/Eclipse Adoptium/jdk-17.0.17.10-hotspot' ./gradlew build)
modded/run-server.sh <server> <export>               # write the export, then stop
modded/run-server.sh <server>                        # run it; type `stop` to end
modded/run-client.sh <export> <script.toml> [port]   # join, run a script, PASS or FAIL; port 25570 if left out
PLAYER=Other modded/run-client.sh ...              # a second client at the same time, under another name
```

Gradle needs JDK 17, not a newer one. `run-server.sh` finds it at the path above, or in `JAVA_17`, and copies the
exporter and test mod into the server's `mods` each time.

- Results are in `target/modded/<script name>/`: `client.log` and screenshots. **Look at the screenshots**; PASS only
  means the script's own expectations held. The log has colour codes: `sed 's/\x1b\[[0-9;]*m//g'`.
- Scripts are in `modded/client-tests/`: `testmod.toml` checks the test mod's blocks, `look.toml` takes a picture
  towards 100 -60 109, where `testserver-join` has a row of blocks from each mod; edit it for another server. The commands are described in `tests/ingame/README.md`.
- A script that uses commands needs its player opped. Type `op Tester` **after** it has joined once: before that the
  server ops the real account of that name, the commands do nothing and the script still passes.
- Don't pass `--version`: the client detects the server's version, and 1.20.1's assets lack its interface.
- A first join to a server with other ids fails on purpose and saves them; run it again.
- Wait for `pack.json` in the export, written last, before using it.
- Stop only the servers you started.

## The owner's machine

Next to this checkout, in `testete/pommetest/`. All of it can be recreated.

| Server | Port | Mods, besides the exporter and test mod |
|---|---|---|
| `testserver` | 25570 | none |
| `testserver-real` | 25571 | about ten; `fetch.mjs` downloads them |
| `testserver-join` | 25572 | the same, for joining |
| `testserver-bop` | 25580 | Biomes O' Plenty and TerraBlender |
| `testserver-signs` | 25582 | the same, flat, with Tester opped: `signs.toml`, `boats.toml`, `bop-sounds.toml` |
| `testserver-walk` | 25584 | the same with real terrain, seed 1; `bop-tour.toml` visits its biomes |

| `testserver-bmc4-official` | 25591 | Better MC (BMC4 v66.1) from the pack's official server files; survival. Its export is `export-bmc4-official` |
| `testserver-bmc4` | 25590 | Better MC (BMC4 v66.1): `all-mods/` is the pack, `mods/` what a server can load. Needs `Particle Effects` off on both sides |

`export-*` are the exports (`testserver-join` keeps its own in `pomme-export`) and `wt-*` git worktrees (`git worktree list` shows their branches).

## Comparing with real Forge

The owner allows PrismLauncher for this when a question can't be settled otherwise. Use only the instance
`Quince-BoP-reference` (Forge 47.4.10, Biomes O' Plenty, TerraBlender, the test mod); leave their others alone.

`Quince-BMC4-reference` has Brightness on Bright and a field of view of 110: give Quince `option brightness=1.0` before comparing light.

1. `prismlauncher -l Quince-BoP-reference -o RefClient`, then join from Direct Connection. Joining with `-s` starts
   before the game has loaded and times out.
2. `refclient.ps1` beside this checkout sends clicks and keys to that window and captures it, without taking the mouse.
3. Move both players to the same place in spectator mode with `tp <player> <x> <y> <z> <yaw> <pitch>`.

`gradlew :exporter:runClient` (in `modded/`) runs a whole one-launch export on the test mod without a launcher.
`tools/make_portable.py` builds the folder for people who only want to play.

Our test runs hide clouds, so their absence isn't a bug.
