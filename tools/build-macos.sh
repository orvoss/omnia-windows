#!/usr/bin/env bash
# Builds omnia locally on an Apple Silicon Mac (unsigned / ad-hoc signed) and optionally installs it to /Applications.
#
# Usage:
#   ./tools/build-macos.sh             # build .app and .dmg
#   ./tools/build-macos.sh --install   # build and copy omnia.app to /Applications (clears quarantine attribute)
#
# GIF picker (KLIPY):
#   Set OMNIA_KLIPY_KEY in the environment (optional; otherwise configured at runtime from omnia-server).
#   Without it, you can also paste the key directly inside omnia's GIF picker (stored in macOS Keychain).
set -euo pipefail

if [ "$(uname -s)" != "Darwin" ]; then
  echo "This script must be run on macOS." >&2
  exit 1
fi

install_app=0
for arg in "$@"; do
  case "$arg" in
    --install) install_app=1 ;;
    *)
      echo "Unknown option: $arg" >&2
      echo "Usage: $0 [--install]" >&2
      exit 2
      ;;
  esac
done

cd "$(dirname "$0")/.."

if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust toolchain not found. Install it from https://rustup.rs" >&2
  exit 1
fi
if ! command -v node >/dev/null 2>&1; then
  echo "Node.js not found. Install Node 22+ (e.g. brew install node@22)." >&2
  exit 1
fi

if [ ! -d node_modules ]; then
  npm ci
fi

# Optional local KLIPY API key override when building locally.
klipy_key_file="${OMNIA_KLIPY_KEY_FILE:-}"
if [ -z "${OMNIA_KLIPY_KEY:-}" ] && [ -r "$klipy_key_file" ]; then
  OMNIA_KLIPY_KEY="$(tr -d '[:space:]' < "$klipy_key_file")"
  if [ -n "$OMNIA_KLIPY_KEY" ]; then
    export OMNIA_KLIPY_KEY
  fi
fi

bundle="target/aarch64-apple-darwin/release/bundle"
app_path="$bundle/macos/omnia.app"

# Marks when this build started, so a failed .dmg step can still install the .app if it was built by this run.
build_marker="$(mktemp)"
trap 'rm -f "$build_marker"' EXIT

build_status=0
# Local builds use 0.1.0-0 (a pre-release below CI's 0.1.0-<run>) so the in-app updater offers newer CI builds; plain
# 0.1.0 sorts above every 0.1.0-<run> in semver.
if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ] || [ -n "${TAURI_SIGNING_PRIVATE_KEY_PATH:-}" ]; then
  npx tauri build --target aarch64-apple-darwin --bundles app,dmg \
    --config '{"version":"0.1.0-0"}' || build_status=$?
else
  # Local unsigned builds don't have the updater signing key; skip building/signing the updater tarball.
  npx tauri build --target aarch64-apple-darwin --bundles app,dmg \
    --config '{"version":"0.1.0-0","bundle":{"createUpdaterArtifacts":false}}' || build_status=$?
fi

if [ "$build_status" -ne 0 ]; then
  # The .dmg step (hdiutil) sometimes fails with "Resource busy" after the .app is already bundled. Carry on with the
  # .app when this run produced it; otherwise the build itself failed.
  if [ -x "$app_path/Contents/MacOS/omnia" ] && [ "$app_path/Contents/MacOS/omnia" -nt "$build_marker" ]; then
    echo "" >&2
    echo "Warning: bundling failed after omnia.app was built (usually the .dmg step); continuing with the .app." >&2
    echo "If an \"omnia\" disk image is still mounted in Finder, eject it (hdiutil detach /dev/diskN -force)." >&2
  else
    exit "$build_status"
  fi
fi

dmg_path="$(ls -t "$bundle"/dmg/*.dmg 2>/dev/null | head -n 1 || true)"
if [ -n "$dmg_path" ] && ! [ "$dmg_path" -nt "$build_marker" ]; then
  dmg_path=""
fi

echo ""
echo "Built:"
echo "  App: $app_path"
[ -n "$dmg_path" ] && echo "  DMG: $dmg_path"
if [ -z "${OMNIA_KLIPY_KEY:-}" ]; then
  echo "  Note: built without OMNIA_KLIPY_KEY (paste your KLIPY key in omnia's GIF picker, or save it in $klipy_key_file)."
fi

if [ "$install_app" -eq 1 ]; then
  echo ""
  if pgrep -xq omnia; then
    echo "Quitting omnia..."
    osascript -e 'quit app "omnia"' >/dev/null 2>&1 || true
    for _ in $(seq 1 20); do
      pgrep -xq omnia || break
      sleep 0.5
    done
    if pgrep -xq omnia; then
      echo "omnia is still running; quit it and run this again to install (the build is kept: $app_path)." >&2
      exit 1
    fi
  fi
  echo "Installing to /Applications/omnia.app..."
  rm -rf /Applications/omnia.app
  cp -R "$app_path" /Applications/omnia.app
  xattr -cr /Applications/omnia.app
  echo "Installed /Applications/omnia.app"
fi
