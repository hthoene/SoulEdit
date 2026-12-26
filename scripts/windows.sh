# Sourced after env.sh by check.sh and release.sh: what it takes to build for Windows on Linux.
# shellcheck shell=bash
WINDOWS=x86_64-pc-windows-msvc
XWIN=0.24.2
TOOLS=${XDG_CACHE_HOME:-$HOME/.cache}/soulshale-plugin-tools/release
export PATH=$TOOLS/bin:$PATH

tool() {
    [ -x "$TOOLS/bin/$1" ] || CARGO_TARGET_DIR=$TARGET/tools-$1 cargo install --debug --locked \
        --root "$TOOLS" --version "$2" "$1" "${@:3}"
}

zig() {
    [ -d "$TOOLS/zig/ziglang" ] ||
        python3 -m pip install --quiet --no-deps --target "$TOOLS/zig" ziglang==0.14.1
}

# Crates with C in them ask for clang-cl and llvm-ar when they are built for Windows. Both are in zig.
clang() {
    local at=$TOOLS/zig/ziglang
    program clang-cl "\"$at/zig\" clang --driver-mode=cl -Xclang -internal-isystem -Xclang \"$at/lib/include\"" &&
        program llvm-ar "\"$at/zig\" ar"
}
# Put in place at once: a build in another folder may be calling it.
program() {
    mkdir -p "$TOOLS/bin" && printf '#!/bin/sh\nexec %s "$@"\n' "$2" >"$TOOLS/bin/$1.$$" &&
        chmod +x "$TOOLS/bin/$1.$$" && mv "$TOOLS/bin/$1.$$" "$TOOLS/bin/$1"
}

# With the C runtime in the library, so that nobody has to install it.
windows() {
    CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static" \
        CARGO_TARGET_DIR=$TARGET/windows \
        cargo xwin "$1" --locked --target "$WINDOWS" "${@:2}"
}

# Only types, without linking. A plugin with all it is made of, as in its release; what runs on Linux
# only, such as a service in a container, is not in it. A library is shipped as a whole.
check_windows() {
    local crates=(crates/*)
    crates=("${crates[@]#crates/}")
    [ ! -d package ] || crates=("$(python3 scripts/project.py id)")
    { rustup target list --installed | grep -qx "$WINDOWS" || rustup target add "$WINDOWS"; } &&
        tool cargo-xwin "$XWIN" && zig && clang &&
        windows check "${crates[@]/#/--package=}"
}
