<div align="center">

# GeoViz

**Free, open-source 2D & 3D desktop GIS for spatial analysis — a lightweight, offline alternative to ArcGIS Pro and QGIS**

[![CI](https://img.shields.io/github/actions/workflow/status/miskatul-anwar/geo-viz/build-all.yml?branch=main&label=build)](https://github.com/miskatul-anwar/geo-viz/actions/workflows/build-all.yml)
[![Tests](https://img.shields.io/github/actions/workflow/status/miskatul-anwar/geo-viz/tests.yml?branch=main&label=tests)](https://github.com/miskatul-anwar/geo-viz/actions/workflows/tests.yml)
[![Release](https://img.shields.io/github/v/release/miskatul-anwar/geo-viz)](https://github.com/miskatul-anwar/geo-viz/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey)](#install)

*Pure-Rust GIS engine · React 19 + TypeScript + Vite UI · Three.js 3D viewport · Tauri v2 shell · SQLite WAL · Fully offline-capable*

</div>

---

GeoViz is a cross-platform **desktop GIS studio** for ingesting, visualizing (2D & 3D), analyzing, reprojecting, and converting geodata — vector **and** raster. All computation — parsing, R-tree spatial indexing, geoprocessing, spatial statistics, Kriging interpolation, network routing, CRS reprojection, raster algebra, and 3D terrain/extrusion mesh generation — executes natively in a parallelized Rust engine; the interface is a fast, sandboxed Tauri v2 webview with zero external CDNs. No telemetry, no accounts, no cloud: your data never leaves your machine.

## ✨ Features

**Data ingestion & built-in samples**
| Format | Kind | Notes |
|---|---|---|
| GeoJSON / JSON | Vector | File dropzone or direct paste |
| ESRI Shapefile (.shp / .zip) | Vector | Binary + zipped archives, MultiPolygon holes & full DBF types |
| KML / KMZ | Vector | Placemarks, ExtendedData, SchemaData, MultiGeometry |
| GPX | Vector | Waypoints, tracks, routes |
| GeoPackage (.gpkg) | Vector | Built-in GPKG/EWKB (incl. SRID) decoder |
| GeoTIFF (.tif / .tiff) | Raster | Uncompressed & compressed/tiled (LZW/Deflate) via pure-Rust `tiff`, `GDAL_NODATA` |
| WKT / CSV | Vector | Bidirectional Format Converter & CSV attribute joins |
| Offline Sample Presets | Vector & DEM | Instant World Cities, Urban Districts, Road Network, and Alpine DEM |

**Map Studio (2D & 3D)**
- **2D Canvas (`Leaflet 1.9`, `preferCanvas`)** with Dark / Light / OSM / Satellite / Topo basemaps + built-in zero-network **Offline Grid** graticule basemap
- **Lazy-loaded 3D Viewport (`Three.js`)**: toggle seamlessly between 2D and 3D (`V`) for meters-rebased DEM terrain meshes, extruded choropleth polygons, and point spikes with OrbitControls, camera presets, raycast picking, and automatic WebGL fallback
- **Layer management & cartography**: Z-index drag/reorder, per-layer styling (fill/stroke, opacity, dash patterns, labels), **16 CSS compositor blending modes**, and **5 classification methods** (Equal Interval, Quantile, Jenks Natural Breaks, Standard Deviation, Categorical) across **9 perceptually uniform color ramps** with live legends
- **Swipe / Compare curtain**: side-by-side split comparison between layers or basemaps
- **Interactive tools**: Rust-backed WGS84 geodesic distance/area/bearing measurement (`M`), spatial radius probe, interactive DEM elevation profile chart, spatial bookmarks, and **`Ctrl+K` Command Palette**
- **Virtualized Attribute Table (`@tanstack/react-virtual`)**: server-side search, numeric-safe sorting, pagination, column statistics, inline feature property editing, GeoJSON/CSV export, and bidirectional map↔table selection

**Geoprocessing Toolbox** (36 tools, 77 IPC commands, executed natively in Rust with `rayon` + `rstar`)

*Fundamental & Overlay Analysis*
- Outward geodesic Buffer · Convex hull · Centroids · Bounding boxes · Douglas-Peucker simplify · WGS84 Geodesic metrics
- R-tree Spatial query (`intersects`, `within`, `contains`, `disjoint` + attribute filters) · Spatial radius & k-NN search
- Axial hexbin & square density binning · Nearest-neighbor distance matrix · Random point sampling
- **Overlay & Dissolve**: Intersection, Difference, Symmetric difference, Clip, Dissolve/Union (grouped by attribute)
- **Joins & CRS**: Spatial join · CSV attribute join · **Pure-Rust CRS Reprojection** (`proj4rs`: WGS84, Web Mercator, UTM, custom PROJ/EPSG)

*Spatial Statistics & Geostatistics*
- Mean & median center (Weiszfeld) · Linear directional mean
- **Global Moran's I** (Cliff & Ord variance, z-score + p-value) · **Getis-Ord Gi\*** hot spot analysis · **OLS regression** (R²/adj-R²/AIC + residuals)
- **IDW interpolation** · **Ordinary Kriging** (spherical/exponential/gaussian variogram autofit, prediction & standard-error surfaces)

*Network & Topology*
- **Shortest path** (Dijkstra & snapped A*) · **Service areas** (isochrones + hull) · **OD cost matrices**
- **Topology validation**: `must_not_overlap`, `must_not_have_dangles`, `must_be_covered_by` with actionable `suggested_fix` hints

*Spatial Analyst (Raster & Terrain)*
- Horn **slope** & **aspect** · Lambertian **hillshade** · AST **raster calculator** (`+ - * /`, `sqrt/log/abs/min/max`, two rasters)
- **D8 flow direction & accumulation** · **Viewshed** · **Zonal statistics** (incl. MultiPolygons)
- **Marching Squares contour generation** · **DEM elevation profile extraction** · **3D terrain mesh synthesis**

**Workspace & Utilities**
- **SQL & Data Studio**: live SQLite schema browser, stored vector/raster catalog, and read-only SQL console (dedicated read-only pool, single-statement guard, 5,000-row cap, 5s timeout, CSV/JSON export)
- **Format Converter**: bidirectional lossless conversion across GeoJSON, WKT, CSV, KML, and GPX
- **6-Section Settings Page** (SQLite-persisted): Obsidian Dark / Alabaster Light / System themes, 4 accent presets, density, font scale, motion preferences, coordinate/unit formats (DD/DMS/UTM, metric/imperial/nautical), 3D viewport tuning, raster inventory manager, project bundle export/import, and SQLite vacuum

## 🆚 How It Compares

| Capability | GeoViz v4 | QGIS | ArcGIS Pro |
|---|---|---|---|
| License | MIT, free forever | GPL, free | Proprietary, paid |
| Footprint | ~20 MB installed | > 1 GB | > 5 GB |
| Vector & raster formats | Core set + compressed GeoTIFFs | Hundreds via GDAL | Hundreds via GDAL |
| Vector overlay, stats, Kriging, networks | ✅ (R-tree + Rayon) | ✅ | ✅ |
| 3D terrain & polygon extrusion | ✅ (Three.js + Rust meshes) | ✅ | ✅ |
| Coordinate reprojection | ✅ (pure-Rust `proj4rs`) | ✅ | ✅ |
| Layer blending modes | ✅ (16) | ✅ (13) | ⚠️ subset |
| Offline / privacy-first | ✅ (zero CDNs, 0 telemetry) | ✅ | ⚠️ telemetry |

*See [docs/SPEC-COMPLIANCE.md](docs/SPEC-COMPLIANCE.md) for the detailed capability matrix, implementation notes, and roadmap.*

## 📦 Install

Grab an installer from [**Releases**](https://github.com/miskatul-anwar/geo-viz/releases/latest):

| Platform | Artifact |
|---|---|
| Debian / Ubuntu | `geo-viz_*_amd64.deb` → `sudo apt install ./geo-viz_*.deb` |
| Fedora / RHEL | `geo-viz-*-1.x86_64.rpm` → `sudo rpm -i geo-viz-*.rpm` |
| Any Linux | `geo-viz_*_amd64.AppImage` → `chmod +x && run` |
| Windows | `GeoViz_*_x64-setup.exe` (NSIS) or `*.msi` |
| macOS (Intel + Apple Silicon) | `GeoViz_*.dmg` |

## 🛠 Build from Source

Prerequisites: [Node.js 20+](https://nodejs.org) (22 LTS recommended), [Rust](https://rustup.rs), [Tauri CLI](https://tauri.app) (`cargo install tauri-cli --version "^2.0" --locked` or `npx @tauri-apps/cli`), and platform WebKitGTK dependencies on Linux (`libwebkit2gtk-4.1-dev libappindicator3-dev libgtk-3-dev librsvg2-dev patchelf libsoup-3.0-dev libssl-dev`).

```bash
# Install frontend dependencies
npm ci

# Linux (.deb + .rpm + AppImage)
./build-linux.sh

# macOS (.app + .dmg, universal when both Rust targets are installed)
./build-macos.sh

# Windows (NSIS + MSI)
.\build-windows.ps1

# Dev loop (Vite HMR + Tauri desktop window)
cargo tauri dev
```

Run the full verification suites:

```bash
# Frontend checks (typecheck, ESLint, 23 Vitest tests, Vite production bundle, audit)
npm run typecheck
npm run lint
npm test
npm run build
npm audit --audit-level=high

# Rust backend checks (fmt, strict clippy, 72 tests across all features, advisory audit)
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --all-features
cargo audit --file src-tauri/Cargo.lock
```

## 🏗 Architecture

```text
┌─────────────────────────── Sandboxed UI (thin) ────────────────────────────────┐
│  React 19 + TypeScript + Tailwind v4 + shadcn/ui + Aceternity UI + Zustand     │
│        │                                │                                      │
│        ▼                                ▼                                      │
│  Leaflet 2D / Three.js 3D (lazy)   Typed API Client (77 snake_case commands)   │
└────────────────┬────────────────────────────────┬──────────────────────────────┘
                 │ Tauri IPC (prod)               │ Dev-only http-bridge (test)
┌────────────────▼────────────────────────────────▼──────────────────────────────┐
│                     Native Rust Engine (heavy layer)                           │
│  commands.rs → services/ (dataset, tool, workspace) → gis/ (pure algorithms)   │
│  rstar R-tree · rayon parallelism · spawn_blocking · proj4rs · tiff · mesh3d   │
│  db.rs: SQLite WAL (v4 migrations, settings, dedicated read-only SQL pool)     │
└────────────────────────────────────────────────────────────────────────────────┘
```

See [ARCHITECTURE.md](ARCHITECTURE.md) for module details and [docs/SPEC-COMPLIANCE.md](docs/SPEC-COMPLIANCE.md) for the specification compliance matrix.

## 🗺 Roadmap

- [x] Compressed & tiled GeoTIFF support (LZW, Deflate)
- [x] R-tree spatial indexing (`rstar`) & parallel compute (`rayon`)
- [x] Pure-Rust CRS reprojection (`proj4rs`: WGS84 / Web Mercator / UTM)
- [x] 3D DEM terrain & extruded vector viewport (Three.js + Rust mesh engine)
- [x] SQLite-persisted application settings & project bundle export/import
- [ ] Geographically Weighted Regression & Empirical Bayesian Kriging
- [ ] Watershed delineation on D8 primitives
- [ ] Field calculator (expression-driven attribute computation)
- [ ] Print layout / high-DPI map image export
- [ ] Directed networks: one-way streets & turn penalties
- [ ] Python automation surface over the IPC commands

Contributions welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).

## 🤝 Contributing

Issues and pull requests are welcome! Good first issues are labeled [`good first issue`](https://github.com/miskatul-anwar/geo-viz/labels/good%20first%20issue). Please read the [contributing guide](CONTRIBUTING.md) and our [code of conduct](CODE_OF_CONDUCT.md).

## 🔒 Security

Found a vulnerability? See [SECURITY.md](SECURITY.md) — please do not open public issues for security reports.

## 📄 License

[MIT](LICENSE) © [Miskatul Anwar](https://github.com/miskatul-anwar) and contributors.

---

<div align="center">
<sub>If GeoViz saves you time, consider starring ⭐ the repo — it helps others discover it.</sub>
</div>
