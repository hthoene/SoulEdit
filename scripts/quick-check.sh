#!/usr/bin/env bash
# The check before every push: conventions, formatting and licences first, since they take a
# moment, then clippy for both builds, then the tests of the crates the change can affect.
# Exits non-zero on failure. scripts/check.sh checks everything.
set -uo pipefail
. "$(dirname "$0")/env.sh"

pids=()
step "conventions" python3 scripts/lint.py & pids+=($!)
step "formatting" cargo fmt --all -- --check & pids+=($!)
step "licences and sources" cargo deny --locked check licenses bans sources & pids+=($!)
all "${pids[@]}" || exit 1

mapfile -t packages < <(python3 scripts/project.py affected) || exit 1
tests() { [ $# = 0 ] || cargo test --locked "${@/#/--package=}"; }

pids=()
step "clippy for WASM" wasm clippy -- -D warnings & pids+=($!)
{
    step "clippy" cargo clippy --locked --workspace --all-targets -- -D warnings &&
        step "tests of ${packages[*]:-nothing}" tests "${packages[@]}"
} & pids+=($!)
all "${pids[@]}"
