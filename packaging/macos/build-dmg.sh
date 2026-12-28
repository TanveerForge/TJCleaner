#!/usr/bin/env bash
# Build dist/TJCleaner-<tag>-<archlabel>.dmg from dist/TJCleaner.app.
# Run on macOS. Env: DIST_DIR (default dist), TAG, ARCH_LABEL (e.g. macos-arm64)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
DIST_DIR="${DIST_DIR:-$ROOT_DIR/dist}"
TAG="${TAG:-v0.1.0}"
ARCH_LABEL="${ARCH_LABEL:-macos-arm64}"

APP="$DIST_DIR/TJCleaner.app"
[ -d "$APP" ] || { echo "missing app bundle: $APP (run build-app.sh first)" >&2; exit 1; }
command -v hdiutil >/dev/null || { echo "hdiutil not found (must run on macOS)" >&2; exit 1; }

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
cp -R "$APP" "$STAGE/TJCleaner.app"
ln -s /Applications "$STAGE/Applications"

OUT="$DIST_DIR/TJCleaner-$TAG-$ARCH_LABEL.dmg"
rm -f "$OUT"
hdiutil create -volname "TJCleaner" -srcfolder "$STAGE" -ov -format UDZO "$OUT"
echo "built: $OUT ($(du -h "$OUT" | cut -f1))"
