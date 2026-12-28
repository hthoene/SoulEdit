#!/usr/bin/env python3
"""The conventions no other tool checks (docs/CONVENTIONS.md). Prints every violation."""

import json
import pathlib
import re
import sys
import tomllib

from project import ID, LOCKED, ROOT, WASM_MANIFEST, WASM_WAITS, run

MAX_LINES = 1500
# The one file that may ask for the target.
TARGET_FILE = "crates/soulkit-server/src/target.rs"
# Traces of code, texts or data that is not ours.
FOREIGN = re.compile(
    r"com\.sk89q|com\.fastasyncworldedit|com\.plotsquared|net\.minecraft\.|org\.bukkit"
    r"|GNU (Lesser |Affero )?General Public License|\b(ported|copied|translated|adapted) from\b",
    re.IGNORECASE,
)
# What git leaves in a file when a merge is not finished.
CONFLICT = re.compile(rb"^(<{7}|>{7}|\|{7}) ", re.MULTILINE)
FOREIGN_FILES = (".java", ".class", ".jar", ".kt")
# Our own Java code: a plugin that calls ours, to try the interface from there.
OWN_JAVA = re.compile(r"examples/[^/]+/java/\w+\.java")
# The library knows no plugin; in the repository of a plugin there is no library.
PLUGINS = re.compile(r"soul(edit|guard|mcp|plots|worlds)", re.IGNORECASE)
LIBRARY = "crates/soulkit"
# What the library shares between plugins that protect places has no word that only one of them has.
PROTECTION = "crates/soulkit-protect"
ONE_PLUGINS = re.compile(r"region|plot", re.IGNORECASE)
# In every crate that protects places `Handlers::add` takes the handlers in, so that they can rest
# and a plugin can list what stays refused after a crash. The events here may be subscribed to
# beside it: they refuse nothing, or only where players go and what holds for them there, which a
# crash has to leave alone, or clicks in a menu of the plugin's own.
HANDLERS = "soulkit-protect-server"
SUBSCRIBES = re.compile(r"\.on::<(?:\w+::)*(\w+)>")
BESIDE = """
    E BorderCenterChange BorderSizeChange BorderSizeFinish EntityPotionEffect EntityToggle HandlersChanged
    InventoryClick InventoryClose InventoryDrag PermissionsChanged PluginDisable PlayerBedEnter PlayerChangeWorld PlayerGameModeChange PlayerInteract PlayerJoin
    PlayerLeave PlayerMove PlayerRespawn PlayerRespawnLocation PlayerTeleport PlayersCarried PlayersMoved
    ResourcesReloaded VehicleEnter VehicleSteer WorldLoad WorldLoadFailed WorldUnload
""".split()
# The same in every repository. SoulKit has the originals.
SHARED = [
    ".shellcheckrc",
    "clippy.toml",
    "deny.toml",
    "rust-toolchain.toml",
    "rustfmt.toml",
    "scripts/bundle.py",
    "scripts/env.sh",
    "scripts/java.py",
    "scripts/lint.py",
    "scripts/package.sh",
    "scripts/project.py",
    "scripts/release.py",
    "scripts/release.sh",
    "scripts/windows.sh",
]
CONVENTIONS = "docs/CONVENTIONS.md"
NATIVE_TARGETS = [
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
]

# A project new plugins are made from stands alone, so it takes nothing from the workspace.
TEMPLATE = "__plugin_id__"

problems = []


def problem(where, what):
    problems.append(f"{where}: {what}")


def check_source(path, text):
    lines = text.splitlines()
    if len(lines) > MAX_LINES:
        problem(path, f"{len(lines)} lines, at most {MAX_LINES}")
    for number, line in enumerate(lines, 1):
        where = f"{path}:{number}"
        if re.search(r"target_arch|target_family|wasm32|cfg.*\bwasi\b", line) and path != TARGET_FILE:
            problem(where, "only soulkit-server may depend on the target")
        if re.match(r"\s*#!\[(allow|expect)", line):
            problem(where, "allow lints at the smallest place, not for a whole file")
        if path.startswith(LIBRARY) and PLUGINS.search(line):
            problem(where, "the library knows no plugin")
        if path.startswith(PROTECTION) and (found := ONE_PLUGINS.search(line)):
            problem(where, f'"{found[0]}" is a word of one plugin')
        if path.startswith(PROTECTING) and (found := SUBSCRIBES.search(line)):
            if found[1] not in BESIDE:
                problem(where, f"take {found[1]} in with Handlers::add")


def needed(crate):
    """The names of the crates a manifest asks for."""
    return {**crate.get("dependencies", {}), **crate.get("dev-dependencies", {})}


def protecting():
    """The folders of the crates that protect places on a server."""
    for manifest in ROOT.glob("crates/*/Cargo.toml"):
        crate = tomllib.loads(manifest.read_text())
        if HANDLERS in (crate["package"]["name"], *needed(crate)):
            yield f"{manifest.parent.relative_to(ROOT)}/"


