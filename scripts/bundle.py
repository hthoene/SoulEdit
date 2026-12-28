#!/usr/bin/env python3
"""Puts built libraries, manifest and language files into packages below dist/, those of the checks
below target/checks/dist/.

usage: bundle.py soul | wasm <packer> | verify
"""

import json
import os
import pathlib
import subprocess
import sys
import tempfile
import tomllib
import zipfile

from project import ID, PLUGIN, ROOT, TARGET, VERSION, WASM_MANIFEST, WASM_WAITS, run

PROFILE = os.environ.get("PROFILE", "release")
# What the checks build is not for use and must not take the place of a release package.
DIST = TARGET / PROFILE / "dist" if PROFILE == "checks" else ROOT / "dist"
SOUL = DIST / f"{ID}.soul"
WASM = DIST / f"{ID}.wasm"


def manifest(name):
    return (PLUGIN / "package" / name).read_text().replace("@version@", VERSION)


def languages():
    """One file per language, merged from all <locale>.json below lang/."""
    merged = {}
    for file in sorted((PLUGIN / "lang").rglob("*.json")):
        texts = merged.setdefault(file.stem, {})
        for key, text in json.loads(file.read_text()).items():
            if key in texts:
                sys.exit(f"{file.relative_to(ROOT)}: {key} exists in another area")
            texts[key] = text
    return {
        f"{locale}.json": json.dumps(texts, ensure_ascii=False, indent=1, sort_keys=True)
        for locale, texts in merged.items()
    }


def soul():
    host = next(l.split()[1] for l in run("rustc", "-vV").splitlines() if l.startswith("host:"))
    name = tomllib.loads(manifest("plugin.toml"))["library"]
    file = f"{name}.dll" if "windows" in host else f"lib{name}.{'dylib' if 'apple' in host else 'so'}"
    entries = {"plugin.toml": manifest("plugin.toml"), "LICENSE": (ROOT / "LICENSE").read_text()}
    entries |= {f"lang/{name}": text for name, text in languages().items()}
    entries[f"native/{host}/{file}"] = (TARGET / PROFILE / file).read_bytes()
    DIST.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(SOUL, "w", zipfile.ZIP_DEFLATED) as package:
        for path, content in entries.items():
            # A fixed date: the same content gives the same package.
            package.writestr(zipfile.ZipInfo(path), content, zipfile.ZIP_DEFLATED)


def wasm(packer):
    library = TARGET / "wasm/wasm32-wasip2" / PROFILE / f"{ID.replace('-', '_')}.wasm"
    DIST.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        folder = pathlib.Path(folder)
        (folder / "wasm-plugin.toml").write_text(manifest("wasm-plugin.toml"))
        (folder / "lang").mkdir()
        for name, text in languages().items():
            (folder / "lang" / name).write_text(text)
        subprocess.run(
            [packer, "pack", library, "--manifest", folder / "wasm-plugin.toml", "-o", WASM], check=True
        )


def verify():
    with zipfile.ZipFile(SOUL) as package:
        names = package.namelist()
        described = tomllib.loads(package.read("plugin.toml").decode())
        for name in ["LICENSE", *(f"lang/{name}" for name in languages())]:
            if name not in names:
                sys.exit(f"{SOUL.name} lacks {name}")
    if (described["id"], described["version"]) != (ID, VERSION):
        sys.exit(f"{SOUL.name} says it is {described['id']} {described['version']}")
    if not any(name.startswith("native/") for name in names):
        sys.exit(f"{SOUL.name} holds no library")
    if WASM_MANIFEST.is_file() and not WASM_WAITS and WASM.read_bytes()[:4] != b"\0asm":
        sys.exit(f"{WASM.name} is no WebAssembly file")


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["soul"]:
            soul()
        case ["wasm", packer]:
            wasm(packer)
        case ["verify"]:
            verify()
        case _:
            sys.exit(__doc__)
