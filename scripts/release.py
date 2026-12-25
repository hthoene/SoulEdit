#!/usr/bin/env python3
"""The contents of a release, for release.sh: what is put into dist/release/.

usage: release.py version | title | notes | licences | pack | files
"""

import hashlib
import json
import pathlib
import re
import sys
import tempfile
import tomllib
import zipfile

from bundle import DIST, PROFILE, WASM, languages, manifest
from project import ID, ROOT, TARGET, VERSION, WASM_MANIFEST, run

OUT = DIST / "release"
LICENCES = OUT / "THIRD-PARTY-LICENSES"
# Each system with the folder it is built in and how its library begins: the format and, at the
# given place, the processor.
SYSTEMS = {
    "x86_64-unknown-linux-gnu": ("all", "lib{}.so", b"\x7fELF", 18, b"\x3e\x00"),
    "aarch64-unknown-linux-gnu": ("all", "lib{}.so", b"\x7fELF", 18, b"\xb7\x00"),
    "x86_64-apple-darwin": ("all", "lib{}.dylib", b"\xcf\xfa\xed\xfe", 4, b"\x07\x00\x00\x01"),
    "aarch64-apple-darwin": ("all", "lib{}.dylib", b"\xcf\xfa\xed\xfe", 4, b"\x0c\x00\x00\x01"),
    "x86_64-pc-windows-msvc": ("windows", "{}.dll", b"MZ", None, b"PE\0\0\x64\x86"),
}
WORKSPACE = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]
REPOSITORY = WORKSPACE["package"]["repository"]
# A plugin can leave its WASM build out of releases.
HAS_WASM = WASM_MANIFEST.is_file() and WORKSPACE.get("metadata", {}).get("release", {}).get("wasm", True)
PACKAGES = [f"{ID}.soul", f"{ID}.wasm"] if HAS_WASM else [f"{ID}.soul"]
SUMS = OUT / "SHA256SUMS"


def title():
    return f"{tomllib.loads(manifest('plugin.toml'))['name']} {VERSION}"


def notes():
    """The section of this version, with links that work outside of the repository."""
    changelog = (ROOT / "CHANGELOG.md").read_text()
    for section in re.split(r"^## ", changelog, flags=re.MULTILINE)[1:]:
        heading, _, text = section.partition("\n")
        if heading.split()[:1] == [VERSION]:
            there = f"{REPOSITORY}/blob/v{VERSION}/"
            text = re.sub(r"\]\((?!\w+:|#)", f"]({there}", text.strip())
            (OUT / "NOTES.md").write_text(text + "\n")
            return
    sys.exit(f"CHANGELOG.md has no section {VERSION}")


def licences():
    """The licences and notices of all crates in the packages. One that deny.toml does not allow
    stops the release."""
    config = {
        "accepted": tomllib.loads((ROOT / "deny.toml").read_text())["licenses"]["allow"],
        "targets": [*SYSTEMS, "wasm32-wasip2"] if HAS_WASM else [*SYSTEMS],
        "ignore-build-dependencies": True,
        "ignore-dev-dependencies": True,
    }
    manifest_path = ROOT / "crates" / ID / "Cargo.toml"
    with tempfile.TemporaryDirectory() as folder:
        file = pathlib.Path(folder) / "about.toml"
        file.write_text("".join(f"{key} = {json.dumps(value)}\n" for key, value in config.items()))
        about = ["cargo", "about", "generate", "--format=json", "--fail", "--locked"]
        found = json.loads(run(*about, "-c", str(file), "-m", str(manifest_path)))
    metadata = json.loads(run("cargo", "metadata", "--locked", "--no-deps", "--format-version=1"))
    own = {p["name"] for p in metadata["packages"]}
    crates = sorted(
        (c["package"]["name"], c["package"]["version"], c["license"], c["package"]["repository"])
        for c in found["crates"]
        if c["package"]["name"] not in own
    )
    lines = [
        f"{name} {version} ({licence})\n    {where or f'https://crates.io/crates/{name}'}"
        for name, version, licence, where in crates
    ]
    lines.append("Rust standard library (MIT OR Apache-2.0)\n    https://github.com/rust-lang/rust")
    if HAS_WASM:
        lines.append(f"wasi-libc, only in {ID}.wasm\n    https://github.com/WebAssembly/wasi-libc")
    texts = {}
    for licence in found["licenses"]:
        users = {
            f"{u['crate']['name']} {u['crate']['version']}"
            for u in licence["used_by"]
            if u["crate"]["name"] not in own
        }
        if users:
            same = texts.setdefault(" ".join(licence["text"].split()), (licence, set()))
            same[1].update(users)
    parts = [
        f"What is in {' and '.join(PACKAGES)} besides {ID} itself, with its licences.\n"
        "The standard library of Rust is used under the Apache License 2.0, whose text is below.",
        "\n".join(lines),
    ]
    for licence, users in sorted(texts.values(), key=lambda t: (t[0]["id"], sorted(t[1]))):
        parts.append(f"{licence['id']}: {', '.join(sorted(users))}\n\n{licence['text'].strip()}")
    if HAS_WASM:
        parts.append((ROOT / "scripts/licences/wasi-libc.txt").read_text().strip())
    LICENCES.write_text(f"\n\n{'=' * 79}\n\n".join(parts) + "\n")


def library(system):
    folder, file, magic, at, processor = SYSTEMS[system]
    file = file.format(tomllib.loads(manifest("plugin.toml"))["library"])
    path = TARGET / folder / system / PROFILE / file
    content = path.read_bytes()
    if at is None:
        at = int.from_bytes(content[0x3C:0x40], "little")
    if not content.startswith(magic) or content[at : at + len(processor)] != processor:
        sys.exit(f"{path} is no library for {system}")
    return f"native/{system}/{file}", content


def pack():
    entries = {
        "plugin.toml": manifest("plugin.toml"),
        "LICENSE": (ROOT / "LICENSE").read_text(),
        LICENCES.name: LICENCES.read_text(),
    }
    entries |= {f"lang/{name}": text for name, text in languages().items()}
    entries |= dict(library(system) for system in SYSTEMS)
    with zipfile.ZipFile(OUT / f"{ID}.soul", "w", zipfile.ZIP_DEFLATED) as package:
        for path, content in entries.items():
            # A fixed date: the same content gives the same package.
            package.writestr(zipfile.ZipInfo(path), content, zipfile.ZIP_DEFLATED)
    if HAS_WASM:
        (OUT / f"{ID}.wasm").write_bytes(WASM.read_bytes())
    files = [*PACKAGES, LICENCES.name]
    sums = [f"{hashlib.sha256((OUT / file).read_bytes()).hexdigest()}  {file}\n" for file in files]
    SUMS.write_text("".join(sums))


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["version"]:
            print(VERSION, end="")
        case ["title"]:
            print(title(), end="")
        case ["notes"]:
            notes()
        case ["licences"]:
            licences()
        case ["pack"]:
            pack()
        case ["files"]:
            print(*(OUT / name for name in [*PACKAGES, LICENCES.name, SUMS.name]), sep="\n")
        case _:
            sys.exit(__doc__)
