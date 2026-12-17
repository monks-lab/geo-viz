//! High-level v4 backend services shared 1:1 between Tauri IPC commands and
//! the optional dev/test Axum HTTP bridge.

use crate::db::AppDb;
use crate::error::{AppError, AppResult};
use crate::gis::attribute_engine;
use crate::gis::classification::{
    compute_breaks_with_ramp, compute_categorical_breaks, numeric_values, ClassBreak,
    ClassificationMethod,
};
use crate::gis::format_convert;
use crate::gis::mesh3d;
use crate::gis::metrics;
use crate::gis::parser::{analyze_feature_collection, parse_geojson_str};
use crate::gis::raster;
use crate::gis::reproject;
use crate::gis::samples;
use crate::gis::spatial_search;
use crate::gis::validate::{now_rfc3339, validate_payload_size, MAX_IMPORT_PAYLOAD_BYTES};
use crate::models::*;
use crate::services::dataset_service::{self, ImportOutcome, StylePreset};
use crate::services::tool_service::{self, ToolKind, ToolParams};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};

/// Format conversion on raw text payloads.
pub async fn convert_format(
    input_format: String,
    output_format: String,
    content: String,
) -> AppResult<FormatConvertResult> {
    tokio::task::spawn_blocking(move || {
        format_convert::convert_format(&input_format, &output_format, &content)
            .map_err(AppError::Parse)
    })
    .await?
}

/// Export a persisted dataset to `geojson`, `csv`, `wkt`, `kml`, or `gpx`.
pub async fn export_dataset(
    db: &AppDb,
    dataset_id: &str,
    format: String,
) -> AppResult<FormatConvertResult> {
    let detail = db
        .get_dataset_detail(dataset_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("dataset '{dataset_id}' was not found")))?;
    let raw = detail.geojson;
    tokio::task::spawn_blocking(move || {
        format_convert::convert_format("geojson", &format, &raw).map_err(AppError::Analysis)
    })
    .await?
}

/// Compute symbology class breaks (Equal Interval, Quantile, Jenks, StdDev, Categorical).
pub async fn compute_class_breaks(
    db: &AppDb,
    dataset_id: &str,
    field: String,
    method: String,
    num_classes: usize,
    ramp: Option<String>,
) -> AppResult<Vec<ClassBreak>> {
    let detail = db
        .get_dataset_detail(dataset_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("dataset '{dataset_id}' was not found")))?;
    let ramp = ramp.unwrap_or_else(|| "viridis".into());

    tokio::task::spawn_blocking(move || {
        let parsed = parse_geojson_str(&detail.geojson)
            .map_err(|e| AppError::Parse(format!("stored dataset is invalid: {e}")))?;
        let parsed_method = ClassificationMethod::parse(&method).map_err(AppError::Parse)?;
        if parsed_method == ClassificationMethod::Categorical {
            compute_categorical_breaks(&parsed.feature_collection, &field, num_classes, &ramp)
                .map_err(AppError::Analysis)
        } else {
            let values = numeric_values(&parsed.feature_collection, &field);
            compute_breaks_with_ramp(&values, parsed_method, num_classes, &ramp)
                .map_err(AppError::Analysis)
        }
    })
    .await?
}

/// Backend-paginated, backend-searched, numeric-sorted feature table query.
pub async fn query_dataset_features(
    db: &AppDb,
    dataset_id: &str,
    search: Option<String>,
    sort_by: Option<String>,
    sort_dir: Option<String>,
    offset: usize,
    limit: usize,
) -> AppResult<FeatureQueryPage> {
    let detail = db
        .get_dataset_detail(dataset_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("dataset '{dataset_id}' was not found")))?;
    tokio::task::spawn_blocking(move || -> AppResult<FeatureQueryPage> {
        let fc = tool_service::parse_fc(&detail.geojson)?;
        Ok(attribute_engine::query_dataset_features(
            &fc,
            search.as_deref(),
            sort_by.as_deref(),
            sort_dir.as_deref(),
            offset,
            limit,
        ))
    })
    .await?
}

/// Compute column statistics in Rust.
pub async fn compute_column_stats(
    db: &AppDb,
    dataset_id: &str,
    field: String,
) -> AppResult<ColumnStats> {
    let detail = db
        .get_dataset_detail(dataset_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("dataset '{dataset_id}' was not found")))?;
    tokio::task::spawn_blocking(move || -> AppResult<ColumnStats> {
        let fc = tool_service::parse_fc(&detail.geojson)?;
        attribute_engine::compute_column_stats(&fc, &field).map_err(AppError::Analysis)
    })
    .await?
}

