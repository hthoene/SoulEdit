#!/usr/bin/env bash
# The full check: everything of scripts/quick-check.sh for the whole workspace, known security
# holes, and both packages. Exits non-zero on failure.
set -uo pipefail
. "$(dirname "$0")/env.sh"

CHECK_ALL=1 scripts/quick-check.sh || exit 1
# A hole published today is no fault of the change at hand, so it is shown and does not fail.
step "security advisories" cargo deny --locked check advisories ||
    echo "warning: see the advisories above"
scripts/package.sh || exit 1
step "content of the packages" python3 scripts/bundle.py verify