def check_files():
    listed = run("git", "ls-files", "--cached", "--others", "--exclude-standard").splitlines()
    for path in listed:
        file = ROOT / path
        if path.endswith(FOREIGN_FILES) and not OWN_JAVA.fullmatch(path):
            problem(path, "no Java code or archives in this repository")
        if file.is_file() and (found := CONFLICT.search(data := file.read_bytes())):
            problem(f"{path}:{data.count(b'\n', 0, found.start()) + 1}", "an unfinished merge")
        if not file.is_file() or path.startswith("docs/") or path in ("LICENSE", "scripts/lint.py"):
            continue
        if path.endswith((".rs", ".toml", ".json", ".py", ".sh", ".md")):
            text = file.read_text()
            for number, line in enumerate(text.splitlines(), 1):
                if FOREIGN.search(line):
                    problem(f"{path}:{number}", "looks like the work of somebody else")
            if path.endswith(".rs"):
                check_source(path, text)


def check_manifests():
    for manifest in sorted([*ROOT.glob("crates/*/Cargo.toml"), *ROOT.glob("examples/*/Cargo.toml")]):
        crate = tomllib.loads(manifest.read_text())
        where = manifest.relative_to(ROOT)
        if crate["package"]["name"] == TEMPLATE:
            continue
        if crate.get("lints") != {"workspace": True}:
            problem(where, "needs `[lints] workspace = true`")
        if crate["package"].get("license") != {"workspace": True}:
            problem(where, "needs `license.workspace = true`")
        if str(where).startswith(LIBRARY):
            for name in filter(PLUGINS.search, needed(crate)):
                problem(where, f"the library must not depend on {name}")
        if re.search(r"^soulkit|-(core|commands)$", crate["package"]["name"]):
            if "#![forbid(unsafe_code)]" not in (manifest.parent / "src/lib.rs").read_text():
                problem(where, "needs `#![forbid(unsafe_code)]` in src/lib.rs")
    if WASM_MANIFEST.is_file() and tomllib.loads(WASM_MANIFEST.read_text())["id"] != ID:
        problem(WASM_MANIFEST.relative_to(ROOT), "another id than plugin.toml")
    abi = [p["source"] for p in LOCKED if p["name"] == "soulshale-abi"]
    if WASM_WAITS:
        if len(abi) != 2:
            problem("Cargo.toml", "the WASM guest fits the SDK, so take `wasm-waits` out")
    elif len(abi) != 1:
        problem("Cargo.lock", f"SDK and WASM guest name different Soulshale commits: {abi}")
    kits = [p for p in LOCKED if p["name"] == "soulkit"]
    if len(kits) > 1:
        # Their types would not fit together, and the compiler does not say why.
        named = [f"{kit['version']} by {', '.join(users(kit))}" for kit in kits]
        problem("Cargo.lock", f"SoulKit in several versions, raise the older one: {'; '.join(named)}")


def users(package):
    """The crates of Cargo.lock that ask for this one of several packages with the same name."""
    name = f"{package['name']} {package['version']}"
    asked = {name, f"{name} ({package.get('source', '').split('#')[0]})"}
    return [p["name"] for p in LOCKED if asked & set(p.get("dependencies", []))]


def check_native_tree():
    """The native build must not even know a WASM crate."""

    def wasm_crates(target):
        tree = run(
            "cargo", "tree", "--locked", "-p", ID, "-e", "normal,build", "--prefix=none",
            "--target", target,
        )  # fmt: skip
        names = {line.split()[0] for line in tree.splitlines() if line}
        return sorted(n for n in names if re.search(r"wasm|wasi|^wit-", n))

    for target in NATIVE_TARGETS:
        if found := wasm_crates(target):
            problem(target, f"the native build depends on {', '.join(found)}")
    if not wasm_crates("wasm32-wasip2"):
        problem("wasm32-wasip2", "the check of the native tree no longer recognises WASM crates")


def first_part(folder):
    """The conventions that hold for every repository."""
    return (folder / CONVENTIONS).read_text().split("\n# Part 1", 1)[-1].split("\n# Part 2", 1)[0]


def check_shared():
    """The shared files equal those of the SoulKit commit this repository builds with."""
    if not any(p["name"] == "soulkit" and "source" in p for p in LOCKED):
        return
    metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version=1"))
    manifest = next(p["manifest_path"] for p in metadata["packages"] if p["name"] == "soulkit")
    original = pathlib.Path(manifest).parents[2]
    for path in SHARED:
        if (ROOT / path).read_bytes() != (original / path).read_bytes():
            problem(path, f"differs from {original / path}")
    if first_part(ROOT) != first_part(original):
        problem(CONVENTIONS, f"part 1 differs from {original / CONVENTIONS}")


PROTECTING = tuple(protecting())
check_files()
check_manifests()
check_native_tree()
check_shared()
print("\n".join(problems))
sys.exit(bool(problems))
