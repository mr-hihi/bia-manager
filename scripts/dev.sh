#!/usr/bin/env bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
cd "$(dirname "$0")/.."

bash scripts/build-web.sh
exec cargo run -p bia-server -- --no-browser "$@"
