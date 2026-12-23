#!/usr/bin/env bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
cd "$(dirname "$0")/.."

cargo fmt --all --check
cargo clippy -p bia-core --all-targets -- -D warnings
cargo clippy -p bia-core --target wasm32-unknown-unknown -- -D warnings
cargo test -p bia-core
cargo clippy -p bia-web --all-targets -- -D warnings
cargo clippy -p bia-web --target wasm32-unknown-unknown -- -D warnings
cargo test -p bia-web
bash scripts/build-web.sh
cargo clippy -p bia-server --all-targets -- -D warnings
cargo test -p bia-server
