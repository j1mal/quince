#!/usr/bin/env bash
# Runs a client test against a running modded server:
#   ./run-client.sh <export folder> <script.toml> [port]
# Build first: cargo build -p pomme-client --no-default-features --features test-harness
# Results go to target/modded/<script name>/.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
export_dir="$(cd "$1" && (pwd -W 2>/dev/null || pwd))"
script="$(cd "$(dirname "$2")" && (pwd -W 2>/dev/null || pwd))/$(basename "$2")"
port="${3:-25570}"
cd "$here/.."
out="target/modded/$(basename "$2" .toml)"
mkdir -p "$out" target/modded/game
target/debug/pomme-client --version 1.20.1 --username Tester \
    --mod-pack "$export_dir" --game-dir target/modded/game \
    --quick-access-multiplayer "127.0.0.1:$port" --no-update \
    --harness-script "$script" --harness-out "$out" \
    --width 1280 --height 720 >"$out/client.log" 2>&1 && echo PASS || {
    echo "FAIL, see $out/client.log"
    exit 1
}
