#!/usr/bin/env bash
# Build the release binary and pack dist/SimpleChess-<FULL>-<platform>.tar.gz.
# Local platform only (AGENTS.md §Tags & releases). No version bump here:
# the version comes from src/version.rs (single source).
set -euo pipefail

cd "$(dirname "$0")/.."

export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/simplechess-target}"

VERSION="$(sed -n 's/.*pub const FULL: &str = "\([^"]*\)".*/\1/p' src/version.rs | head -1)"
if [ -z "$VERSION" ]; then
    echo "error: cannot read FULL from src/version.rs" >&2
    exit 1
fi

OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
case "$OS" in
    darwin*) OS="macos" ;;
    linux*)  OS="linux" ;;
    mingw*|msys*|cygwin*) OS="windows" ;;
esac
ARCH="$(uname -m)"
PLATFORM="${OS}-${ARCH}"

cargo build --release
BIN="$CARGO_TARGET_DIR/release/simplechess"
if [ ! -f "$BIN" ]; then
    BIN="$CARGO_TARGET_DIR/release/simplechess.exe"
fi
if [ ! -f "$BIN" ]; then
    echo "error: release binary not found under $CARGO_TARGET_DIR/release" >&2
    exit 1
fi

mkdir -p dist
OUT="dist/SimpleChess-${VERSION}-${PLATFORM}.tar.gz"
tar -czf "$OUT" -C "$(dirname "$BIN")" "$(basename "$BIN")"
echo "wrote $OUT"
tar -tzf "$OUT"
