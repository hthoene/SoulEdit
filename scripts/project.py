#!/usr/bin/env python3
"""What the scripts have to know about this plugin, read from its manifests.

usage: project.py id | version | wasm-rev | affected
"""

import json
import os
import pathlib
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
MANIFEST = tomllib.loads((ROOT / "package/plugin.toml").read_text())
ID, NAME = MANIFEST["id"], MANIFEST["name"]
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
LOCKED = tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]


def run(*command):
    done = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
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
    files = None if os.environ.get("CHECK_ALL") else changed_files()
    if not files:
        return sorted(packages)
    hit = set()
    for file in files:
        top, *rest = file.split("/")
        if top == "crates":
            hit.add(rest[0])
        elif top == "lang":
            hit.add(f"{ID}-commands")
        elif top != "docs" and not file.endswith(".md"):
            return sorted(packages)
    hit &= packages.keys()
    while True:
        users = {n for n, p in packages.items() if any(d["name"] in hit for d in p["dependencies"])}
        if users <= hit:
            return sorted(hit)
        hit |= users


if __name__ == "__main__":
    answers = {
        "id": lambda: [ID],
        "version": lambda: [VERSION],
        "wasm-rev": lambda: [wasm_rev()],
        "affected": affected,
    }
    if len(sys.argv) != 2 or sys.argv[1] not in answers:
        sys.exit(__doc__)
    for line in answers[sys.argv[1]]():
        print(line)
