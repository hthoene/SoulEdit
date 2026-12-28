#!/usr/bin/env python3
"""What the scripts have to know about this repository, read from its manifests.

usage: project.py id | builds | wasm-waits | wasm-rev | affected
"""

import json
import os
import pathlib
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
# The plugin of the repository, that is the folder with package/ and lang/. SoulKit has its example.
# The variable PLUGIN names another one, such as examples/tour.
PLUGIN = ROOT / (os.environ.get("PLUGIN") or ("." if (ROOT / "package").is_dir() else "examples/warps"))
ID = tomllib.loads((PLUGIN / "package/plugin.toml").read_text())["id"]
# A plugin that needs what the sandbox does not offer has none and is built natively only.
WASM_MANIFEST = PLUGIN / "package/wasm-plugin.toml"
WORKSPACE = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]
VERSION = WORKSPACE["package"]["version"]
# The SDK is ahead of every WASM layer, so for now there is only the native build.
WASM_WAITS = WORKSPACE.get("metadata", {}).get("soulshale", {}).get("wasm-waits", False)
# What the tests of the plugin's commands compare with the code.
COMPARED = ("lang/", "docs/reference.md")
LOCKED = tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]


def run(*command):
    # Python hands on no pipes, so the pool of jobs of env.sh does not reach the command.
    env = os.environ | {"MAKEFLAGS": ""}
    done = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"{' '.join(command)} failed:\n{done.stderr}")
    return done.stdout


def wasm_rev():
    """The commit of soulshale-wasm the guest comes from."""
    return next(p["source"].rsplit("#", 1)[1] for p in LOCKED if p["name"] == "soulshale-wasm-guest")


def changed_files():
    """What differs from the main branch; None if that cannot be told."""
    base = subprocess.run(
        ["git", "merge-base", "HEAD", "origin/main"], cwd=ROOT, capture_output=True, text=True
    ).stdout.strip()
    if not base:
        return None
    tracked = run("git", "diff", "--name-only", base).split("\n")
    new = run("git", "ls-files", "--others", "--exclude-standard").split("\n")
    return [f for f in tracked + new if f]


def affected():
    """The crates a change can break: those it touches and all that depend on them. Every crate
    if it touches a file that is not known to matter to some crates only."""
    metadata = json.loads(run("cargo", "metadata", "--locked", "--no-deps", "--format-version=1"))
    packages = {p["name"]: p for p in metadata["packages"]}
    folders = {
        str(pathlib.Path(p["manifest_path"]).parent.relative_to(ROOT)) + "/": name
        for name, p in packages.items()
    }
    files = None if os.environ.get("CHECK_ALL") else changed_files()
    if not files:
        return sorted(packages)
    hit = set()
    for file in files:
        owner = next((name for folder, name in folders.items() if file.startswith(folder)), None)
        if owner:
            hit.add(owner)
        elif file.startswith(COMPARED) and f"{ID}-commands" in packages:
            hit.add(f"{ID}-commands")
        elif not file.startswith("docs/") and not file.endswith(".md"):
            return sorted(packages)
    while True:
        users = {n for n, p in packages.items() if any(d["name"] in hit for d in p["dependencies"])}
        if users <= hit:
            return sorted(hit)
        hit |= users


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["id"]:
            print(ID, end="")
        case ["builds"]:
            print("native wasm" if WASM_MANIFEST.is_file() and not WASM_WAITS else "native", end="")
        case ["wasm-waits"]:
            sys.exit(not WASM_WAITS)
        case ["wasm-rev"]:
            print(wasm_rev(), end="")
        case ["affected"]:
            print(*affected(), sep="\n", end="")
        case _:
            sys.exit(__doc__)
