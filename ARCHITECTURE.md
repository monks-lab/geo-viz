# Architecture

GeoViz v4 follows a **backend-heavy, frontend-thin** desktop GIS architecture: all geospatial math, spatial indexing, parsing, CRS reprojection, 3D mesh generation, attribute querying, and persistence live in a pure-Rust engine (`src-tauri/`); the React + TypeScript web layer (`src/`) renders state, orchestrates viewports, and dispatches typed intents over a strict `snake_case` IPC contract.

## Layer Map

```text
src-tauri/src/ (Rust 2021 · Tauri v2 · SQLite WAL)
├── lib.rs                      App wiring, tracing init, 77 registered IPC commands
├── commands.rs                 Thin #[tauri::command(rename_all = "snake_case")] adapters
├── bin/http_bridge.rs          Dev/test-only localhost Axum bridge (Cargo feature `http-bridge`, OFF by default)
├── services/
│   ├── dataset_service.rs      Atomic import pipeline, format conversion, export, sample presets
│   ├── tool_service.rs         Unified runner for all geoprocessing tools (spawn_blocking + history + metrics)
│   └── workspace_service.rs    Settings, layer ordering, attribute queries/edits, 3D meshes, bundles, DB maintenance
├── gis/                        Pure-Rust algorithms — zero framework coupling, unit-tested
│   ├── validate.rs             Finite 2D coordinate validation, 50 MiB payload & 100 MiB ZIP caps, recursion guards
│   ├── parser.rs               GeoJSON normalization, schema/bbox inference
│   ├── shapefile_reader.rs     SHP / ZIP archives (Outer/Inner MultiPolygon ring classification, full DBF types)
│   ├── kml.rs / gpx.rs         XML formats via bounded gis/xml_tree.rs (CDATA, entities, SchemaData)
│   ├── gpkg.rs                 GeoPackage (SQLite metadata, table validation, GPKG/EWKB SRID blobs)
│   ├── raster.rs               Compressed/tiled GeoTIFFs (tiff), Horn slope/aspect, hillshade, D8, zonal, viewshed,
│   │                           AST raster calculator, elevation profile, Marching Squares contours
│   ├── mesh3d.rs               Local-origin meters-rebased DEM terrain & vector extrusion BufferGeometry generator
│   ├── reproject.rs            Pure-Rust CRS reprojection via proj4rs (WGS84, Web Mercator, UTM, PROJ strings)
│   ├── spatial_search.rs       rstar R-tree nearest-k and radius spatial queries
│   ├── attribute_engine.rs     Server-side search, numeric-safe sorting, pagination, column stats, inline edits
│   ├── classification.rs       Equal-interval, Quantile, Jenks Natural Breaks, Std Dev, Categorical + 9 color ramps
│   ├── overlay.rs              Cascaded union, Intersection, Difference, Sym-Difference, Clip (geo::BooleanOps)
│   ├── spatial_join.rs / spatial_query.rs  rstar-accelerated exact geo predicates (intersects/within/contains/disjoint)
│   ├── spatial_statistics.rs   Mean/Median center, Directional mean, Moran's I (Cliff & Ord), Getis-Ord Gi*, OLS
│   ├── geostatistics.rs        rstar + rayon IDW & Ordinary Kriging (spherical/exponential/gaussian autofit)
│   ├── network.rs              Endpoint-snapped graph, Dijkstra & snapped A*, service areas, OD cost matrices
│   ├── topology.rs             must_not_overlap, must_not_have_dangles, must_be_covered_by with fix hints
│   ├── table_join.rs           Quoted-CSV attribute join with BOM stripping & key validation
│   ├── format_convert.rs       Unified GeoJSON ⇄ WKT ⇄ CSV ⇄ KML ⇄ GPX conversion
│   ├── metrics.rs              WGS84 geo::GeodesicArea, perimeter, bearing, measure_geometry
│   ├── buffer|centroid|convex_hull|bbox|simplify|spatial_binning|distance_matrix|random_points
│   └── samples.rs              Built-in offline sample datasets (world_cities, urban_districts, road_network, alpine_dem)
├── db.rs                       SQLite (WAL, PRAGMA user_version = 4 migrations, separate read-only pool for SQL console)
├── models.rs                   Shared snake_case wire types (#[serde(default)] for v3→v4 upgrade safety)
└── error.rs                    thiserror-based AppError (sanitized user errors + tracing::error! diagnostics)

src/ (React 19 · TypeScript strict · Vite 8 · Tailwind CSS v4)
├── main.tsx                    Offline @fontsource-variable fonts (Inter + JetBrains Mono), app bootstrap
├── index.css                   Tailwind v4 tokens, WCAG AA+ Obsidian Dark & Alabaster Light themes, 4 accent presets
├── api/
│   ├── transport.ts            Dual transport: TauriTransport (production) + HttpBridgeTransport (dev/E2E)
│   ├── client.ts               Strictly typed wrappers for all 77 snake_case backend commands
│   └── types.ts                1:1 TypeScript definitions mirroring src-tauri/src/models.rs
├── store/useGeoStore.ts        Zustand store (layers, datasets, per-tab calculation state, SQLite settings sync)
├── components/
│   ├── ui/                     shadcn/ui (Radix UI) accessible primitives
│   ├── aceternity/             Restrained Aceternity surfaces (FloatingDock, SpotlightCard, AnimatedTabs, CompareCurtain)
│   ├── layout/                 AppHeader, CommandPalette (Ctrl+K), ErrorBoundary
│   ├── map/                    MapStudioView, LeafletCanvas (preferCanvas + Offline Grid), lazy ThreeViewport (Three.js),
│   │                           LayerSidebar, ImportDialog
│   ├── table/                  Resizable virtualized AttributeTableDrawer (@tanstack/react-virtual)
│   ├── calculations/           Multi-tab CalculationWorkspace (36 tools), TelemetryPanel (GSAP counters)
│   ├── database/               DatabaseStudio (live schema browser + read-only SQL console)
│   ├── converter/              FormatConverterView (GeoJSON/WKT/CSV/KML/GPX)
│   └── settings/               6-section SQLite-persisted SettingsPage
└── lib/                        Coordinate/unit formatters, color ramps, theme & reduced-motion helpers
```

