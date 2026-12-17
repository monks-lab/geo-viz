//! Dev/Test-ONLY Localhost HTTP Bridge Binary (`--features http-bridge`).
//!
//! Shares 100% of `geo_viz_lib::db` and `geo_viz_lib::services` with the exact
//! `snake_case` IPC wire contract so production browser / E2E tests exercise the
//! real Rust + SQLite backend without shipping an HTTP server in Tauri releases.
//!
//! Security model:
//! - Binds strictly to `127.0.0.1:<port>` (never exposed on LAN).
//! - Validates per-launch Bearer token (`Authorization: Bearer <token>` or `X-GeoViz-Token`).
//! - Enforces strict loopback `Origin` checks (rejecting third-party origins with HTTP 403).
//! - Injects `window.__GEOVIZ_TOKEN__` into served `index.html` for seamless same-origin browser testing.
//! - Caps request body size to 72 MiB (covering 50 MiB base64 uploads).

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use geo_viz_lib::db::AppDb;
use geo_viz_lib::error::{AppError, AppResult};
use geo_viz_lib::gis::validate::{validate_payload_size, MAX_BASE64_PAYLOAD_BYTES};
use geo_viz_lib::models::*;
use geo_viz_lib::services::{
    dataset_service,
    tool_service::{self, ToolKind, ToolParams},
    workspace_service,
};
use serde::Deserialize;
use serde_json::{json, Map, Value as JsonValue};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::services::ServeDir;
use uuid::Uuid;

#[derive(Clone)]
struct BridgeState {
    db: AppDb,
    token: Arc<String>,
    dist_dir: PathBuf,
    bound_port: u16,
}

struct CliConfig {
    port: u16,
    dist: PathBuf,
    db_dir: PathBuf,
    token: String,
}

fn parse_cli() -> CliConfig {
    let mut port: u16 = 3847;
    let mut dist = PathBuf::from("../dist");
    let mut db_dir = std::env::temp_dir().join("geoviz_http_bridge_db");
    let mut token = Uuid::new_v4().to_string();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                if let Some(v) = args.next() {
                    if let Ok(p) = v.parse() {
                        port = p;
                    }
                }
            }
            "--dist" => {
                if let Some(v) = args.next() {
                    dist = PathBuf::from(v);
                }
            }
            "--db" => {
                if let Some(v) = args.next() {
                    db_dir = PathBuf::from(v);
                }
            }
            "--token" => {
                if let Some(v) = args.next() {
                    if !v.trim().is_empty() {
                        token = v;
                    }
                }
            }
            _ => {}
        }
    }

    CliConfig {
        port,
        dist,
        db_dir,
        token,
    }
}

#[tokio::main]
async fn main() {
    geo_viz_lib::init_tracing();
    let cfg = parse_cli();

    let db = match AppDb::init(Some(cfg.db_dir.clone())).await {
        Ok(db) => db,
        Err(e) => {
            eprintln!("Failed to initialize SQLite database: {e}");
            std::process::exit(1);
        }
    };

    let addr = SocketAddr::from(([127, 0, 0, 1], cfg.port));
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Failed to bind 127.0.0.1:{}: {e}", cfg.port);
            std::process::exit(1);
        }
    };
    let bound_addr = listener.local_addr().expect("bound local addr");
    let bound_port = bound_addr.port();

    let state = BridgeState {
        db,
        token: Arc::new(cfg.token.clone()),
        dist_dir: cfg.dist.clone(),
        bound_port,
    };

    let app = build_router(state);

    println!(
        "GEOVIZ_BRIDGE_READY url=http://127.0.0.1:{bound_port} token={} db={} dist={}",
        cfg.token,
        cfg.db_dir.display(),
        cfg.dist.display()
    );

    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        eprintln!("HTTP bridge server error: {e}");
        std::process::exit(1);
    }
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

fn build_router(state: BridgeState) -> Router {
    let static_service = ServeDir::new(&state.dist_dir).append_index_html_on_directories(false);
    Router::new()
        .route("/api/health", get(handle_health))
        .route(
            "/api/invoke/{cmd}",
            post(handle_invoke).options(handle_preflight),
        )
        .route("/", get(serve_index_html))
        .route("/index.html", get(serve_index_html))
        .fallback_service(static_service)
        .layer(DefaultBodyLimit::max(72 * 1024 * 1024))
        .with_state(state)
}

