#!/usr/bin/env bash
# Build the release binary and pack the dist artifact:
#   macOS   -> dist/SimpleChess-<FULL>-<platform>.dmg containing SimpleChess.app
#   elsewhere -> dist/SimpleChess-<FULL>-<platform>.tar.gz (bare binary)
# Local platform only (AGENTS.md §Tags & releases). No version bump here:
# the version comes from src/version.rs (single source).
set -euo pipefail

cd "$(dirname "$0")/.."

export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/simplechess-target}"

MAJOR="$(sed -n 's/.*pub const MAJOR: u32 = \([0-9][0-9]*\).*/\1/p' src/version.rs | head -1)"
MINOR="$(sed -n 's/.*pub const MINOR: u32 = \([0-9][0-9]*\).*/\1/p' src/version.rs | head -1)"
PATCH="$(sed -n 's/.*pub const PATCH: u32 = \([0-9][0-9]*\).*/\1/p' src/version.rs | head -1)"
if [ -z "$MAJOR" ] || [ -z "$MINOR" ] || [ -z "$PATCH" ]; then
    echo "error: cannot read MAJOR/MINOR/PATCH from src/version.rs" >&2
    exit 1
fi
VERSION_XYZ="${MAJOR}.${MINOR}.${PATCH}"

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

# build.rs incremented build-counter.txt during the build above; the
# artifact stamp is X.Y.Z plus that counter value (= the binary's FULL).
BUILD_NUM="$(tr -d '[:space:]' < build-counter.txt)"
case "$BUILD_NUM" in
    ''|*[!0-9]*) echo "error: cannot read build counter from build-counter.txt" >&2; exit 1 ;;
esac
VERSION="${VERSION_XYZ}.${BUILD_NUM}"

mkdir -p dist

if [ "$OS" = "macos" ]; then
    # Stage a minimal .app bundle (binary + Info.plist), then wrap it in
    # a compressed disk image. Unsigned local build: fine for own use;
    # downloaded copies may need the usual Gatekeeper right-click Open.
    STAGE="$(mktemp -d)"
    trap 'rm -rf "$STAGE"' EXIT
    APP="$STAGE/SimpleChess.app"
    mkdir -p "$APP/Contents/MacOS"
    cp "$BIN" "$APP/Contents/MacOS/simplechess"
    chmod +x "$APP/Contents/MacOS/simplechess"
    cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>simplechess</string>
    <key>CFBundleIdentifier</key>
    <string>org.elenafrancesco.simplechess</string>
    <key>CFBundleName</key>
    <string>SimpleChess</string>
    <key>CFBundleDisplayName</key>
    <string>SimpleChess</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION_XYZ</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF
    OUT="dist/SimpleChess-${VERSION}-${PLATFORM}.dmg"
    rm -f "$OUT" "dist/SimpleChess-${VERSION}-${PLATFORM}.tar.gz"
    hdiutil create -volname "SimpleChess" -srcfolder "$STAGE" -ov -format UDZO "$OUT"
    echo "wrote $OUT"
    hdiutil verify "$OUT" > /dev/null && echo "dmg verified"
    hdiutil imageinfo "$OUT" | sed -n 's/^Format Description: //p'
else
    OUT="dist/SimpleChess-${VERSION}-${PLATFORM}.tar.gz"
    tar -czf "$OUT" -C "$(dirname "$BIN")" "$(basename "$BIN")"
    echo "wrote $OUT"
    tar -tzf "$OUT"
fi

# Keep only the last 2 artifact versions in dist/ (owner rule): newest
# first by mtime, delete the rest.
count=0
for f in $(ls -t dist/SimpleChess-* 2>/dev/null); do
    count=$((count + 1))
    if [ "$count" -gt 2 ]; then
        rm -f "$f"
        echo "pruned $f (keeping last 2 artifacts)"
    fi
done
