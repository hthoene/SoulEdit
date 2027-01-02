#!/usr/bin/env bash
# Builds everything of a release into dist/release/: <id>.soul with the native libraries of all
# systems, <id>.wasm, the licences of what is in them, checksums and the notes from CHANGELOG.md.
# With `wasm = false` below [workspace.metadata.release] in Cargo.toml the WASM build is only checked;
# without a wasm-plugin.toml there is none.
# Runs on Linux and fetches the tools it needs. With --publish it then makes the GitHub release
# v<version> from the commit that is checked out, which has to be the main branch as it is on GitHub,
# or the branch release-<version> if main has gone on. PROFILE=trial builds much faster, to try the
# script out.
#
# With --crates it does something else, and only that: it puts the crates of this repository that may
# be published onto crates.io, in the order they need each other, with the token in
# CARGO_REGISTRY_TOKEN. What is there stays for ever: a version can be yanked, not changed or deleted.
set -uo pipefail
. "$(dirname "$0")/env.sh"
. scripts/windows.sh
export PROFILE=${PROFILE:-release}
ID=$(python3 scripts/project.py id) || exit 1
VERSION=$(python3 scripts/release.py version) || exit 1
OUT=dist/release

# The systems Soulshale loads native plugins on. glibc 2.28 is the oldest it runs with.
ZIG_TARGETS=(
    x86_64-unknown-linux-gnu.2.28 aarch64-unknown-linux-gnu.2.28
    x86_64-apple-darwin aarch64-apple-darwin
)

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

# A library for macOS names itself, by default with the folder it was built in. Its name comes from a
# file, which only the linker reads: in the flags it would keep the compiler cache from sharing any crate
# between plugins, for Linux too.
unix() {
    local name="-C link-arg=@dist/install-name"
    echo "-Wl,-install_name,@rpath/lib$ID.dylib" >dist/install-name
    # Not with SDKROOT: zig would look for all libraries below it and no longer find its own iconv.
    name+=" -C link-arg=-F$FRAMEWORKS"
    CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS=$name CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS=$name \
        CARGO_ZIGBUILD_ZIG_PATH=$TOOLS/zig/ziglang/zig CARGO_TARGET_DIR=$TARGET/all \
        cargo zigbuild --locked --profile "$PROFILE" -p "$ID" "${ZIG_TARGETS[@]/#/--target=}"
}

# Whether this is what everybody can see on GitHub.
is_there() {
    [ -z "$(git status --porcelain)" ] || { echo "there are uncommitted changes"; return 1; }
    git ls-remote origin refs/heads/main "refs/heads/release-$VERSION" | grep -q "^$(git rev-parse HEAD)" ||
        { echo "this is neither main nor release-$VERSION as it is on GitHub"; return 1; }
}

# What can be told before the long build.
may_publish() {
    [ "$PROFILE" = release ] || { echo "PROFILE=$PROFILE is no release"; return 1; }
    is_there || return 1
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

# If the tag is there already, it has to name what is published. An annotated tag comes in two lines,
# the second with its commit.
may_publish_crates() {
    local tagged
    is_there || return 1
    tagged=$(git ls-remote origin "refs/tags/v$VERSION" "refs/tags/v$VERSION^{}" | tail -n 1 | cut -f 1)
    [[ -z $tagged || $tagged = $(git rev-parse HEAD) ]] ||
        { echo "v$VERSION is another commit"; return 1; }
    [ -n "${CARGO_REGISTRY_TOKEN:-}" ] || { echo "CARGO_REGISTRY_TOKEN is not set"; return 1; }
}

case ${1:-} in
--crates)
    step "ready to publish the crates of $VERSION" may_publish_crates || exit 1
    # Without the token: it runs the code of other crates.
    [ ! -x scripts/packed.sh ] || env -u CARGO_REGISTRY_TOKEN scripts/packed.sh || exit 1
    # If it stops halfway, `cargo publish --locked -p <crate>` goes on with those that are missing.
    step "crates of $VERSION on crates.io" cargo publish --workspace --locked --no-verify
    exit
    ;;
--publish) step "ready to publish v$VERSION" may_publish || exit 1 ;;
"") ;;
*)
    echo "usage: $0 [--publish | --crates]" >&2
    exit 2
    ;;
esac

rm -rf "$OUT"
mkdir -p "$OUT"
step "notes" python3 scripts/release.py notes || exit 1

pids=()
step "cargo-zigbuild" tool cargo-zigbuild 0.24.1 & pids+=($!)
step "cargo-xwin" tool cargo-xwin "$XWIN" & pids+=($!)
step "cargo-about" tool cargo-about 0.9.3 --features cli & pids+=($!)
step "zig" zig & pids+=($!)
step "clang" clang & pids+=($!)
step "targets" targets & pids+=($!)
step "frameworks" frameworks & pids+=($!)
all "${pids[@]}" || exit 1

pids=()
step "licences" python3 scripts/release.py licences & pids+=($!)
step "Linux and macOS" unix & pids+=($!)
step "Windows" windows build --profile "$PROFILE" -p "$ID" & pids+=($!)
[[ $(python3 scripts/project.py builds) != *wasm* ]] || { scripts/package.sh --wasm & pids+=($!); }
all "${pids[@]}" || exit 1

step "$OUT" python3 scripts/release.py pack || exit 1
if [ "${1:-}" = --publish ]; then
    step "v$VERSION on GitHub" publish || exit 1
fi
