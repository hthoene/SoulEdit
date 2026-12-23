#!/usr/bin/env bash
# Builds the packages from the same code: dist/<id>.soul (native, for this system) and
# dist/<id>.wasm (every system). With --native or --wasm only one of them.
set -uo pipefail
. "$(dirname "$0")/env.sh"

# The packer of the same soulshale-wasm commit as the guest in Cargo.lock, built once.
# A debug build: it is ready sooner, and packing takes no time.
packer() {
    local rev root
    rev=$(python3 scripts/project.py wasm-rev) || return 1
    root=${XDG_CACHE_HOME:-$HOME/.cache}/soulshale-plugin-tools/$rev
    PACKER=$root/bin/soulshale-wasm
    [ -x "$PACKER" ] || CARGO_TARGET_DIR=$TARGET/tools cargo install --debug --locked --root "$root" \
        --git https://github.com/hthoene/soulshale-wasm --rev "$rev" soulshale-wasm-pack
}

native() {
    cargo build --release --locked -p "$ID" && python3 scripts/bundle.py soul
}

component() {
    packer && wasm build --release && python3 scripts/bundle.py wasm "$PACKER"
}

case ${1:-} in
--native) step "dist/$ID.soul" native ;;
--wasm) step "dist/$ID.wasm" component ;;
"")
    step "dist/$ID.soul" native & pids=($!)
    step "dist/$ID.wasm" component & pids+=($!)
    all "${pids[@]}"
    ;;
*)
    echo "usage: $0 [--native | --wasm]" >&2
    exit 2
    ;;
esac
