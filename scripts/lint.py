#!/usr/bin/env python3
"""The conventions no other tool checks (docs/CONVENTIONS.md). Prints every violation."""

import re
import sys
import tomllib

from project import ID, LOCKED, ROOT, run

MAX_LINES = 1500
NATIVE_TARGETS = [
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
]
# Traces of code, texts or data that is not ours.
FOREIGN = re.compile(
    r"com\.sk89q|com\.fastasyncworldedit|com\.plotsquared|net\.minecraft\.|org\.bukkit"
    r"|GNU (Lesser |Affero )?General Public License|\b(ported|copied|translated|adapted) from\b",
    re.IGNORECASE,
)
FOREIGN_FILES = (".java", ".class", ".jar", ".kt")

problems = []


def problem(where, what):
    problems.append(f"{where}: {what}")


def check_source(path, text):
    lines = text.splitlines()
    if len(lines) > MAX_LINES:
        problem(path, f"{len(lines)} lines, at most {MAX_LINES}")
    in_exec = "/common/exec/" in path
    in_common = "/common/" in path
    for number, line in enumerate(lines, 1):
        where = f"{path}:{number}"
        if re.search(r"target_arch|target_family|wasm32|cfg.*\bwasi\b", line) and not in_exec:
            problem(where, "only common/exec may depend on the target")
        if re.match(r"\s*#!\[(allow|expect)", line):
            problem(where, "allow lints at the smallest place, not for a whole file")
        if in_common:
            # The common part of another crate of this workspace is common too.
            rest = re.sub(rf"\b{ID}_\w+::common\b", "", line)
            if ID in rest.lower():
                problem(where, "files below common/ do not know the plugin")
            if re.search(r"\bcrate::(?!common\b|Command\b)", rest):
                problem(where, "files below common/ import only common and outside crates")


def check_files():
    listed = run("git", "ls-files", "--cached", "--others", "--exclude-standard").splitlines()
    for path in listed:
        file = ROOT / path
        if path.endswith(FOREIGN_FILES):
            problem(path, "no Java code or archives in this repository")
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
    for manifest in sorted(ROOT.glob("crates/*/Cargo.toml")):
        crate = tomllib.loads(manifest.read_text())
        where = manifest.relative_to(ROOT)
        if crate.get("lints") != {"workspace": True}:
            problem(where, "needs `[lints] workspace = true`")
        if crate["package"].get("license") != {"workspace": True}:
            problem(where, "needs `license.workspace = true`")
        if crate["package"]["name"] in (f"{ID}-core", f"{ID}-commands"):
            if "#![forbid(unsafe_code)]" not in (manifest.parent / "src/lib.rs").read_text():
                problem(where, "core and commands declare `#![forbid(unsafe_code)]`")
    if tomllib.loads((ROOT / "package/wasm-plugin.toml").read_text())["id"] != ID:
        problem("package/wasm-plugin.toml", "another id than package/plugin.toml")
    abi = [p["source"] for p in LOCKED if p["name"] == "soulshale-abi"]
    if len(abi) != 1:
        problem("Cargo.lock", f"SDK and WASM guest name different Soulshale commits: {abi}")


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


check_files()
check_manifests()
check_native_tree()
print("\n".join(problems))
sys.exit(bool(problems))
