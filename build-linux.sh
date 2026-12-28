#!/usr/bin/env bash
# Build tjcleaner on Linux/macOS: CLI + GUI (release, locked deps)
# Prerequisite: Rust 1.85+  (https://www.rust-lang.org/tools/install)
# GUI on Linux additionally needs X11/Wayland dev libraries, e.g.
#   Debian/Ubuntu: sudo apt install libx11-dev libxkbcommon-dev libwayland-dev
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release --locked -p tjcleaner-cli -p tjcleaner-gui
echo
echo "Built:"
echo "  target/release/tjcleaner       (CLI, ~2 MB)"
echo "  target/release/tjcleaner-gui   (GUI)"
echo
echo "Try:  ./target/release/tjcleaner oneclick"
echo "      ./target/release/tjcleaner-gui"
