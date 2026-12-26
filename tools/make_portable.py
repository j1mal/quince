#!/usr/bin/env python3
"""Puts a Windows folder together that needs no flags: Quince, its helper for
adding modpacks and, if asked, mod pack exports.

Build first:
  cargo build --release -p pomme-client --features singleplayer
  (cd modded && ./gradlew :exporter:build)

Usage:
  make_portable.py <out-dir> [--exe <pomme-client.exe>] [--pack <name>=<export-dir> ...]

Exports hold the mod authors' files: keep a folder with one to yourself.
"""

import argparse
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
THIRD_PARTY = ROOT / "pomme-client" / "third-party"

README = """Quince

You need: Windows 10 or 11, a Microsoft account that owns Minecraft Java, and an
up-to-date graphics driver (with Vulkan 1.2).

1. Unzip the whole folder, then double-click Quince.exe. Sign in with Microsoft.
2. Click Multiplayer, then Add Server. Leave Modpack on Auto, or click it to pick one.
3. Join. For a modded server the game asks to restart once with its modpack, then
   joins by itself.

- Windows may say it doesn't know this program: it isn't signed. Click "More info",
  then "Run anyway".
- The first start downloads Minecraft's own files, so it takes longer.
- If it says VCRUNTIME140.dll is missing, install Microsoft's "Visual C++
  Redistributable" (x64).

Modpacks
- Each folder in "modpacks" is one modpack. Quince needs the one the server uses.
- To add one (Forge 1.20.1 only): join its server and press Set Up. You need
  PrismLauncher (prismlauncher.org), signed in with Microsoft: the modpack is
  installed there, then Quince records it once, which can take 10 minutes or more.
- Without a server: install the modpack in PrismLauncher, then double-click
  "Add Modpack.cmd" here.
- You can copy a finished folder from "modpacks" to your other computers.
- Those folders hold files made by the mods' authors. Don't upload or share them.

Quince is free software (GPL-3.0). Source: https://github.com/j1mal/quince, commit {commit}
"""


def copy_pack(source: Path, target: Path) -> None:
    """Copies an export without what the client doesn't read: the loose assets
    that `resources.zip` replaces, and copies kept from earlier versions."""
    if not (source / "pack.json").is_file():
        raise SystemExit(f"{source} is not a finished export")
    if target.exists():
        raise SystemExit(f"{target} is there already")
    zipped = (source / "resources.zip").is_file()

    def skipped(folder: str, names: list[str]) -> list[str]:
        if Path(folder) != source:
            return []
        return [n for n in names if ".before-" in n or n.endswith("warnings.txt") or (zipped and n == "resources")]

    shutil.copytree(source, target, ignore=skipped)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("out", type=Path)
    parser.add_argument("--exe", type=Path, default=ROOT / "target" / "release" / "pomme-client.exe")
    parser.add_argument("--pack", action="append", default=[], metavar="NAME=DIR")
    args = parser.parse_args()

    jars = sorted((ROOT / "modded" / "exporter" / "build" / "libs").glob("pomme-exporter*.jar"))
    if not args.exe.is_file() or not jars:
        raise SystemExit("Build the client and the exporter first; see --help")
    out = args.out
    (out / "tools").mkdir(parents=True, exist_ok=True)
    (out / "modpacks").mkdir(exist_ok=True)
    shutil.copy2(args.exe, out / "Quince.exe")
    subprocess.run([sys.executable, ROOT / "tools" / "fetch_openal.py", out], check=True)
    for file in [ROOT / "LICENSE", ROOT / "THIRD_PARTY_LICENSES.md", *THIRD_PARTY.glob("OpenAL-Soft-*.txt")]:
        shutil.copy2(file, out)
    shutil.copy2(ROOT / "modded" / "add-pack" / "Add Modpack.cmd", out)
    shutil.copy2(ROOT / "modded" / "add-pack" / "add-pack.ps1", out / "tools")
    shutil.copy2(jars[-1], out / "tools")
    commit = subprocess.run(["git", "rev-parse", "--short=8", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True)
    text = README.format(commit=commit.stdout.strip())
    (out / "READ-ME-FIRST.txt").write_text(text, encoding="utf-8", newline="\r\n")
    for pack in args.pack:
        name, _, source = pack.partition("=")
        if not name or not source:
            parser.error(f"--pack takes NAME=DIR, not {pack!r}")
        copy_pack(Path(source), out / "modpacks" / name)
    print(f"Ready: {out.resolve()}")


if __name__ == "__main__":
    main()