/// Edit a single feature's attribute map and persist updated dataset metadata.
pub async fn edit_feature_properties(
    db: &AppDb,
    dataset_id: &str,
    feature_index: usize,
    properties: Map<String, JsonValue>,
) -> AppResult<DatasetSummary> {
    let mut detail = db
        .get_dataset_detail(dataset_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("dataset '{dataset_id}' was not found")))?;

    let raw = detail.geojson.clone();
    let (new_geojson, parsed) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let fc = tool_service::parse_fc(&raw)?;
        let updated = attribute_engine::edit_feature_properties(fc, feature_index, properties)
            .map_err(AppError::Validation)?;
        let parsed = analyze_feature_collection(updated).map_err(AppError::Analysis)?;
        let json = serde_json::to_string(&parsed.feature_collection)?;
        Ok((json, parsed))
    })
    .await??;

    detail.geojson = new_geojson;
    detail.feature_count = parsed.feature_count;
    detail.geom_types = parsed.geom_types;
    detail.bbox = parsed.bbox;
    detail.properties_schema = parsed.properties_schema;
    detail.updated_at = now_rfc3339();
    db.save_dataset(&detail).await?;

    Ok(DatasetSummary {
        id: detail.id,
        name: detail.name,
        format: detail.format,
        feature_count: detail.feature_count,
        geom_types: detail.geom_types,
        bbox: detail.bbox,
        properties_schema: detail.properties_schema,
        created_at: detail.created_at,
        updated_at: detail.updated_at,
    })
}

/// Delete features by index from a stored dataset and update metadata.
pub async fn delete_dataset_features(
    db: &AppDb,
    dataset_id: &str,
    feature_indices: Vec<usize>,
) -> AppResult<DatasetSummary> {
    let mut detail = db
        .get_dataset_detail(dataset_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("dataset '{dataset_id}' was not found")))?;

    let raw = detail.geojson.clone();
    let (new_geojson, parsed) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let fc = tool_service::parse_fc(&raw)?;
        let updated = attribute_engine::delete_dataset_features(fc, &feature_indices)
            .map_err(AppError::Validation)?;
        let parsed = analyze_feature_collection(updated).map_err(AppError::Analysis)?;
        let json = serde_json::to_string(&parsed.feature_collection)?;
        Ok((json, parsed))
    })
    .await??;

    detail.geojson = new_geojson;
    detail.feature_count = parsed.feature_count;
    detail.geom_types = parsed.geom_types;
    detail.bbox = parsed.bbox;
    detail.properties_schema = parsed.properties_schema;
    detail.updated_at = now_rfc3339();
    db.save_dataset(&detail).await?;

    Ok(DatasetSummary {
        id: detail.id,
        name: detail.name,
        format: detail.format,
        feature_count: detail.feature_count,
        geom_types: detail.geom_types,
        bbox: detail.bbox,
        properties_schema: detail.properties_schema,
        created_at: detail.created_at,
        updated_at: detail.updated_at,
    })
}

/// Geodesic distance/area/perimeter/bearing measurement in Rust.
pub fn measure_geometry(mode: &str, coords: &[[f64; 2]]) -> AppResult<MeasureResult> {
    metrics::measure_geometry(mode, coords).map_err(AppError::Validation)
}

/// Generate a local-meter 3D terrain mesh from a stored raster DEM.
pub async fn generate_terrain_mesh(
    db: &AppDb,
    raster_id: &str,
    max_res: Option<usize>,
    vertical_exaggeration: Option<f64>,
) -> AppResult<TerrainMeshResult> {
    let grid = tool_service::load_raster(db, Some(raster_id), "3D terrain mesh").await?;
    let max_res = max_res.unwrap_or(128);
    let exag = vertical_exaggeration.unwrap_or(1.5);
    tokio::task::spawn_blocking(move || {
        mesh3d::generate_terrain_mesh(&grid, max_res, exag).map_err(AppError::Analysis)
    })
    .await?
}

/// Generate a local-meter 3D vector extrusion mesh from a stored dataset.
pub async fn generate_extrusion_mesh(
    db: &AppDb,
    dataset_id: &str,
    height_field: Option<String>,
    height_scale: Option<f64>,
    color_field: Option<String>,
    ramp: Option<String>,
) -> AppResult<ExtrusionMeshResult> {
    let detail = db
        .get_dataset_detail(dataset_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("dataset '{dataset_id}' was not found")))?;
    let scale = height_scale.unwrap_or(1.0);
    let ramp = ramp.unwrap_or_else(|| "viridis".into());

    tokio::task::spawn_blocking(move || -> AppResult<ExtrusionMeshResult> {
        let fc = tool_service::parse_fc(&detail.geojson)?;
        mesh3d::generate_extrusion_mesh(
            &fc,
            height_field.as_deref(),
            scale,
            color_field.as_deref(),
            &ramp,
        )
        .map_err(AppError::Analysis)
    })
    .await?
}