## Key Architectural Decisions

1. **Pure-Rust, zero-FFI offline engine (and dependency discipline).** GeoViz compiles to a single ~20 MB native binary with zero system GDAL/GEOS/OpenCL dependencies and **0 `cargo audit` vulnerabilities**. Core computational upgrades use proven pure-Rust crates (`geo`, `rstar`, `rayon`, `tiff`, `csv`, `wkt`, `proj4rs`, `thiserror`, `tracing`, `jiff`). Crates such as `blaze` (ambiguous / OpenCL GPU driver FFI violating zero-FFI cross-platform builds) and `rig-core` (pre-1.0 cloud-LLM orchestration adding TLS/API bloat to an air-gapped GIS binary) were explicitly evaluated and rejected.
2. **Off-runtime parallelism & spatial indexing.** All CPU-heavy parsing, geoprocessing, raster algebra, and 3D mesh generation execute inside `tokio::task::spawn_blocking` with `rayon` inner parallelism and `rstar` R-tree indexing, keeping the async IPC runtime responsive.
3. **Hardened SQLite & read-only SQL console.** `AppDb` maintains a dedicated `ro_pool` (`SqliteConnectOptions::read_only(true)` + `PRAGMA query_only = ON`) exclusively for `execute_sql_query`, enforcing single-statement validation (no `PRAGMA`, writes, or `;`-stacked statements), a 5,000-row cap with truncation metadata, and a 5-second timeout. Schema upgrades are idempotent (`PRAGMA user_version = 4`), dataset imports and layer deletions run inside atomic transactions, and startup failures log via `tracing` instead of panicking.
4. **React 19 + Vite migration (replacing Blazor WASM).** Moving from Blazor WASM to React 19 + TypeScript + Vite eliminated the multi-megabyte .NET WASM runtime payload, slashed cold-start latency, removed C#↔JS interop overhead, enabled direct Three.js/Leaflet/Radix integration, and allowed dropping `'wasm-unsafe-eval'` from Tauri's production CSP.
5. **Lazy-loaded 3D viewport & clear animation roles.** Three.js (~558 kB) is strictly code-split via `React.lazy` and only loads when entering 3D mode, consuming meters-rebased local-origin meshes from Rust (`gis/mesh3d.rs`) with a graceful WebGL fallback. Declarative UI transitions use `motion/react` while telemetry counter roll-ups and 3D camera choreography use `gsap` (`@gsap/react`), with both honoring the in-app animation setting and OS `prefers-reduced-motion`.
6. **Strict offline CSP & isolated dev-only HTTP bridge.** Production desktop builds keep `connect-src 'self'` with zero external font/script CDNs (Inter & JetBrains Mono bundled locally as `.woff2`, 616 B SVG favicon, built-in zero-network Offline Grid basemap). For automated browser E2E testing, `src-tauri/src/bin/http_bridge.rs` lives strictly behind optional Cargo feature `http-bridge` (OFF by default, never compiled into release binaries), binds `127.0.0.1` only, and validates a per-launch bearer/header token plus loopback `Host`/`Origin` headers.
7. **End-to-end `snake_case` IPC contract.** Every Tauri command declares `#[tauri::command(rename_all = "snake_case")]`, and both `TauriTransport` and `HttpBridgeTransport` share the exact same 77 `snake_case` command names and payload types (`src/api/types.ts` ↔ `src-tauri/src/models.rs`).

## Testing Strategy

- **Rust unit & integration tests (`cargo test --all-features`)**: 72 tests covering numerical ground truth (geodesic area, Horn slope/aspect, Moran's I, Kriging, A* routing, reprojection, 3D meshes), security/DoS guardrails (read-only SQL/PRAGMA/stacked-query rejection, ZIP/payload/TIFF/recursion limits), v3→v4 DB migrations, atomic transactions, and live loopback `http_bridge` E2E checks using `tempfile` isolation.
- **Frontend tests (`npm test`)**: 23 Vitest + Testing Library tests covering dual-transport dispatch, XSS popup/tooltip escaping, coordinate/unit formatting, wire-contract parity, Zustand store isolation, and UI components.
- **CI quality gates (`.github/workflows/tests.yml`)**: Runs `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, and `cargo test --all-features` across Linux (`ubuntu-22.04`), macOS, and Windows; `cargo audit --file src-tauri/Cargo.lock`; and Node 22 `npm ci`, `npm run typecheck`, `npm run lint`, `npm test`, `npm run build`, and `npm audit --audit-level=high`.

## Adding a Feature Checklist

- [ ] Pure algorithm in `src-tauri/src/gis/` with numerical & edge-case unit tests
- [ ] Service orchestration in `src-tauri/src/services/` (`spawn_blocking` for CPU work)
- [ ] Thin `#[tauri::command(rename_all = "snake_case")]` adapter in `commands.rs`, registered in `lib.rs` and `bin/http_bridge.rs`
- [ ] Matching `snake_case` TypeScript types & wrapper in `src/api/types.ts` and `src/api/client.ts`
- [ ] React component / Zustand store wiring + Vitest test + `CHANGELOG.md` entry
- [ ] Full gate green: `npm run typecheck`, `npm run lint`, `npm test`, `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-features`, `cargo audit`
