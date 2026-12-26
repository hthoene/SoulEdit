#!/usr/bin/env bash
# The check before every push: conventions, formatting and licences first, since they take a
# moment, then side by side clippy for both builds, the tests of the crates the change can affect
# and the documentation. Exits non-zero on failure. scripts/check.sh checks everything.
set -uo pipefail
. "$(dirname "$0")/env.sh"

pids=()
step "conventions" python3 scripts/lint.py & pids+=($!)
step "formatting" cargo fmt --all -- --check & pids+=($!)
step "licences and sources" cargo deny --locked check licenses bans sources & pids+=($!)
all "${pids[@]}" || exit 1

mapfile -t packages < <(python3 scripts/project.py affected) || exit 1
# What cargo test runs, with the examples in the documentation beside the rest. They are always those
# of all crates: cargo refuses a selection without any, and there are few.
tests() {
    [ $# = 0 ] && return
    local pids=()
    cargo test --locked "${@/#/--package=}" --lib --bins --tests --examples & pids+=($!)
    cargo test --locked --workspace --doc & pids+=($!)
    all "${pids[@]}"
}

# Beside clippy's results, which it can use.
documentation() {
    CARGO_TARGET_DIR=$TARGET/clippy RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
}

pids=()
# With the example of souledit-world, a plugin that uses the engine without SoulEdit, and with
# examples/arena, one that gives SoulEdit orders.
if python3 scripts/project.py wasm-waits; then
    echo "--  clippy for WASM: Cargo.toml says that there is no guest for this SDK yet"
else
    step "clippy for WASM" wasm clippy -p souledit -p souledit-world -p arena --lib --examples -- -D warnings & pids+=($!)
fi
{
    step "clippy" lint --workspace --all-targets &&
        step "documentation" documentation
} & pids+=($!)
step "tests of ${packages[*]:-nothing}" tests "${packages[@]}" & pids+=($!)
all "${pids[@]}"
