#!/usr/bin/env bash
# The full check: everything of scripts/quick-check.sh for the whole workspace, known security
# holes, the types for Windows, and both packages. Exits non-zero on failure.
set -uo pipefail
. "$(dirname "$0")/env.sh"
. scripts/windows.sh
# The packages are ready much sooner than those of a release, from the same code.
export PROFILE=checks

# A hole published today is no fault of the change at hand, so it is shown and does not fail.
advisories() {
    step "security advisories" cargo deny --locked check advisories ||
        echo "warning: see the advisories above"
}

pids=()
CHECK_ALL=1 scripts/quick-check.sh & pids+=($!)
advisories & pids+=($!)
step "types for Windows" check_windows & pids+=($!)
scripts/package.sh & pids+=($!)
all "${pids[@]}" || exit 1
step "content of the packages" python3 scripts/bundle.py verify
