# GIS Specification Compliance Matrix

Status of **GeoViz v4.0.0** against the *Technical Specification: Upgrading geo-viz to a Comprehensive Offline Geospatial Information System* (see `GIS Clone Specification Sheet.md`). Everything listed as **Implemented** runs 100% offline in pure Rust, is covered by automated unit/integration tests, and is reachable from the UI.

## Geoprocessing & Analytical Engine

| Spec area | Requirement | Status | Notes |
| :--- | :--- | :--- | :--- |
| Proximity | Geodesic buffer | Implemented | `gis/buffer.rs` — true outward polygon/line buffer preserving holes |
| Overlay | Intersect / Erase / Sym-diff / Clip / Dissolve | Implemented | `gis/overlay.rs` — `geo::BooleanOps` + cascaded union & line clipping |
| Extraction | Select by location / Clip | Implemented | `gis/spatial_query.rs` — exact `geo` predicates (`intersects`, `within`, `contains`, `disjoint`) |
| Attribution | Spatial join | Implemented | `gis/spatial_join.rs` — `rstar`-accelerated attribute transfer |
| Indexing | R-tree spatial index & parallel execution | Implemented | `rstar 0.14` + `rayon 1.12` + `tokio::task::spawn_blocking` across queries, joins, Kriging, networks, and `gis/spatial_search.rs` (radius & k-NN) |
| Measuring distributions | Mean / Median center | Implemented | `gis/spatial_statistics.rs` (Weiszfeld median) |
| Measuring distributions | Linear directional mean | Implemented | Compass bearing, length-weighted |
| Pattern analysis | Global Moran's I | Implemented | Exact Cliff & Ord `S0/S1/S2/b2` randomization variance, z/p values |
| Pattern analysis | Getis-Ord Gi* hot spots | Implemented | Fixed-band weights (adaptive 3× NN), 95/99% significance classes |
| Modeling relationships | OLS regression | Implemented | ≤6 regressors, fault-tolerant rows, R²/adj-R²/AIC, residual layer |
| Modeling relationships | Geographically Weighted Regression | Roadmap | Requires local-kernel solver suite |
| Interpolation | IDW | Implemented | `gis/geostatistics.rs` — `rstar` + `rayon`, power/neighbor controls |
| Interpolation | Ordinary Kriging | Implemented | Spherical/exponential/gaussian variogram autofit, prediction + standard error |
| Interpolation | Universal / Empirical Bayesian Kriging | Roadmap | EBK needs semivariogram simulation ensemble |
| Network | Graph construction w/ endpoint snapping | Implemented | `gis/network.rs` — full `(u, v)` dedup, `rstar` nearest-node snapping |
| Network | Dijkstra & A* shortest path | Implemented | Snapped haversine heuristic for A* |
| Network | Service area / isochrone | Implemented | Reachable edges + hull polygon |
| Network | OD cost matrix | Implemented | ≤10,000 pairs |
| Network | Turn penalties / one-way direction / location-allocation | Roadmap | Requires directed-edge data model |
| Topology | Must not overlap (+ fix hints) | Implemented | `gis/topology.rs` — geodesic overlap area |
| Topology | Must not have dangles (+ trim/extend hints) | Implemented | Endpoint identity at 1e-7° |
| Topology | Must be covered by | Implemented | Full `.all()` coverage predicate |
| Topology | Must not have gaps | Roadmap | Needs robust planar union coverage test |
| Topology | Error Inspector UI | Implemented | Violations render as a map layer with `suggested_fix` attributes |

## Spatial Analyst (Raster & 3D Terrain)

| Spec area | Requirement | Status | Notes |
| :--- | :--- | :--- | :--- |
| Ingestion | GeoTIFF (uncompressed, compressed LZW/Deflate, tiled) | Implemented | `gis/raster.rs` via pure-Rust `tiff 0.11`, big-endian, `GDAL_NODATA`, dimension guards |
| Surface analysis | Slope (3×3 Horn) & Aspect | Implemented | `cos(lat.to_radians())` cell meters, downhill orientation (`flat = -1`) |
| Surface analysis | Hillshade (Lambertian, azimuth/altitude) | Implemented | Configurable illumination geometry |
| Surface analysis | Contours & Elevation Profile | Implemented | Marching Squares contour extraction (`generate_contours`) + transect profiles (`extract_elevation_profile`) |
| 3D Visualization | 3D DEM terrain & vector extrusion | Implemented | `gis/mesh3d.rs` local-origin meters-rebased meshes rendered in lazy-loaded Three.js viewport |
| Map algebra | Raster calculator | Implemented | AST recursive-descent parser with depth guard: `+ - * /`, `sqrt/log/abs/min/max`, two rasters (`a`, `b`) |
| Hydrology | D8 flow direction & accumulation | Implemented | Single-pass ESRI powers-of-two flow direction + descending-elevation accumulation |
| Hydrology | Watershed delineation / pour points | Roadmap | Builds on the D8 primitives |
| Zonal statistics | Mean/median/min/max/std/majority/count | Implemented | Polygon & MultiPolygon zones × raster |
| Viewshed | Line of sight | Implemented | `cos(lat)`-corrected Bresenham rays, observer height |
| Block-based out-of-core processing | Streaming windows | Roadmap | Grids are held in memory (`f64`) with strict dimension bounds today |
| NetCDF / HDF5 / HFA drivers | Scientific raster formats | Roadmap | Requires additional pure-Rust decoders |

