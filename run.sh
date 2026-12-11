#!/usr/bin/env bash
# SimpleChess launcher: release build or run only, no version bump, no publish.
# Usage:
#   ./run.sh                 open the window
#   ./run.sh --selfcheck     headless checks
#   ./run.sh --diag          per-engine bench
#   ./run.sh --match ember random --games 2 --depth 3
set -euo pipefail

cd "$(dirname "$0")"

export PATH="$HOME/.cargo/bin:$PATH"
# Repo lives on a NAS volume: build on local SSD scratch (AGENTS.md).
export CARGO_TARGET_DIR="${TMPDIR:-/tmp}/simplechess-target"

if ! command -v cargo >/dev/null 2>&1; then
    echo "error: cargo not found. Install Rust: https://rustup.rs" >&2
    exit 1
fi

exec cargo run --release -- "$@"
