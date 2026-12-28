#!/usr/bin/env bash
# Build the portable Linux archive TJCleaner-<tag>-linux-x64-portable.tar.gz
# (extract anywhere, run ./tjcleaner-gui — no install, no sudo).
# Env: BIN_DIR, DIST_DIR (default dist), TAG, ARCH_LABEL (default x64)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
BIN_DIR="${BIN_DIR:-$ROOT_DIR/target/release}"
DIST_DIR="${DIST_DIR:-$ROOT_DIR/dist}"
TAG="${TAG:-v0.1.0}"
ARCH_LABEL="${ARCH_LABEL:-x64}"

CLI="$BIN_DIR/tjcleaner"
GUI="$BIN_DIR/tjcleaner-gui"
[ -f "$CLI" ] || { echo "missing CLI binary: $CLI" >&2; exit 1; }
[ -f "$GUI" ] || { echo "missing GUI binary: $GUI" >&2; exit 1; }

FOLDER="TJCleaner-portable-linux-$ARCH_LABEL"
mkdir -p "$DIST_DIR"
STAGE="$DIST_DIR/$FOLDER"
rm -rf "$STAGE"
mkdir -p "$STAGE"

install -m 0755 "$CLI" "$STAGE/tjcleaner"
install -m 0755 "$GUI" "$STAGE/tjcleaner-gui"
# Portable folder: Exec is relative to the folder (run ./tjcleaner-gui).
sed 's|^Exec=__TJ_DIR__/tjcleaner-gui|Exec=./tjcleaner-gui|' \
  "$SCRIPT_DIR/tjcleaner.desktop" > "$STAGE/tjcleaner.desktop"
chmod 0644 "$STAGE/tjcleaner.desktop"
[ -f "$ROOT_DIR/packaging/assets/tjcleaner.svg" ] && \
  cp "$ROOT_DIR/packaging/assets/tjcleaner.svg" "$STAGE/tjcleaner.svg"
cp "$ROOT_DIR/README.md" "$STAGE/README.md"
[ -f "$ROOT_DIR/LICENSE" ] && cp "$ROOT_DIR/LICENSE" "$STAGE/LICENSE"
cp "$ROOT_DIR/packaging/PORTABLE.txt" "$STAGE/PORTABLE.txt"

OUT="$DIST_DIR/TJCleaner-$TAG-linux-$ARCH_LABEL-portable.tar.gz"
tar -czf "$OUT" -C "$DIST_DIR" "$FOLDER"
rm -rf "$STAGE"
echo "built: $OUT ($(du -h "$OUT" | cut -f1))"
echo "contents:"
tar -tzf "$OUT"
