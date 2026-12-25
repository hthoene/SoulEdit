#!/usr/bin/env bash
# Builds everything of a release into dist/release/: <id>.soul with the native libraries of all
# systems, <id>.wasm, the licences of what is in them, checksums and the notes from CHANGELOG.md.
# With `wasm = false` below [workspace.metadata.release] in Cargo.toml the WASM build is only checked;
# without a wasm-plugin.toml there is none.
# Runs on Linux and fetches the tools it needs. With --publish it then makes the GitHub release
# v<version> from the commit that is checked out, which has to be the main branch as it is on GitHub,
# or the branch release-<version> if main has gone on. PROFILE=trial builds much faster, to try the
# script out.
set -uo pipefail
. "$(dirname "$0")/env.sh"
export PROFILE=${PROFILE:-release}
ID=$(python3 scripts/project.py id) || exit 1
VERSION=$(python3 scripts/release.py version) || exit 1
OUT=dist/release

# The systems Soulshale loads native plugins on. glibc 2.28 is the oldest it runs with.
ZIG_TARGETS=(
    x86_64-unknown-linux-gnu.2.28 aarch64-unknown-linux-gnu.2.28
    x86_64-apple-darwin aarch64-apple-darwin
)
WINDOWS=x86_64-pc-windows-msvc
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
    mkdir -p "$TOOLS/bin"
    printf '#!/bin/sh\nexec "%s" clang --driver-mode=cl -Xclang -internal-isystem -Xclang "%s" "$@"\n' \
        "$at/zig" "$at/lib/include" >"$TOOLS/bin/clang-cl" &&
        printf '#!/bin/sh\nexec "%s" ar "$@"\n' "$at/zig" >"$TOOLS/bin/llvm-ar" &&
        chmod +x "$TOOLS/bin/clang-cl" "$TOOLS/bin/llvm-ar"
}

# What crates call of the frameworks of macOS. Apple's SDK may not be passed on, and a linker only has
# to know the names: the system brings the frameworks. A missing one ends the build, so add it here.
FRAMEWORKS=$TOOLS/macos/System/Library/Frameworks
framework() {
    local at=$FRAMEWORKS/$1.framework names
    names=$(printf ', _%s' "${@:2}")
    mkdir -p "$at" && cat >"$at/$1.tbd" <<END
--- !tapi-tbd
tbd-version: 4
targets: [ x86_64-macos, arm64-macos ]
install-name: '/System/Library/Frameworks/$1.framework/Versions/A/$1'
exports:
  - targets: [ x86_64-macos, arm64-macos ]
    symbols: [ ${names:2} ]
...
END
}
frameworks() {
    # The time zone of the system.
    framework CoreFoundation CFRelease CFStringGetBytes CFStringGetCStringPtr CFStringGetLength \
        CFTimeZoneCopySystem CFTimeZoneGetName CFTimeZoneResetSystem
}

targets() { rustup target add "${ZIG_TARGETS[@]%.2.28}" "$WINDOWS"; }

# A library for macOS names itself, by default with the folder it was built in.
unix() {
    local name="-C link-arg=-Wl,-install_name,@rpath/lib$ID.dylib"
    # Not with SDKROOT: zig would look for all libraries below it and no longer find its own iconv.
    name+=" -C link-arg=-F$FRAMEWORKS"
    CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS=$name CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS=$name \
        CARGO_ZIGBUILD_ZIG_PATH=$TOOLS/zig/ziglang/zig CARGO_TARGET_DIR=$TARGET/all \
        cargo zigbuild --locked --profile "$PROFILE" -p "$ID" "${ZIG_TARGETS[@]/#/--target=}"
}

# With the C runtime in the library, so that nobody has to install it.
windows() {
    CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static" \
        CARGO_TARGET_DIR=$TARGET/windows \
        cargo xwin build --locked --profile "$PROFILE" -p "$ID" --target "$WINDOWS"
}

# What can be told before the long build.
may_publish() {
    [ "$PROFILE" = release ] || { echo "PROFILE=$PROFILE is no release"; return 1; }
    [ -z "$(git status --porcelain)" ] || { echo "there are uncommitted changes"; return 1; }
    git ls-remote origin refs/heads/main "refs/heads/release-$VERSION" | grep -q "^$(git rev-parse HEAD)" ||
        { echo "this is neither main nor release-$VERSION as it is on GitHub"; return 1; }
    [ -z "$(git ls-remote origin "refs/tags/v$VERSION")" ] ||
        { echo "v$VERSION exists already"; return 1; }
    gh auth status
}

publish() {
    local files
    mapfile -t files < <(python3 scripts/release.py files)
    gh release create "v$VERSION" --target "$(git rev-parse HEAD)" \
        --title "$(python3 scripts/release.py title)" --notes-file "$OUT/NOTES.md" \
        "${files[@]}"
}

case ${1:-} in
--publish) step "ready to publish v$VERSION" may_publish || exit 1 ;;
"") ;;
*)
    echo "usage: $0 [--publish]" >&2
    exit 2
    ;;
esac

rm -rf "$OUT"
mkdir -p "$OUT"
step "notes" python3 scripts/release.py notes || exit 1

pids=()
step "cargo-zigbuild" tool cargo-zigbuild 0.24.1 & pids+=($!)
step "cargo-xwin" tool cargo-xwin 0.24.2 & pids+=($!)
step "cargo-about" tool cargo-about 0.9.3 --features cli & pids+=($!)
step "zig" zig & pids+=($!)
step "clang" clang & pids+=($!)
step "targets" targets & pids+=($!)
step "frameworks" frameworks & pids+=($!)
all "${pids[@]}" || exit 1

pids=()
step "licences" python3 scripts/release.py licences & pids+=($!)
step "Linux and macOS" unix & pids+=($!)
step "Windows" windows & pids+=($!)
[[ $(python3 scripts/project.py builds) != *wasm* ]] || { scripts/package.sh --wasm & pids+=($!); }
all "${pids[@]}" || exit 1

step "$OUT" python3 scripts/release.py pack || exit 1
if [ "${1:-}" = --publish ]; then
    step "v$VERSION on GitHub" publish || exit 1
fi
