#!/usr/bin/env bash
# Runs a client test against a running modded server:
#   ./run-client.sh <export folder> <script.toml> [port]
# Build first: cargo build -p pomme-client --no-default-features --features test-harness
# PLAYER sets the name, for two clients at once.
# Results go to target/modded/<script name>/.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
export_dir="$(cd "$1" && (pwd -W 2>/dev/null || pwd))"
script="$(cd "$(dirname "$2")" && (pwd -W 2>/dev/null || pwd))/$(basename "$2")"
port="${3:-25570}"
cd "$here/.."
out="target/modded/$(basename "$2" .toml)"
game="target/modded/game${PLAYER:+-$PLAYER}"
mkdir -p "$out" "$game"
"${CLIENT:-target/debug/pomme-client}" --username "${PLAYER:-Tester}" \
    --mod-pack "$export_dir" --game-dir "$game" \
    --quick-access-multiplayer "127.0.0.1:$port" --no-update \
    --harness-script "$script" --harness-out "$out" \
    --width 1280 --height 720 >"$out/client.log" 2>&1 && echo PASS || {
    echo "FAIL, see $out/client.log"
    exit 1
}
