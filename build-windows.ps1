# GeoViz Studio - Windows production installer build script
# Prerequisites:
#   - Node.js 20+ and npm
#   - Rust toolchain (rustup / cargo)
#   - Tauri CLI (`cargo install tauri-cli --version "^2.0" --locked`) or `npx @tauri-apps/cli`

Set-StrictMode -Version Latest

Write-Host "========================================" -ForegroundColor Cyan
Write-Host " Building GeoViz for Windows (.msi / .exe)" -ForegroundColor Cyan
Write-Host "========================================" -ForegroundColor Cyan

# Prerequisite checks
$nodeCmd = Get-Command node -ErrorAction SilentlyContinue
if (-not $nodeCmd) {
    Write-Error "Node.js 20+ is required, but 'node' was not found in PATH."
    exit 1
}

$nodeVersionRaw = (& node -v).Trim()
if ($nodeVersionRaw -match '^v(\d+)') {
    $nodeMajor = [int]$Matches[1]
    if ($nodeMajor -lt 20) {
        Write-Error "Node.js 20+ is required (found $nodeVersionRaw)."
        exit 1
    }
} else {
    Write-Error "Could not parse Node.js version from '$nodeVersionRaw'."
    exit 1
}

if (-not (Get-Command npm -ErrorAction SilentlyContinue)) {
    Write-Error "npm is required, but 'npm' was not found in PATH."
    exit 1
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Error "Rust / Cargo is required, but 'cargo' was not found in PATH."
    exit 1
}

# Prefer cargo-tauri; fall back to npx @tauri-apps/cli@^2
$useCargoTauri = $false
& cargo tauri --version *> $null
if ($LASTEXITCODE -eq 0) {
    $useCargoTauri = $true
} elseif (-not (Get-Command npx -ErrorAction SilentlyContinue)) {
    Write-Error "Tauri CLI not found. Install via 'cargo install tauri-cli --version `"^2.0`" --locked' or ensure 'npx' is available."
    exit 1
}

# Step 1: Install frontend dependencies from lockfile
if ($env:CI -and (Test-Path "node_modules")) {
    Write-Host "`n[1/3] CI detected with node_modules present; skipping redundant npm ci." -ForegroundColor Yellow
} else {
    Write-Host "`n[1/3] Installing frontend dependencies (npm ci)..." -ForegroundColor Yellow
    & npm ci
    if ($LASTEXITCODE -ne 0) {
        Write-Error "npm ci failed!"
        exit 1
    }
}

# Step 2: Build Tauri application and installers
# The React + Vite frontend builds automatically via beforeBuildCommand in tauri.conf.json.
Write-Host "`n[2/3] Compiling Native Windows Executable and Installers (WiX MSI & NSIS Setup EXE)..." -ForegroundColor Yellow
if ($useCargoTauri) {
    & cargo tauri build --bundles nsis,msi
} else {
    Write-Host "  (cargo-tauri not found; falling back to npx @tauri-apps/cli@^2)" -ForegroundColor DarkGray
    & npx --yes "@tauri-apps/cli@^2" build --bundles nsis,msi
}
if ($LASTEXITCODE -ne 0) {
    Write-Error "Tauri Windows bundle build failed!"
    exit 1
}

# Step 3: Report artifacts
Write-Host "`n[3/3] Build Complete! Installers generated at:" -ForegroundColor Green
Get-ChildItem -Path "src-tauri\target\release\bundle\nsis\*.exe", "src-tauri\target\release\bundle\msi\*.msi" -ErrorAction SilentlyContinue | ForEach-Object {
    Write-Host "  -> $($_.FullName) ($([math]::Round($_.Length / 1MB, 2)) MB)" -ForegroundColor White
}
