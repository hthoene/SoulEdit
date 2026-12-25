#!/usr/bin/env bash
# Builds the packages from the same code: dist/<id>.soul (native, for this system) and
# dist/<id>.wasm (every system). With --native or --wasm only one of them, and without a
# wasm-plugin.toml only the native one. PROFILE=trial builds
# them much faster, to try something out: never for a release or a measurement. Nor is that of
# PROFILE=checks, with which scripts/check.sh builds them; it goes to target/checks/dist/ instead.
set -uo pipefail
. "$(dirname "$0")/env.sh"
export PROFILE=${PROFILE:-release}
ID=$(python3 scripts/project.py id) || exit 1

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
    cargo build --profile "$PROFILE" --locked -p "$ID" && python3 scripts/bundle.py soul
}

component() {
    packer && wasm build --profile "$PROFILE" -p "$ID" && python3 scripts/bundle.py wasm "$PACKER"
}

case ${1:-} in
--native) step "$ID.soul ($PROFILE)" native ;;
--wasm) step "$ID.wasm ($PROFILE)" component ;;
"")
    step "$ID.soul ($PROFILE)" native & pids=($!)
    [[ $(python3 scripts/project.py builds) != *wasm* ]] ||
        { step "$ID.wasm ($PROFILE)" component & pids+=($!); }
    all "${pids[@]}"
    ;;
*)
    echo "usage: $0 [--native | --wasm]" >&2
    exit 2
    ;;
esac
