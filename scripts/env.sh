# Sourced by the other scripts: finds the toolchain and shares compiled crates where it can.
# shellcheck shell=bash
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
command -v cargo >/dev/null || PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
if [ -z "${RUSTC_WRAPPER+set}" ] && command -v sccache >/dev/null; then
    export RUSTC_WRAPPER=sccache
fi
# No variable CARGO_... may be set here for all calls: sccache has their values in its key, so nothing
# would be shared with a plain cargo call.

# Two cargo calls that start side by side would both try to create it.
TARGET=${CARGO_TARGET_DIR:-target}
mkdir -p "$TARGET"

# The compiler cache takes no incremental build. A target directory without an earlier one has nothing to
# go on from, so there everything is built for the cache: the next check finds it, and a changed file
# that is no code compiles nothing again. This is no variable, for the reason above, and comes after the
# command, since clippy and xwin hand on only what they find there.
if ! compgen -G "$TARGET/debug/incremental/*" >/dev/null; then
    cargo() {
        local words=1
        [ "${1:-}" != xwin ] || words=2
        case ${!words:-} in
        build | check | clippy | doc | test)
            command cargo "${@:1:words}" --config profile.dev.incremental=false "${@:words+1}"
            ;;
        *) command cargo "$@" ;;
        esac
    }
fi

# A build container often has many processors and little memory, and a compiler that does not fit is
# killed. So all cargo calls share one pool of jobs, sized by the memory: 256 MiB for each, and 1 GiB
# for the first job of the calls, which needs no place in the pool. Everything side by side takes up
# to 5 GiB; with less, the steps take turns.
if [[ ${MAKEFLAGS:-} != *--jobserver-auth=* ]]; then
    jobs=$(nproc)
    limit=$(cat /sys/fs/cgroup/memory.max 2>/dev/null)
    if [[ $limit =~ ^[0-9]+$ ]]; then
        fitting=$(((limit >> 28) - 4))
        fitting=$((fitting < 2 ? 2 : fitting))
        jobs=$((fitting < jobs ? fitting : jobs))
        ((limit >> 30 >= 5)) || export TAKE_TURNS=$TARGET/.turn
    fi
    # The pipe loses its name at once, so nothing is left behind; the calls inherit it.
    pool=$(mktemp -u)
    mkfifo "$pool" && exec {JOBS}<>"$pool" && rm "$pool" &&
        printf "%${jobs}s" "" >&"$JOBS" &&
        export MAKEFLAGS="-j --jobserver-auth=$JOBS,$JOBS"
fi

# Target directories of their own let clippy and the WASM build run beside the native one.
lint() { CARGO_TARGET_DIR=$TARGET/clippy cargo clippy --locked "$@" -- -D warnings; }
wasm() { CARGO_TARGET_DIR=$TARGET/wasm cargo "$1" --locked --target wasm32-wasip2 "${@:2}"; }

# Runs a command and prints its name and time; its output only when it fails.
step() {
    local name=$1 start log status=0 turn
    shift
    log=$(mktemp)
    exec {turn}>"${TAKE_TURNS:-/dev/null}"
    [ -z "${TAKE_TURNS:-}" ] || flock "$turn"
    start=$SECONDS
    "$@" >"$log" 2>&1 {turn}>&- || status=$?
    exec {turn}>&-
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
