#!/usr/bin/env bash
# Speed of the core, then tick time and peak memory of a server with the plugin. The arguments
# are console commands to measure on the server.
set -euo pipefail
. "$(dirname "$0")/env.sh"

cargo bench --locked --workspace --benches
python3 scripts/server.py measure "${@:-$(python3 scripts/project.py id) version}"