async fn handle_health(State(state): State<BridgeState>) -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "mode": "http-bridge",
        "version": env!("CARGO_PKG_VERSION"),
        "sqlite_version": state.db.sqlite_version(),
        "wal_enabled": state.db.wal_enabled(),
    }))
}

async fn serve_index_html(State(state): State<BridgeState>) -> Response {
    let index_path = state.dist_dir.join("index.html");
    match tokio::fs::read_to_string(&index_path).await {
        Ok(html) => {
            let escaped_token = serde_json::to_string(&*state.token).unwrap_or_else(|_| "\"\"".into());
            let script = format!(
                "<script>window.__GEOVIZ_TOKEN__={escaped_token};window.__GEOVIZ_BRIDGE__=true;</script>"
            );
            let injected = if let Some(pos) = html.find("</head>") {
                format!("{}{}{}", &html[..pos], script, &html[pos..])
            } else {
                format!("{script}{html}")
            };
            Html(injected).into_response()
        }
        Err(_) => (
            StatusCode::NOT_FOUND,
            Html("<h1>GeoViz HTTP Bridge</h1><p>Frontend dist/index.html not found. Build frontend with <code>npm run build</code> or pass <code>--dist &lt;path&gt;</code>.</p>"),
        )
            .into_response(),
    }
}

fn allowed_host(headers: &HeaderMap, bound_port: u16) -> bool {
    let Some(host_val) = headers.get(header::HOST) else {
        return true;
    };
    let Ok(host) = host_val.to_str() else {
        return false;
    };
    let h = host.trim();
    h.eq_ignore_ascii_case(&format!("127.0.0.1:{bound_port}"))
        || h.eq_ignore_ascii_case(&format!("localhost:{bound_port}"))
        || h.eq_ignore_ascii_case("127.0.0.1")
        || h.eq_ignore_ascii_case("localhost")
}

fn allowed_origin(origin: &str, bound_port: u16) -> bool {
    let allowed = [
        format!("http://127.0.0.1:{bound_port}"),
        format!("http://localhost:{bound_port}"),
        "http://127.0.0.1:1420".to_string(),
        "http://localhost:1420".to_string(),
    ];
    allowed.iter().any(|a| a.eq_ignore_ascii_case(origin))
}

fn cors_headers_for(headers: &HeaderMap, bound_port: u16) -> Option<HeaderMap> {
    let mut out = HeaderMap::new();
    if let Some(origin_val) = headers.get(header::ORIGIN) {
        let origin_str = origin_val.to_str().ok()?;
        if !allowed_origin(origin_str, bound_port) {
            return None;
        }
        if let Ok(hv) = origin_str.parse() {
            out.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, hv);
        }
        out.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            "content-type, authorization, x-geoviz-token"
                .parse()
                .unwrap(),
        );
        out.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            "POST, GET, OPTIONS".parse().unwrap(),
        );
    }
    Some(out)
}

async fn handle_preflight(State(state): State<BridgeState>, headers: HeaderMap) -> Response {
    match cors_headers_for(&headers, state.bound_port) {
        Some(cors) => (StatusCode::NO_CONTENT, cors).into_response(),
        None => (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "origin not permitted by loopback security policy" })),
        )
            .into_response(),
    }
}

fn verify_auth(headers: &HeaderMap, expected_token: &str) -> bool {
    if let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(bearer) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
        {
            return constant_time_eq(bearer.trim(), expected_token);
        }
    }
    if let Some(tok) = headers.get("x-geoviz-token").and_then(|v| v.to_str().ok()) {
        return constant_time_eq(tok.trim(), expected_token);
    }
    false
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn handle_invoke(
    State(state): State<BridgeState>,
    Path(cmd): Path<String>,
    headers: HeaderMap,
    payload: Option<Json<JsonValue>>,
) -> Response {
    if !allowed_host(&headers, state.bound_port) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "host header rejected by loopback security policy" })),
        )
            .into_response();
    }
    let Some(cors) = cors_headers_for(&headers, state.bound_port) else {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "origin not permitted by loopback security policy" })),
        )
            .into_response();
    };

    if !verify_auth(&headers, &state.token) {
        return (
            StatusCode::UNAUTHORIZED,
            cors,
            Json(json!({ "error": "missing or invalid bridge bearer token" })),
        )
            .into_response();
    }

    let body = payload.map(|Json(v)| v).unwrap_or_else(|| json!({}));
    match dispatch_command(&state.db, &cmd, body).await {
        Ok(val) => (StatusCode::OK, cors, Json(val)).into_response(),
        Err(err) => {
            let status = StatusCode::from_u16(err.http_status_code())
                .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            (status, cors, Json(json!({ "error": err.to_string() }))).into_response()
        }
    }
}

