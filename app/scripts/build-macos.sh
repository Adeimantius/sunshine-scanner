#!/usr/bin/env bash
# Builds Sunshine Scanner for macOS. Must be run on a Mac (Tauri cannot cross-compile to macOS).
#
# Output (under app/target/<target>/release/bundle/ or app/target/release/bundle/):
#   macos/Sunshine Scanner.app     the application
#   dmg/Sunshine Scanner_*.dmg     disk image (only with --dmg)
#
# Usage (from anywhere):
#   bash app/scripts/build-macos.sh                # app for this Mac's chip
#   bash app/scripts/build-macos.sh --universal    # one app that runs on Apple Silicon and Intel
#   bash app/scripts/build-macos.sh --dmg          # also produce a .dmg
#   bash app/scripts/build-macos.sh --clean        # clean install of node_modules first
#
# Prerequisites: Xcode command line tools (xcode-select --install), Rust (rustup), Node.
#
# The app is ad-hoc signed, not notarized. On another Mac, Gatekeeper will block the first launch:
# right-click the app > Open, or run: xattr -dr com.apple.quarantine "Sunshine Scanner.app"
# To sign properly, set APPLE_SIGNING_IDENTITY (and the APPLE_ID / APPLE_PASSWORD / APPLE_TEAM_ID
# variables for notarization) before running; Tauri reads them.
set -euo pipefail

UNIVERSAL=0
DMG=0
CLEAN=0
for arg in "$@"; do
  case "$arg" in
    --universal) UNIVERSAL=1 ;;
    --dmg) DMG=1 ;;
    --clean) CLEAN=1 ;;
    -h|--help) sed -n '2,18p' "$0"; exit 0 ;;
    *) echo "Unknown option: $arg" >&2; exit 2 ;;
  esac
done

if [ "$(uname -s)" != "Darwin" ]; then
  echo "This script must be run on macOS." >&2
  exit 1
fi

for tool in node npm cargo rustup; do
  command -v "$tool" >/dev/null 2>&1 || { echo "'$tool' was not found on PATH. Install it and try again." >&2; exit 1; }
done
xcode-select -p >/dev/null 2>&1 || { echo "Xcode command line tools are missing. Run: xcode-select --install" >&2; exit 1; }

APP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$APP_DIR"

if [ "$CLEAN" -eq 1 ]; then
  echo "==> Removing node_modules"
  rm -rf node_modules
fi

if [ -f package-lock.json ]; then
  if [ "$CLEAN" -eq 1 ] || [ ! -d node_modules ]; then
    echo "==> npm ci"
    npm ci
  fi
else
  echo "==> npm install"
  npm install
fi

BUNDLES="app"
[ "$DMG" -eq 1 ] && BUNDLES="app,dmg"

# Tauri runs `npm run build` (type-check + vite build into dist/) itself via beforeBuildCommand.
if [ "$UNIVERSAL" -eq 1 ]; then
  echo "==> rustup target add (aarch64 + x86_64)"
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
  echo "==> tauri build (universal, bundles: $BUNDLES)"
  npm run tauri -- build --target universal-apple-darwin --bundles "$BUNDLES"
  BUNDLE_DIR="$APP_DIR/target/universal-apple-darwin/release/bundle"
else
  echo "==> tauri build (native, bundles: $BUNDLES)"
  npm run tauri -- build --bundles "$BUNDLES"
  BUNDLE_DIR="$APP_DIR/target/release/bundle"
fi

APP_BUNDLE="$BUNDLE_DIR/macos/Sunshine Scanner.app"

# Ad-hoc sign when no real identity was supplied, so the app launches on Apple Silicon.
if [ -z "${APPLE_SIGNING_IDENTITY:-}" ] && [ -d "$APP_BUNDLE" ]; then
  echo "==> ad-hoc codesign"
  codesign --force --deep --sign - "$APP_BUNDLE"
fi

echo
echo "Done."
echo "App: $APP_BUNDLE"
if [ "$DMG" -eq 1 ]; then
  find "$BUNDLE_DIR/dmg" -name '*.dmg' -print 2>/dev/null | sed 's/^/DMG: /'
fi