## Data Management & Interoperability

| Spec area | Requirement | Status | Notes |
| :--- | :--- | :--- | :--- |
| Vector formats | GeoJSON, Shapefile (+zip), KML/KMZ, GPX | Implemented | Hardened parsers with payload/ZIP/recursion bounds (`gis/validate.rs`) |
| Vector formats | GeoPackage (.gpkg) | Implemented | Built-in GPKG/EWKB (incl. SRID) decoder, view rejection |
| Vector formats | Format Converter (GeoJSON ⇄ WKT ⇄ CSV ⇄ KML ⇄ GPX) | Implemented | `gis/format_convert.rs` wired via `convert_format` & `export_dataset` |
| Vector formats | OpenFileGDB (.gdb directory) | Roadmap | |
| Raster formats | GeoTIFF | Implemented | Uncompressed & compressed/tiled via `tiff 0.11` |
| Embedded DB | SQLite (WAL + read-only SQL console + Settings) | Implemented | Dedicated read-only pool (`read_only(true)` + `PRAGMA query_only = ON`), single-statement guard, 5,000-row cap, 5s timeout, v4 migrations |
| Embedded DB | DuckDB + Spatial / SpatiaLite | Roadmap | SQLite covers storage, settings, and attribute SQL today |
| Table join | CSV ↔ layer by key | Implemented | `gis/table_join.rs` — quoted-CSV parser, BOM stripping, key validation |
| Attribute table | Server-side querying, virtualization & inline editing | Implemented | Rust `gis/attribute_engine.rs` (numeric-safe sort, search, pagination, column stats, edits) + `@tanstack/react-virtual` |
| Attribute table | Map ↔ table bidirectional selection | Implemented | Feature click highlights + reveals row; row click zooms to feature |
| CRS | Coordinate reprojection | Implemented | `gis/reproject.rs` via pure-Rust `proj4rs` (WGS84, Web Mercator, UTM, EPSG/PROJ) |

## Cartography & User Experience

| Spec area | Requirement | Status | Notes |
| :--- | :--- | :--- | :--- |
| Renderers | Categorized & graduated symbology | Implemented | Equal Interval, Quantile, Jenks Natural Breaks, Standard Deviation, Categorical + 9 color ramps + live legend |
| Renderers | Proportional symbols | Partial | Point-radius styling is manual; field-driven scaling on roadmap |
| Blending & Ordering | 16 compositor blend modes + Z-order | Implemented | Dedicated Leaflet panes with z-index persistence (`reorder_layers`) & pane cleanup |
| Basemaps | Online tiles + zero-network offline basemap | Implemented | Dark, Light, OSM, Satellite, Topo + built-in **Offline Grid** graticule |
| Comparison | Swipe / Compare curtain | Implemented | Split-screen layer/basemap comparator (`CompareCurtain`) |
| Labeling | Attribute labels | Implemented | XSS-escaped permanent tooltips with per-layer field |
| Labeling | Curved text, conflict resolution, halos | Roadmap | |
| Heatmap | Dynamic density surface | Roadmap | Needs canvas/WebGL overlay pass |
| Layout | Print composer / atlas generation | Roadmap | |

## Extensibility & Automation

| Spec area | Requirement | Status | Notes |
| :--- | :--- | :--- | :--- |
| Scripting | Python API (arcpy-style) | Roadmap | The 77-command `snake_case` IPC surface is the automation seam |
| Model builder | Visual DAG execution | Roadmap | Calculation history audit log provides the execution-record foundation |
| Plugins | Python/WASM drop-ins | Roadmap | |

## Architecture Notes (Deliberate Pure-Rust Boundaries)

GeoViz v4 adopts **React 19 + TypeScript + Vite** for the UI while intentionally maintaining a **100% pure-Rust, zero-FFI backend** so desktop installers remain ~20 MB, offline-first, and reproducible across Windows, macOS (`universal-apple-darwin`), and Linux:

- **Geometry, Indexing & Projection**: Pure-Rust `geo`, `rstar`, `rayon`, `proj4rs`, and `tiff` instead of C++ GDAL/GEOS/PROJ FFI — zero external native shared libraries required.
- **Zero-bloat crate policy**: Crates like `blaze` (GPU/OpenCL driver FFI breaking universal macOS/headless Linux builds) and `rig-core` (cloud-LLM orchestration) are deliberately excluded to protect the offline privacy contract and 0-vulnerability `cargo audit` baseline.
- **2D & 3D Rendering**: Leaflet (`preferCanvas: true`) handles high-contrast 2D cartography with 16 blend modes and zero-WebGL resilience; Three.js is strictly lazy-loaded for the dedicated 3D Terrain & Extrusion viewport fed by meters-rebased Rust meshes.
- **IPC**: Strongly typed `snake_case` JSON over Tauri IPC (with server-side pagination/filtering in Rust) instead of Apache Arrow buffers; Arrow becomes worthwhile only above ~1M vertices per interactive frame.
