#!/usr/bin/env bash
# Speed of the core, then speed, tick time and memory of a server with the plugin. The arguments go
# to scripts/bench.py.
set -euo pipefail
. "$(dirname "$0")/env.sh"

cargo bench --locked --workspace --benches
python3 scripts/bench.py "$@"
