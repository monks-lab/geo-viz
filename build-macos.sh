#!/usr/bin/env bash
# GeoViz Studio - macOS build (.app bundle + .dmg installer)
# Prerequisites:
#   - Node.js 20+ and npm
#   - Rust toolchain (rustup / cargo)
#   - Tauri CLI (`cargo install tauri-cli --version "^2.0" --locked`) or `npx @tauri-apps/cli`
# For a universal binary (Intel + Apple Silicon), both Rust targets must be installed:
#   rustup target add aarch64-apple-darwin x86_64-apple-darwin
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

BUILD_ARGS=(build --bundles dmg,app)
if command -v rustup >/dev/null 2>&1 && \
   rustup target list --installed | grep -q x86_64-apple-darwin && \
   rustup target list --installed | grep -q aarch64-apple-darwin; then
    echo "Both macOS targets present -> building universal binary."
    BUILD_ARGS+=(--target universal-apple-darwin)
fi

echo "========================================="
echo " Building GeoViz for macOS"
echo "========================================="

# Install frontend dependencies from lockfile (skip redundant install in CI when already installed)
if [[ -n "${CI:-}" && -d "node_modules" ]]; then
    echo "[info] CI detected with node_modules present; skipping redundant npm ci."
else
    echo "[step] Installing frontend dependencies (npm ci)..."
    npm ci
fi

# The React + Vite frontend builds automatically via beforeBuildCommand in tauri.conf.json.
"${TAURI_CMD[@]}" "${BUILD_ARGS[@]}"

echo ""
echo "========================================="
echo " Build complete! Artifacts:"
find src-tauri/target -path '*release/bundle/dmg/*.dmg' -o -path '*release/bundle/macos/*.app' |
    while read -r f; do echo "  -> $f"; done
echo "========================================="
