# Building and testing

Commands are for Git Bash in the repository root. The toolchain is pinned; don't override it.

```bash
export VULKAN_SDK='C:/VulkanSDK/1.4.370.0'   # your installed version
export CARGO_BUILD_JOBS=8                    # leaves the PC usable; fewer when agents share it
cargo build -p pomme-client --no-default-features --features test-harness
```

`--no-default-features` leaves out singleplayer, but `third_party/SteelMC` must still be checked out. On
Windows set `git config core.longpaths true` first. Without `just openal` the client is silent.

## Checks before merging into `main`

```bash
cargo fmt --all --check
cargo test -p pomme-client --no-default-features --features test-harness --lib
cargo test -p pomme-block -p pomme-protocol -p pomme-registry -p pomme-item -p pomme-modpack -p pomme-forge
cargo clippy -p pomme-client --all-targets --no-default-features --features test-harness,cpu-bench -- -D warnings
cargo clippy -p pomme-forge -p pomme-modpack -p pomme-protocol -p pomme-item -p pomme-registry -p pomme-block --all-targets -- -D warnings
```

Give clippy and tests their own `CARGO_TARGET_DIR` (`target/lint`, `target/unit`) to run them beside a build.
GitHub runs Pomme's CI on `main` as well.

## Joining a real Forge server

You need a Forge 1.20.1 server folder with accepted EULA, on 127.0.0.1 with `online-mode=false`. Keep servers and
exports **outside the repository**. [modded/README.md](../../modded/README.md) has the details.

```bash
(cd modded && ./gradlew build)                       # exporter and test mod jars (JDK 17)
modded/run-server.sh <server> <export>               # write the export, then stop
modded/run-server.sh <server>                        # run it; type `stop` to end
modded/run-client.sh <export> <script.toml> [port]   # join, run a script, PASS or FAIL
```

- Results are in `target/modded/<script name>/`: `client.log` and screenshots. **Look at the screenshots**; PASS only
  means the script's own expectations held. The log has colour codes: `sed 's/\x1b\[[0-9;]*m//g'`.
- Scripts are in `modded/client-tests/`: `testmod.toml` checks the test mod's blocks, `look.toml` takes a picture
  at spawn. The commands are described in `tests/ingame/README.md`.
- Don't pass `--version`: the client detects the server's version, and 1.20.1's assets lack its interface.
- A first join to a server with other ids fails on purpose and saves them; run it again.
- Wait for `pack.json` in the export, written last, before using it.
- Stop only the servers you started.

## The owner's machine

Next to this checkout (`testete/pommetest/`): `testserver*` are Forge servers (`-bop` has only Biomes O' Plenty,
`-real` about ten mods), `export-*` their exports, `wt-*` agent worktrees. All can be recreated;
`testserver-real/fetch.mjs` downloads that server's mods.
