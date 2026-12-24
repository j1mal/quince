#!/usr/bin/env bash
# Starts the local test server: ./run-server.sh <server folder> [export folder]
# With an export folder it writes the export there and stops. JAVA_17 is a JDK 17 folder.
set -euo pipefail
java="${JAVA_17:-C:/Program Files/Eclipse Adoptium/jdk-17.0.17.10-hotspot}/bin/java"
here="$(cd "$(dirname "$0")" && pwd)"
export_dir="${2:+$(mkdir -p "$2" && cd "$2" && (pwd -W 2>/dev/null || pwd))}"
cp "$here"/{exporter,testmod}/build/libs/*.jar "$1/mods/"
cd "$1"
args=("$(ls -d libraries/net/minecraftforge/forge/1.20.1-*/ | head -1)")
case "$(uname -s)" in MINGW* | MSYS*) args+=(win_args.txt) ;; *) args+=(unix_args.txt) ;; esac
exec "$java" @user_jvm_args.txt -Dpommetest.place=true \
    ${export_dir:+"-Dpomme.export.dir=$export_dir" -Dpomme.export.exit=true} \
    "@${args[0]}${args[1]}" nogui
