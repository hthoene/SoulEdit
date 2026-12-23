# Sourced by the other scripts: finds the toolchain and shares compiled crates where it can.
# shellcheck shell=bash
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
command -v cargo >/dev/null || PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
if [ -z "${RUSTC_WRAPPER+set}" ] && command -v sccache >/dev/null; then
    export RUSTC_WRAPPER=sccache
fi
export CARGO_TERM_COLOR=${CARGO_TERM_COLOR:-auto}
ID=$(python3 scripts/project.py id)

# Two cargo calls that start side by side would both try to create it.
TARGET=${CARGO_TARGET_DIR:-target}
mkdir -p "$TARGET"

# Target directories of their own let clippy and the WASM build run beside the native one.
lint() { CARGO_TARGET_DIR=$TARGET/clippy cargo clippy --locked "$@" -- -D warnings; }
wasm() { CARGO_TARGET_DIR=$TARGET/wasm cargo "$1" --locked --target wasm32-wasip2 -p "$ID" "${@:2}"; }

# Runs a command and prints its name and time; its output only when it fails.
step() {
    local name=$1 start=$SECONDS log status=0
    shift
    log=$(mktemp)
    "$@" >"$log" 2>&1 || status=$?
    [ "$status" = 0 ] || cat "$log"
    rm -f "$log"
    echo "$([ "$status" = 0 ] && echo ok || echo FAILED)  $name ($((SECONDS - start)) s)"
    return "$status"
}

# Waits for the background steps given by process id; fails if one of them failed.
all() {
    local failed=0 pid
    for pid in "$@"; do wait "$pid" || failed=1; done
    return "$failed"
}