/// Sample an elevation cross-section profile along a geographic polyline.
pub async fn extract_elevation_profile(
    db: &AppDb,
    raster_id: &str,
    coords: Vec<[f64; 2]>,
    samples: Option<usize>,
) -> AppResult<ElevationProfileResult> {
    let grid = tool_service::load_raster(db, Some(raster_id), "elevation profile").await?;
    let n_samples = samples.unwrap_or(64);
    tokio::task::spawn_blocking(move || {
        raster::extract_elevation_profile(&grid, &coords, n_samples).map_err(AppError::Analysis)
    })
    .await?
}

/// Extract Marching Squares contour lines from a raster DEM.
pub async fn generate_contours(
    db: &AppDb,
    raster_id: String,
    interval: f64,
    layer_name: Option<String>,
) -> AppResult<SpatialAnalysisResult> {
    let mut res = tool_service::run_tool(
        db,
        ToolKind::Contours,
        ToolParams {
            raster_id: Some(raster_id),
            contour_interval: Some(interval),
            ..Default::default()
        },
        None,
        None,
        "contours".into(),
    )
    .await?;
    if let Some(custom) = layer_name.filter(|s| !s.trim().is_empty()) {
        res.layer_name = custom;
    }
    Ok(res)
}

/// Pure-Rust CRS reprojection (`proj4rs`), provisioning a new reprojected dataset + layer.
pub async fn reproject_dataset(
    db: &AppDb,
    dataset_id: &str,
    source_epsg: String,
    target_epsg: String,
    output_name: Option<String>,
) -> AppResult<ImportOutcome> {
    let detail = db
        .get_dataset_detail(dataset_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("dataset '{dataset_id}' was not found")))?;

    let display_name = output_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{} ({target_epsg})", detail.name));

    let raw = detail.geojson;
    let parsed = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let fc = tool_service::parse_fc(&raw)?;
        let reprojected = reproject::reproject_feature_collection(&fc, &source_epsg, &target_epsg)
            .map_err(AppError::Analysis)?;
        analyze_feature_collection(reprojected).map_err(AppError::Analysis)
    })
    .await??;

    dataset_service::persist_and_provision(
        db,
        parsed,
        Some(display_name),
        "geojson",
        StylePreset::Result,
    )
    .await
}

/// R-tree k-nearest feature search.
pub async fn query_nearest_features(
    db: &AppDb,
    dataset_id: &str,
    lng: f64,
    lat: f64,
    k: usize,
) -> AppResult<SpatialSearchResult> {
    let detail = db
        .get_dataset_detail(dataset_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("dataset '{dataset_id}' was not found")))?;
    tokio::task::spawn_blocking(move || -> AppResult<SpatialSearchResult> {
        let fc = tool_service::parse_fc(&detail.geojson)?;
        spatial_search::query_nearest_features(&fc, lng, lat, k).map_err(AppError::Analysis)
    })
    .await?
}

/// R-tree within-radius feature search.
pub async fn query_within_radius(
    db: &AppDb,
    dataset_id: &str,
    lng: f64,
    lat: f64,
    radius_meters: f64,
) -> AppResult<SpatialSearchResult> {
    let detail = db
        .get_dataset_detail(dataset_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("dataset '{dataset_id}' was not found")))?;
    tokio::task::spawn_blocking(move || -> AppResult<SpatialSearchResult> {
        let fc = tool_service::parse_fc(&detail.geojson)?;
        spatial_search::query_within_radius(&fc, lng, lat, radius_meters)
            .map_err(AppError::Analysis)
    })
    .await?
}

// ---------------------------------------------------------------------------
// Workspace Project Bundle Export / Import
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProjectBundle {
    schema_version: u32,
    exported_at: String,
    #[serde(default)]
    settings: Option<AppSettings>,
    #[serde(default)]
    datasets: Vec<DatasetDetail>,
    #[serde(default)]
    layers: Vec<Layer>,
    #[serde(default)]
    bookmarks: Vec<MapBookmark>,
}