fn parse_args<T: for<'de> Deserialize<'de>>(val: JsonValue) -> AppResult<T> {
    let normalized = if val.is_null() {
        JsonValue::Object(Map::new())
    } else {
        val
    };
    serde_json::from_value(normalized)
        .map_err(|e| AppError::Parse(format!("invalid command arguments: {e}")))
}

fn ok_json<T: serde::Serialize>(val: T) -> AppResult<JsonValue> {
    serde_json::to_value(val).map_err(AppError::from)
}

async fn dispatch_command(db: &AppDb, cmd: &str, args: JsonValue) -> AppResult<JsonValue> {
    match cmd {
        // --- Ingestion & Provisioning ---
        "import_dataset" => {
            #[derive(Deserialize)]
            struct A {
                name: Option<String>,
                payload: String,
                source_format: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                dataset_service::import_dataset(db, a.name, &a.payload, &a.source_format).await?,
            )
        }
        "add_result_layer" => {
            #[derive(Deserialize)]
            struct A {
                result: SpatialAnalysisResult,
            }
            let a: A = parse_args(args)?;
            let out = dataset_service::add_result_layer(
                db,
                a.result.layer_name,
                &a.result.output_geojson,
            )
            .await?;
            ok_json(out.layer)
        }
        "import_raster" => {
            #[derive(Deserialize)]
            struct A {
                name: Option<String>,
                tiff_base64: String,
            }
            let a: A = parse_args(args)?;
            validate_payload_size(
                a.tiff_base64.len(),
                MAX_BASE64_PAYLOAD_BYTES,
                "GeoTIFF base64 payload",
            )
            .map_err(AppError::Validation)?;
            let b64 = a.tiff_base64;
            let bytes =
                tokio::task::spawn_blocking(move || dataset_service::decode_base64(&b64)).await??;
            ok_json(tool_service::import_raster(db, a.name, &bytes).await?)
        }
        "list_rasters" => ok_json(db.list_rasters().await?),
        "delete_raster" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(db.delete_raster(&a.id).await?)
        }

        // --- Datasets ---
        "save_dataset" => {
            #[derive(Deserialize)]
            struct A {
                dataset: DatasetDetail,
            }
            let a: A = parse_args(args)?;
            let raw = a.dataset.geojson.clone();
            tokio::task::spawn_blocking(move || geo_viz_lib::gis::parser::parse_geojson_str(&raw))
                .await?
                .map_err(AppError::Parse)?;
            db.save_dataset(&a.dataset).await?;
            ok_json(())
        }
        "list_datasets" => ok_json(db.list_datasets().await?),
        "get_dataset" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(db.get_dataset_detail(&a.id).await?)
        }
        "delete_dataset" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(db.delete_dataset(&a.id).await?)
        }

        // --- Layers ---
        "save_layer" => {
            #[derive(Deserialize)]
            struct A {
                layer: Layer,
            }
            let a: A = parse_args(args)?;
            db.save_layer(&a.layer).await?;
            ok_json(())
        }
        "list_layers" => ok_json(db.list_layers().await?),
        "delete_layer" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(db.delete_layer_atomic(&a.id).await?)
        }
        "reorder_layers" => {
            #[derive(Deserialize)]
            struct A {
                layer_ids: Vec<String>,
            }
            let a: A = parse_args(args)?;
            ok_json(db.reorder_layers(&a.layer_ids).await?)
        }

        // --- Calculation Tabs & History ---
        "save_calculation_tab" => {
            #[derive(Deserialize)]
            struct A {
                tab: CalculationTab,
            }
            let a: A = parse_args(args)?;
            db.save_tab(&a.tab).await?;
            ok_json(())
        }
        "list_calculation_tabs" => ok_json(db.list_tabs().await?),
        "delete_calculation_tab" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(db.delete_tab(&a.id).await?)
        }
        "list_calculation_history" => {
            #[derive(Deserialize, Default)]
            struct A {
                limit: Option<i64>,
            }
            let a: A = parse_args(args)?;
            ok_json(db.list_calculations(a.limit.unwrap_or(20)).await?)
        }
        "clear_calculation_history" => ok_json(db.clear_calculation_history().await?),

        // --- SQL Console, Stats & Maintenance ---
        "execute_sql_query" => {
            #[derive(Deserialize)]
            struct A {
                sql: String,
            }
            let a: A = parse_args(args)?;
            ok_json(db.execute_sql_query(&a.sql).await?)
        }
        "get_database_stats" => ok_json(db.get_stats().await?),
        "vacuum_database" => ok_json(db.vacuum().await?),

        // --- Settings ---
        "get_settings" => ok_json(db.get_settings().await?),
        "save_settings" => {
            #[derive(Deserialize)]
            struct A {
                settings: AppSettings,
            }
            let a: A = parse_args(args)?;
            ok_json(db.save_settings(&a.settings).await?)
        }
        "reset_settings" => ok_json(db.reset_settings().await?),

        // --- Format Conversion & Export ---
        "convert_format" => {
            #[derive(Deserialize)]
            struct A {
                input_format: String,
                output_format: String,
                content: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::convert_format(a.input_format, a.output_format, a.content)
                    .await?,
            )
        }
        "export_dataset" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: String,
                format: String,
            }
            let a: A = parse_args(args)?;
            ok_json(workspace_service::export_dataset(db, &a.dataset_id, a.format).await?)
        }

        // --- Attribute Table Engine ---
        "query_dataset_features" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: String,
                search: Option<String>,
                sort_by: Option<String>,
                sort_dir: Option<String>,
                offset: Option<usize>,
                limit: Option<usize>,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::query_dataset_features(
                    db,
                    &a.dataset_id,
                    a.search,
                    a.sort_by,
                    a.sort_dir,
                    a.offset.unwrap_or(0),
                    a.limit.unwrap_or(200),
                )
                .await?,
            )
        }
        "compute_column_stats" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: String,
                field: String,
            }
            let a: A = parse_args(args)?;
            ok_json(workspace_service::compute_column_stats(db, &a.dataset_id, a.field).await?)
        }
        "edit_feature_properties" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: String,
                feature_index: usize,
                properties: Map<String, JsonValue>,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::edit_feature_properties(
                    db,
                    &a.dataset_id,
                    a.feature_index,
                    a.properties,
                )
                .await?,
            )
        }
        "delete_dataset_features" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: String,
                feature_indices: Vec<usize>,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::delete_dataset_features(db, &a.dataset_id, a.feature_indices)
                    .await?,
            )
        }

        // --- Measurement, Symbology, 3D, Terrain, CRS, R-tree Search ---
        "measure_geometry" => {
            #[derive(Deserialize)]
            struct A {
                mode: String,
                coords: Vec<[f64; 2]>,
            }
            let a: A = parse_args(args)?;
            ok_json(workspace_service::measure_geometry(&a.mode, &a.coords)?)
        }
        "compute_class_breaks" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: String,
                field: String,
                method: String,
                num_classes: Option<usize>,
                n_classes: Option<usize>,
                ramp: Option<String>,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::compute_class_breaks(
                    db,
                    &a.dataset_id,
                    a.field,
                    a.method,
                    a.num_classes.or(a.n_classes).unwrap_or(5),
                    a.ramp,
                )
                .await?,
            )
        }
        "generate_terrain_mesh" => {
            #[derive(Deserialize)]
            struct A {
                raster_id: String,
                max_res: Option<usize>,
                vertical_exaggeration: Option<f64>,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::generate_terrain_mesh(
                    db,
                    &a.raster_id,
                    a.max_res,
                    a.vertical_exaggeration,
                )
                .await?,
            )
        }
        "generate_extrusion_mesh" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: String,
                height_field: Option<String>,
                height_scale: Option<f64>,
                color_field: Option<String>,
                ramp: Option<String>,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::generate_extrusion_mesh(
                    db,
                    &a.dataset_id,
                    a.height_field,
                    a.height_scale,
                    a.color_field,
                    a.ramp,
                )
                .await?,
            )
        }
        "extract_elevation_profile" => {
            #[derive(Deserialize)]
            struct A {
                raster_id: String,
                coords: Vec<[f64; 2]>,
                samples: Option<usize>,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::extract_elevation_profile(db, &a.raster_id, a.coords, a.samples)
                    .await?,
            )
        }
        "generate_contours" => {
            #[derive(Deserialize)]
            struct A {
                raster_id: String,
                interval: f64,
                layer_name: Option<String>,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::generate_contours(db, a.raster_id, a.interval, a.layer_name)
                    .await?,
            )
        }
        "reproject_dataset" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: String,
                source_epsg: EpsgSpec,
                target_epsg: EpsgSpec,
                output_name: Option<String>,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::reproject_dataset(
                    db,
                    &a.dataset_id,
                    a.source_epsg.to_crs_string(),
                    a.target_epsg.to_crs_string(),
                    a.output_name,
                )
                .await?,
            )
        }
        "query_nearest_features" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: String,
                lng: f64,
                lat: f64,
                k: Option<usize>,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::query_nearest_features(
                    db,
                    &a.dataset_id,
                    a.lng,
                    a.lat,
                    a.k.unwrap_or(5),
                )
                .await?,
            )
        }
        "query_within_radius" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: String,
                lng: f64,
                lat: f64,
                radius_meters: f64,
            }
            let a: A = parse_args(args)?;
            ok_json(
                workspace_service::query_within_radius(
                    db,
                    &a.dataset_id,
                    a.lng,
                    a.lat,
                    a.radius_meters,
                )
                .await?,
            )
        }

        // --- Workspace Bundles, Samples & System Info ---
        "export_project_bundle" => ok_json(workspace_service::export_project_bundle(db).await?),
        "import_project_bundle" => {
            #[derive(Deserialize)]
            struct A {
                bundle_json: String,
            }
            let a: A = parse_args(args)?;
            ok_json(workspace_service::import_project_bundle(db, &a.bundle_json).await?)
        }
        "create_sample_dataset" => {
            #[derive(Deserialize)]
            struct A {
                preset: String,
            }
            let a: A = parse_args(args)?;
            ok_json(workspace_service::create_sample_dataset(db, &a.preset).await?)
        }
        "get_system_info" => ok_json(workspace_service::get_system_info(db, "http-bridge")),

        // --- Bookmarks ---
        "save_bookmark" => {
            #[derive(Deserialize)]
            struct A {
                bookmark: MapBookmark,
            }
            let a: A = parse_args(args)?;
            db.save_bookmark(&a.bookmark).await?;
            ok_json(())
        }
        "list_bookmarks" => ok_json(db.list_bookmarks().await?),
        "delete_bookmark" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(db.delete_bookmark(&a.id).await?)
        }

        // --- All 32 Geoprocessing Tools ---
        "run_buffer_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                raw_geojson: Option<String>,
                tab_id: String,
                distance_meters: f64,
                steps: usize,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::Buffer,
                    ToolParams {
                        distance_meters: Some(a.distance_meters),
                        steps: Some(a.steps),
                        ..Default::default()
                    },
                    a.dataset_id,
                    a.raw_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_convex_hull_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                raw_geojson: Option<String>,
                tab_id: String,
                #[serde(default)]
                per_feature: bool,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::ConvexHull,
                    ToolParams {
                        per_feature: a.per_feature,
                        ..Default::default()
                    },
                    a.dataset_id,
                    a.raw_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_centroid_tool"
        | "run_metrics_tool"
        | "run_mean_center_tool"
        | "run_median_center_tool"
        | "run_directional_mean_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                raw_geojson: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            let kind = match cmd {
                "run_centroid_tool" => ToolKind::Centroid,
                "run_metrics_tool" => ToolKind::Metrics,
                "run_mean_center_tool" => ToolKind::MeanCenter,
                "run_median_center_tool" => ToolKind::MedianCenter,
                _ => ToolKind::DirectionalMean,
            };
            ok_json(
                tool_service::run_tool(
                    db,
                    kind,
                    ToolParams::default(),
                    a.dataset_id,
                    a.raw_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_bounding_box_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                raw_geojson: Option<String>,
                tab_id: String,
                #[serde(default)]
                per_feature: bool,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::BoundingBox,
                    ToolParams {
                        per_feature: a.per_feature,
                        ..Default::default()
                    },
                    a.dataset_id,
                    a.raw_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_simplify_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                raw_geojson: Option<String>,
                tab_id: String,
                tolerance_deg: f64,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::Simplify,
                    ToolParams {
                        tolerance_deg: Some(a.tolerance_deg),
                        ..Default::default()
                    },
                    a.dataset_id,
                    a.raw_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_spatial_binning_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                raw_geojson: Option<String>,
                tab_id: String,
                grid_type: String,
                cell_size_km: f64,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::SpatialBinning,
                    ToolParams {
                        grid_type: Some(a.grid_type),
                        cell_size_km: Some(a.cell_size_km),
                        ..Default::default()
                    },
                    a.dataset_id,
                    a.raw_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_random_points_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                raw_geojson: Option<String>,
                tab_id: String,
                count: usize,
                #[serde(default)]
                restrict_to_polygons: bool,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::RandomPoints,
                    ToolParams {
                        count: Some(a.count),
                        restrict_to_polygons: a.restrict_to_polygons,
                        ..Default::default()
                    },
                    a.dataset_id,
                    a.raw_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_spatial_query_tool" => {
            #[derive(Deserialize)]
            struct A {
                source_dataset_id: Option<String>,
                source_geojson: Option<String>,
                filter_dataset_id: Option<String>,
                filter_geojson: Option<String>,
                spatial_relation: String,
                attribute_field: Option<String>,
                attribute_op: Option<String>,
                attribute_val: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::SpatialQuery,
                    ToolParams {
                        filter_dataset_id: a.filter_dataset_id,
                        filter_geojson: a.filter_geojson,
                        spatial_relation: Some(a.spatial_relation),
                        attribute_field: a.attribute_field,
                        attribute_op: a.attribute_op,
                        attribute_val: a.attribute_val,
                        ..Default::default()
                    },
                    a.source_dataset_id,
                    a.source_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_distance_matrix_tool" => {
            #[derive(Deserialize)]
            struct A {
                source_dataset_id: Option<String>,
                source_geojson: Option<String>,
                target_dataset_id: Option<String>,
                target_geojson: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::DistanceMatrix,
                    ToolParams {
                        filter_dataset_id: a.target_dataset_id,
                        filter_geojson: a.target_geojson,
                        ..Default::default()
                    },
                    a.source_dataset_id,
                    a.source_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_overlay_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                raw_geojson: Option<String>,
                overlay_dataset_id: Option<String>,
                operation: String,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::Overlay,
                    ToolParams {
                        filter_dataset_id: a.overlay_dataset_id,
                        operation: Some(a.operation),
                        ..Default::default()
                    },
                    a.dataset_id,
                    a.raw_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_dissolve_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                raw_geojson: Option<String>,
                group_field: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::Dissolve,
                    ToolParams {
                        group_field: a.group_field,
                        ..Default::default()
                    },
                    a.dataset_id,
                    a.raw_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_spatial_join_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                raw_geojson: Option<String>,
                join_dataset_id: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::SpatialJoin,
                    ToolParams {
                        filter_dataset_id: a.join_dataset_id,
                        ..Default::default()
                    },
                    a.dataset_id,
                    a.raw_geojson,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_morans_i_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                attribute_field: String,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::MoransI,
                    ToolParams {
                        attribute_field: Some(a.attribute_field),
                        ..Default::default()
                    },
                    a.dataset_id,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_getis_ord_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                attribute_field: String,
                band_meters: Option<f64>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::GetisOrd,
                    ToolParams {
                        attribute_field: Some(a.attribute_field),
                        band_meters: a.band_meters,
                        ..Default::default()
                    },
                    a.dataset_id,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_ols_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                attribute_field: String,
                explanatory_csv: String,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::OlsRegression,
                    ToolParams {
                        attribute_field: Some(a.attribute_field),
                        explanatory_csv: Some(a.explanatory_csv),
                        ..Default::default()
                    },
                    a.dataset_id,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_idw_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                attribute_field: String,
                idw_power: Option<f64>,
                cell_size_km: Option<f64>,
                max_neighbors: Option<usize>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::Idw,
                    ToolParams {
                        attribute_field: Some(a.attribute_field),
                        idw_power: a.idw_power,
                        cell_size_km: a.cell_size_km,
                        max_neighbors: a.max_neighbors,
                        ..Default::default()
                    },
                    a.dataset_id,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_kriging_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                attribute_field: String,
                variogram_model: Option<String>,
                cell_size_km: Option<f64>,
                max_neighbors: Option<usize>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::Kriging,
                    ToolParams {
                        attribute_field: Some(a.attribute_field),
                        variogram_model: a.variogram_model,
                        cell_size_km: a.cell_size_km,
                        max_neighbors: a.max_neighbors,
                        ..Default::default()
                    },
                    a.dataset_id,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_shortest_path_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                start_lng: f64,
                start_lat: f64,
                end_lng: f64,
                end_lat: f64,
                algorithm: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::ShortestPath,
                    ToolParams {
                        start_lng: Some(a.start_lng),
                        start_lat: Some(a.start_lat),
                        end_lng: Some(a.end_lng),
                        end_lat: Some(a.end_lat),
                        algorithm: a.algorithm,
                        ..Default::default()
                    },
                    a.dataset_id,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_service_area_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                start_lng: f64,
                start_lat: f64,
                max_distance_m: f64,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::ServiceArea,
                    ToolParams {
                        start_lng: Some(a.start_lng),
                        start_lat: Some(a.start_lat),
                        max_distance_m: Some(a.max_distance_m),
                        ..Default::default()
                    },
                    a.dataset_id,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_od_matrix_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                filter_dataset_id: Option<String>,
                target_dataset_id: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::OdMatrix,
                    ToolParams {
                        filter_dataset_id: a.filter_dataset_id,
                        target_dataset_id: a.target_dataset_id,
                        ..Default::default()
                    },
                    a.dataset_id,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_topology_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                operation: String,
                filter_dataset_id: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::TopologyCheck,
                    ToolParams {
                        operation: Some(a.operation),
                        filter_dataset_id: a.filter_dataset_id,
                        ..Default::default()
                    },
                    a.dataset_id,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_join_csv_tool" => {
            #[derive(Deserialize)]
            struct A {
                dataset_id: Option<String>,
                key_field: String,
                csv_text: String,
                csv_key: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::JoinCsv,
                    ToolParams {
                        key_field: Some(a.key_field),
                        csv_text: Some(a.csv_text),
                        csv_key: a.csv_key,
                        ..Default::default()
                    },
                    a.dataset_id,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_slope_tool" => {
            #[derive(Deserialize)]
            struct A {
                raster_id: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::Slope,
                    ToolParams {
                        raster_id: a.raster_id,
                        ..Default::default()
                    },
                    None,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_hillshade_tool" => {
            #[derive(Deserialize)]
            struct A {
                raster_id: Option<String>,
                azimuth: Option<f64>,
                altitude: Option<f64>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::Hillshade,
                    ToolParams {
                        raster_id: a.raster_id,
                        azimuth: a.azimuth,
                        altitude: a.altitude,
                        ..Default::default()
                    },
                    None,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_raster_calculator_tool" => {
            #[derive(Deserialize)]
            struct A {
                raster_id: Option<String>,
                expression: String,
                second_raster_id: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::RasterCalculator,
                    ToolParams {
                        raster_id: a.raster_id,
                        expression: Some(a.expression),
                        second_raster_id: a.second_raster_id,
                        ..Default::default()
                    },
                    None,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_d8_tool" => {
            #[derive(Deserialize)]
            struct A {
                raster_id: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::D8Flow,
                    ToolParams {
                        raster_id: a.raster_id,
                        ..Default::default()
                    },
                    None,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_zonal_stats_tool" => {
            #[derive(Deserialize)]
            struct A {
                raster_id: Option<String>,
                filter_dataset_id: Option<String>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::ZonalStats,
                    ToolParams {
                        raster_id: a.raster_id,
                        filter_dataset_id: a.filter_dataset_id,
                        ..Default::default()
                    },
                    None,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        "run_viewshed_tool" => {
            #[derive(Deserialize)]
            struct A {
                raster_id: Option<String>,
                observer_lng: f64,
                observer_lat: f64,
                observer_height_m: Option<f64>,
                tab_id: String,
            }
            let a: A = parse_args(args)?;
            ok_json(
                tool_service::run_tool(
                    db,
                    ToolKind::Viewshed,
                    ToolParams {
                        raster_id: a.raster_id,
                        observer_lng: Some(a.observer_lng),
                        observer_lat: Some(a.observer_lat),
                        observer_height_m: a.observer_height_m,
                        ..Default::default()
                    },
                    None,
                    None,
                    a.tab_id,
                )
                .await?,
            )
        }
        other => Err(AppError::NotFound(format!("unknown command '{other}'"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn send_raw(addr: SocketAddr, req: &str) -> (u16, String) {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        stream.read_to_end(&mut resp).await.unwrap();
        let text = String::from_utf8_lossy(&resp).into_owned();
        let status: u16 = text
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let body = text
            .split_once("\r\n\r\n")
            .map(|(_, b)| b.to_string())
            .unwrap_or_default();
        (status, body)
    }

    #[tokio::test]
    async fn test_http_bridge_security_and_invoke_roundtrip() {
        let db_dir = tempfile::tempdir().unwrap();
        let dist_dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dist_dir.path().join("index.html"),
            "<!doctype html><html><head><title>GeoViz</title></head><body>ok</body></html>",
        )
        .unwrap();

        let db = AppDb::init(Some(db_dir.path().to_path_buf()))
            .await
            .unwrap();
        let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let token = "test-secret-bridge-token".to_string();

        let state = BridgeState {
            db,
            token: Arc::new(token.clone()),
            dist_dir: dist_dir.path().to_path_buf(),
            bound_port: addr.port(),
        };
        let app = build_router(state);
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let host = format!("127.0.0.1:{}", addr.port());

        // 1. Health endpoint
        let (st, body) = send_raw(
            addr,
            &format!("GET /api/health HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(st, 200);
        assert!(body.contains("\"status\":\"ok\""));

        // 2. Index HTML injects window.__GEOVIZ_TOKEN__
        let (st, html) = send_raw(
            addr,
            &format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(st, 200);
        assert!(html.contains("window.__GEOVIZ_TOKEN__=\"test-secret-bridge-token\""));

        // 3. Missing auth token -> 401
        let (st, _) = send_raw(
            addr,
            &format!(
                "POST /api/invoke/get_system_info HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            ),
        )
        .await;
        assert_eq!(st, 401);

        // 4. Foreign Origin -> 403
        let (st, _) = send_raw(
            addr,
            &format!(
                "POST /api/invoke/get_system_info HTTP/1.1\r\nHost: {host}\r\nOrigin: https://evil.example\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            ),
        )
        .await;
        assert_eq!(st, 403);

        // 5. Foreign Host (DNS rebinding guard) -> 403
        let (st, _) = send_raw(
            addr,
            &format!(
                "POST /api/invoke/get_system_info HTTP/1.1\r\nHost: evil.example\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            ),
        )
        .await;
        assert_eq!(st, 403);

        // 6. Valid Bearer token invoke get_system_info -> 200 with raw SystemInfo JSON
        let (st, body) = send_raw(
            addr,
            &format!(
                "POST /api/invoke/get_system_info HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            ),
        )
        .await;
        assert_eq!(st, 200);
        let info: SystemInfo = serde_json::from_str(&body).unwrap();
        assert_eq!(info.active_mode, "http-bridge");

        // 7. Create sample dataset + reproject with integer EPSG codes -> 200
        let sample_payload = r#"{"preset":"world_cities"}"#;
        let (st, body) = send_raw(
            addr,
            &format!(
                "POST /api/invoke/create_sample_dataset HTTP/1.1\r\nHost: {host}\r\nX-GeoViz-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sample_payload}",
                sample_payload.len()
            ),
        )
        .await;
        assert_eq!(st, 200);
        let sample: SampleDatasetOutcome = serde_json::from_str(&body).unwrap();
        let ds_id = sample.dataset.unwrap().id;

        let reproj_payload =
            format!(r#"{{"dataset_id":"{ds_id}","source_epsg":4326,"target_epsg":3857}}"#);
        let (st, body) = send_raw(
            addr,
            &format!(
                "POST /api/invoke/reproject_dataset HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reproj_payload}",
                reproj_payload.len()
            ),
        )
        .await;
        assert_eq!(st, 200, "reproject_dataset failed: {body}");
        assert!(body.contains("\"dataset\""));

        // 8. Unknown command -> 404 with { "error": "..." }
        let (st, body) = send_raw(
            addr,
            &format!(
                "POST /api/invoke/does_not_exist HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            ),
        )
        .await;
        assert_eq!(st, 404);
        assert!(body.contains("\"error\""));

        server.abort();
    }
}
