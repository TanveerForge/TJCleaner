#!/usr/bin/env bash
# Build the installable Linux package TJCleaner-<tag>-linux-<archlabel>.deb
# Usage (from repo root, or anywhere):
#   BIN_DIR=target/release VERSION=0.1.0 TAG=v0.1.0 packaging/linux/build-deb.sh
# Env: BIN_DIR, DIST_DIR (default dist), VERSION, TAG, DEB_ARCH (default amd64),
#      ARCH_LABEL (default x64), MAINTAINER
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
BIN_DIR="${BIN_DIR:-$ROOT_DIR/target/release}"
DIST_DIR="${DIST_DIR:-$ROOT_DIR/dist}"
VERSION="${VERSION:-0.1.0}"
TAG="${TAG:-v$VERSION}"
DEB_ARCH="${DEB_ARCH:-amd64}"
ARCH_LABEL="${ARCH_LABEL:-x64}"
MAINTAINER="${MAINTAINER:-TJCleaner contributors}"

CLI="$BIN_DIR/tjcleaner"
GUI="$BIN_DIR/tjcleaner-gui"
[ -f "$CLI" ] || { echo "missing CLI binary: $CLI (build first: cargo build --release)" >&2; exit 1; }
[ -f "$GUI" ] || { echo "missing GUI binary: $GUI (build first: cargo build --release -p tjcleaner-gui)" >&2; exit 1; }
command -v dpkg-deb >/dev/null || { echo "dpkg-deb not found (install dpkg-dev)" >&2; exit 1; }

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
mkdir -p "$STAGE/DEBIAN" \
         "$STAGE/usr/bin" \
         "$STAGE/usr/share/applications" \
         "$STAGE/usr/share/doc/tjcleaner" \
         "$STAGE/usr/share/icons/hicolor/scalable/apps"

install -m 0755 "$CLI" "$STAGE/usr/bin/tjcleaner"
install -m 0755 "$GUI" "$STAGE/usr/bin/tjcleaner-gui"
sed 's|__TJ_DIR__|/usr/bin|g' "$SCRIPT_DIR/tjcleaner.desktop" \
  > "$STAGE/usr/share/applications/tjcleaner.desktop"
chmod 0644 "$STAGE/usr/share/applications/tjcleaner.desktop"
[ -f "$ROOT_DIR/packaging/assets/tjcleaner.svg" ] && \
  install -m 0644 "$ROOT_DIR/packaging/assets/tjcleaner.svg" \
    "$STAGE/usr/share/icons/hicolor/scalable/apps/tjcleaner.svg"
cp "$ROOT_DIR/README.md" "$STAGE/usr/share/doc/tjcleaner/README.md"
[ -f "$ROOT_DIR/LICENSE" ] && cp "$ROOT_DIR/LICENSE" "$STAGE/usr/share/doc/tjcleaner/LICENSE"
gzip -n -c "$STAGE/usr/share/doc/tjcleaner/README.md" > "$STAGE/usr/share/doc/tjcleaner/README.md.gz" 2>/dev/null || true
rm -f "$STAGE/usr/share/doc/tjcleaner/README.md"

cat > "$STAGE/DEBIAN/control" <<EOF
Package: tjcleaner
Version: $VERSION
Section: utils
Priority: optional
Architecture: $DEB_ARCH
Maintainer: $MAINTAINER
Description: TJCleaner — all-in-one PC maintenance suite (Rust)
 TJCleaner cleans junk/temp files, repairs registry and shortcut issues,
 manages startup programs and installed software, erases privacy traces,
 optimizes memory, finds duplicate and large files, and shreds sensitive
 files — with a 1-Click Maintenance mode and a health score.
 .
 Every destructive action is a dry-run unless explicitly confirmed, and
 registry changes are backed up before they are applied.
Homepage: https://github.com/tjcleaner/tjcleaner
EOF

mkdir -p "$DIST_DIR"
OUT="$DIST_DIR/TJCleaner-$TAG-linux-$ARCH_LABEL.deb"
dpkg-deb --build --root-owner-group "$STAGE" "$OUT"
echo "built: $OUT ($(du -h "$OUT" | cut -f1))"
