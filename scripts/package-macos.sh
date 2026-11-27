#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DAEMON_DIR="$ROOT_DIR/daemon"
DESKTOP_DIR="$ROOT_DIR/desktop"
RES_DIR="$DESKTOP_DIR/src-tauri/resources"
APP_OUT="$DESKTOP_DIR/src-tauri/target/release/bundle/macos/Traffic Monitor.app"
DMG_DIR="$DESKTOP_DIR/src-tauri/target/release/bundle/dmg"

echo "[1/3] Building traffic-monitor-daemon (release)..."
(cd "$DAEMON_DIR" && cargo build --release)

echo "[2/3] Staging daemon binary into Tauri bundle resources..."
mkdir -p "$RES_DIR"
cp "$DAEMON_DIR/target/release/traffic-monitor-daemon" "$RES_DIR/traffic-monitor-daemon"
chmod +x "$RES_DIR/traffic-monitor-daemon"

echo "[3/3] Building macOS .app and .dmg via Tauri..."
(cd "$DESKTOP_DIR" && npm run tauri build)

echo ""
echo "Packaging complete! Artifacts:"
ls -lh "$DESKTOP_DIR/src-tauri/target/release/bundle/macos/" 2>/dev/null || true
ls -lh "$DMG_DIR/" 2>/dev/null || true

if [[ "${1:-}" == "--install" ]]; then
  echo ""
  echo "[Install] Installing Traffic Monitor.app to /Applications..."
  rm -rf "/Applications/Traffic Monitor.app"
  cp -R "$APP_OUT" "/Applications/Traffic Monitor.app"
  echo "Installed! You can now launch 'Traffic Monitor' from /Applications or Spotlight."
fi