pub async fn export_project_bundle(db: &AppDb) -> AppResult<String> {
    let bundle = ProjectBundle {
        schema_version: 4,
        exported_at: now_rfc3339(),
        settings: Some(db.get_settings().await?),
        datasets: db.list_dataset_details().await?,
        layers: db.list_layers().await?,
        bookmarks: db.list_bookmarks().await?,
    };
    Ok(serde_json::to_string_pretty(&bundle)?)
}

pub async fn import_project_bundle(
    db: &AppDb,
    bundle_json: &str,
) -> AppResult<ProjectBundleImportResult> {
    validate_payload_size(
        bundle_json.len(),
        MAX_IMPORT_PAYLOAD_BYTES,
        "Project bundle",
    )
    .map_err(AppError::Validation)?;
    let bundle: ProjectBundle = serde_json::from_str(bundle_json)?;

    let mut datasets_imported = 0usize;
    for ds in &bundle.datasets {
        // Validate embedded GeoJSON before saving.
        let _ = parse_geojson_str(&ds.geojson).map_err(AppError::Parse)?;
        db.save_dataset(ds).await?;
        datasets_imported += 1;
    }

    let mut layers_imported = 0usize;
    for layer in &bundle.layers {
        db.save_layer(layer).await?;
        layers_imported += 1;
    }

    let mut bookmarks_imported = 0usize;
    for bm in &bundle.bookmarks {
        db.save_bookmark(bm).await?;
        bookmarks_imported += 1;
    }

    let settings_restored = if let Some(ref s) = bundle.settings {
        db.save_settings(s).await?;
        true
    } else {
        false
    };

    Ok(ProjectBundleImportResult {
        datasets_imported,
        layers_imported,
        bookmarks_imported,
        settings_restored,
    })
}

// ---------------------------------------------------------------------------
// Offline Sample Datasets & System Diagnostics
// ---------------------------------------------------------------------------

pub async fn create_sample_dataset(db: &AppDb, preset: &str) -> AppResult<SampleDatasetOutcome> {
    match preset.trim().to_ascii_lowercase().as_str() {
        "world_cities" => {
            let parsed = tokio::task::spawn_blocking(|| {
                analyze_feature_collection(samples::world_cities_fc()).map_err(AppError::Analysis)
            })
            .await??;
            let outcome = dataset_service::persist_and_provision(
                db,
                parsed,
                Some("World Cities (24)".into()),
                "geojson",
                StylePreset::Input,
            )
            .await?;
            Ok(SampleDatasetOutcome {
                dataset: Some(outcome.dataset),
                layer: Some(outcome.layer),
                raster: None,
            })
        }
        "urban_districts" => {
            let parsed = tokio::task::spawn_blocking(|| {
                analyze_feature_collection(samples::urban_districts_fc())
                    .map_err(AppError::Analysis)
            })
            .await??;
            let outcome = dataset_service::persist_and_provision(
                db,
                parsed,
                Some("Urban Districts (12)".into()),
                "geojson",
                StylePreset::Input,
            )
            .await?;
            Ok(SampleDatasetOutcome {
                dataset: Some(outcome.dataset),
                layer: Some(outcome.layer),
                raster: None,
            })
        }
        "road_network" => {
            let parsed = tokio::task::spawn_blocking(|| {
                analyze_feature_collection(samples::road_network_fc()).map_err(AppError::Analysis)
            })
            .await??;
            let outcome = dataset_service::persist_and_provision(
                db,
                parsed,
                Some("Urban Road Network".into()),
                "geojson",
                StylePreset::Input,
            )
            .await?;
            Ok(SampleDatasetOutcome {
                dataset: Some(outcome.dataset),
                layer: Some(outcome.layer),
                raster: None,
            })
        }
        "alpine_dem" => {
            let tiff_bytes =
                tokio::task::spawn_blocking(samples::alpine_dem_geotiff_bytes).await?;
            let summary =
                tool_service::import_raster(db, Some("Alpine Massif DEM (64x64)".into()), &tiff_bytes)
                    .await?;
            Ok(SampleDatasetOutcome {
                dataset: None,
                layer: None,
                raster: Some(summary),
            })
        }
        other => Err(AppError::Validation(format!(
            "unknown sample preset '{other}' (expected world_cities, urban_districts, road_network, or alpine_dem)"
        ))),
    }
}

pub fn get_system_info(db: &AppDb, active_mode: &str) -> SystemInfo {
    let cpu_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    SystemInfo {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        rust_edition: "2021".to_string(),
        sqlite_version: db.sqlite_version().to_string(),
        cpu_threads,
        wal_enabled: db.wal_enabled(),
        active_mode: active_mode.to_string(),
    }
}
