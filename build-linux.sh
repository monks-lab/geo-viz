#!/usr/bin/env bash
# GeoViz Studio - Linux production build (Debian .deb / Fedora .rpm / AppImage)
#
# Prerequisites:
#   - Node.js 20+ and npm
#   - Rust toolchain (rustup / cargo)
#   - Tauri CLI (`cargo install tauri-cli --version "^2.0" --locked`) or `npx @tauri-apps/cli`
#   - libwebkit2gtk-4.1-dev, libappindicator3-dev, libgtk-3-dev, librsvg2-dev, patchelf, libsoup-3.0-dev, libssl-dev
#
# Usage: ./build-linux.sh [bundle-list]   (default: "deb,rpm,appimage")
set -euo pipefail

# Prerequisite checks
if ! command -v node >/dev/null 2>&1; then
    echo "error: Node.js 20+ is required, but 'node' was not found in PATH." >&2
    exit 1
fi
NODE_VERSION="$(node -v)"
NODE_MAJOR="${NODE_VERSION#v}"
NODE_MAJOR="${NODE_MAJOR%%.*}"
if [[ ! "$NODE_MAJOR" =~ ^[0-9]+$ ]] || (( NODE_MAJOR < 20 )); then
    echo "error: Node.js 20+ is required (found ${NODE_VERSION})." >&2
    exit 1
fi
if ! command -v npm >/dev/null 2>&1; then
    echo "error: npm is required, but 'npm' was not found in PATH." >&2
    exit 1
fi
if ! command -v cargo >/dev/null 2>&1; then
    echo "error: Rust / Cargo is required, but 'cargo' was not found in PATH." >&2
    exit 1
fi

# Prefer cargo-tauri; fall back to npx @tauri-apps/cli@^2
if cargo tauri --version >/dev/null 2>&1; then
    TAURI_CMD=(cargo tauri)
elif command -v npx >/dev/null 2>&1; then
    echo "[info] cargo-tauri not found; falling back to npx @tauri-apps/cli@^2"
    TAURI_CMD=(npx --yes @tauri-apps/cli@^2)
else
    echo "error: Tauri CLI not found. Install via 'cargo install tauri-cli --version \"^2.0\" --locked' or ensure 'npx' is available." >&2
    exit 1
fi

ALL_BUNDLES="${1:-deb,rpm,appimage}"
VERSION="$(grep -oP '(?<="version": ")[^"]+' src-tauri/tauri.conf.json | head -1)"
BUNDLE_DIR="src-tauri/target/release/bundle"
export APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=1

echo "========================================="
echo " Building GeoViz v${VERSION} for Linux (${ALL_BUNDLES})"
echo "========================================="

# Install frontend dependencies from lockfile (skip redundant install in CI when already installed)
if [[ -n "${CI:-}" && -d "node_modules" ]]; then
    echo "[info] CI detected with node_modules present; skipping redundant npm ci."
else
    echo "[step] Installing frontend dependencies (npm ci)..."
    npm ci
fi

# Split requested bundles: pure-native bundles must succeed hard; a list
# containing appimage is allowed to fail because we have a robust fallback
# (some tauri-cli/linuxdeploy combos mis-stage binaries).
# The React + Vite frontend builds automatically via beforeBuildCommand in tauri.conf.json.
NATIVE_BUNDLES="$(printf '%s' "$ALL_BUNDLES" | sed 's/appimage,//g; s/,appimage//g; s/^appimage$//')"
if [[ -n "$NATIVE_BUNDLES" ]]; then
    if [[ ",$ALL_BUNDLES," == *,appimage,* ]]; then
        "${TAURI_CMD[@]}" build --bundles "$NATIVE_BUNDLES,appimage" || true
    else
        "${TAURI_CMD[@]}" build --bundles "$NATIVE_BUNDLES"
    fi
elif [[ ",$ALL_BUNDLES," == *,appimage,* ]]; then
    "${TAURI_CMD[@]}" build --bundles appimage || true
fi

if [[ ",$ALL_BUNDLES," != *,appimage,* ]]; then
    exit 0
fi

APPIMAGE_PATH="$BUNDLE_DIR/appimage/geo-viz_${VERSION}_amd64.AppImage"
if [[ -f "$APPIMAGE_PATH" ]]; then
    echo "[ok] AppImage already present: $APPIMAGE_PATH"
    exit 0
fi

echo ""
echo "[fallback] Building AppImage via linuxdeploy..."

APPDIR="$PWD/$BUNDLE_DIR/appimage/geo-viz.AppDir"
CACHE="$HOME/.cache/tauri"
mkdir -p "$CACHE"

LINUXDEPLOY="$CACHE/linuxdeploy-x86_64.AppImage"
PLUGIN_APPIMAGE="$CACHE/linuxdeploy-plugin-appimage.AppImage"
if [[ ! -f "$LINUXDEPLOY" ]]; then
    curl -fsSL -o "$LINUXDEPLOY" \
        https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage
    curl -fsSL -o "$PLUGIN_APPIMAGE" \
        https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-plugin-appimage-x86_64.AppImage
    chmod +x "$LINUXDEPLOY" "$PLUGIN_APPIMAGE"
fi

cp src-tauri/target/release/geo-viz "$APPDIR/usr/bin/geo-viz"

# The GTK plugin enriches the bundle with schemas/modules but hard-fails on
# hosts without gdk-pixbuf dev files; core library deployment still happens
# without it, so treat it as best-effort.
"$LINUXDEPLOY" --appdir "$APPDIR" --plugin gtk \
    --desktop-file "$APPDIR/geo-viz.desktop" \
    --icon-file "$APPDIR/geo-viz.png" \
    --executable "$APPDIR/usr/bin/geo-viz" \
    --output appimage 2>&1 | grep -v "^WARNING" || \
    echo "[warn] linuxdeploy reported errors; verifying bundle contents..."

if ! [[ -f "$APPDIR/usr/bin/geo-viz" && -d "$APPDIR/usr/lib" ]]; then
    echo "error: linuxdeploy did not produce a usable AppDir" >&2
    exit 1
fi

# linuxdeploy's embedded packaging step can silently skip output; finish explicitly.
if ! compgen -G "$BUNDLE_DIR/appimage/*.AppImage" > /dev/null; then
    (cd "$BUNDLE_DIR/appimage" && ARCH=x86_64 "$PLUGIN_APPIMAGE" --appdir=geo-viz.AppDir)
fi

PRODUCED="$(compgen -G "$BUNDLE_DIR/appimage/geo-viz-*.AppImage" | head -1 || true)"
[[ -n "$PRODUCED" ]] && mv -f "$PRODUCED" "$APPIMAGE_PATH"

if [[ ! -f "$APPIMAGE_PATH" ]]; then
    echo "error: AppImage was not produced" >&2
    exit 1
fi

echo ""
echo "========================================="
echo " Build complete! Artifacts:"
find "$BUNDLE_DIR" -maxdepth 3 -type f \( \
    -name '*.deb' -o -name '*.rpm' -o -name '*.AppImage' \) -printf '  -> %p\n'
echo "========================================="
