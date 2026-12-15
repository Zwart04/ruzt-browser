#!/usr/bin/env bash
# Build a .deb for Ruzt Browser (linux x86_64). Used locally and in CI.
# Usage: packaging/build-deb.sh <version> <binary-path> <output-deb-path>
set -euo pipefail

VERSION="${1:-0.1.0}"
BINARY="${2:-target/release/ruzt-browser}"
OUT="${3:-dist/ruzt-browser_${VERSION}_amd64.deb}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

install -Dm755 "$BINARY" "$STAGE/usr/bin/ruzt-browser"
install -Dm644 "$ROOT/packaging/ruzt-browser.desktop" \
  "$STAGE/usr/share/applications/ruzt-browser.desktop"
install -Dm644 "$ROOT/assets/icon-512.png" \
  "$STAGE/usr/share/icons/hicolor/512x512/apps/ruzt-browser.png"
install -Dm644 "$ROOT/LICENSE" "$STAGE/usr/share/doc/ruzt-browser/LICENSE"

mkdir -p "$STAGE/DEBIAN"
cat > "$STAGE/DEBIAN/control" <<EOF
Package: ruzt-browser
Version: $VERSION
Section: web
Priority: optional
Architecture: amd64
Maintainer: Ruzt Browser contributors
Depends: libc6 (>= 2.39), libwebkit2gtk-4.1-0 (>= 2.38), libgtk-3-0t64 | libgtk-3-0, libsoup-3.0-0, libjavascriptcoregtk-4.1-0, libdbus-1-3
Recommends: gstreamer1.0-libav, gstreamer1.0-plugins-good
Description: Ultra-lightweight privacy-first browser
 Ruzt is a small native shell around the system WebKit engine with a
 shared Rust core: lazy tabs, adaptive memory management, a downloads
 manager with torrent support, and desktop extensions.
EOF

mkdir -p "$(dirname "$OUT")"
dpkg-deb --root-owner-group --build "$STAGE" "$OUT" >/dev/null
echo "built: $OUT"
