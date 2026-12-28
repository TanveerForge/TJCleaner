#!/usr/bin/env bash
# Build dist/TJCleaner.app (GUI app with the CLI bundled inside).
# Run on macOS. Env: BIN_DIR, DIST_DIR (default dist), VERSION
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
BIN_DIR="${BIN_DIR:-$ROOT_DIR/target/release}"
DIST_DIR="${DIST_DIR:-$ROOT_DIR/dist}"
VERSION="${VERSION:-0.1.0}"

CLI="$BIN_DIR/tjcleaner"
GUI="$BIN_DIR/tjcleaner-gui"
[ -f "$CLI" ] || { echo "missing CLI binary: $CLI" >&2; exit 1; }
[ -f "$GUI" ] || { echo "missing GUI binary: $GUI" >&2; exit 1; }

APP="$DIST_DIR/TJCleaner.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
install -m 0755 "$GUI" "$APP/Contents/MacOS/tjcleaner-gui"
install -m 0755 "$CLI" "$APP/Contents/MacOS/tjcleaner"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>TJCleaner</string>
    <key>CFBundleDisplayName</key>
    <string>TJCleaner</string>
    <key>CFBundleIdentifier</key>
    <string>com.tjcleaner.app</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleExecutable</key>
    <string>tjcleaner-gui</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
</dict>
</plist>
EOF

# Ad-hoc sign so local builds run without Gatekeeper complaints about a
# broken/unsigned binary on the build machine. Official releases should
# be Developer-ID signed + notarized with a paid Apple certificate.
if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$APP" && echo "ad-hoc signed: $APP"
fi
echo "built: $APP"
