//! Geoprocessing execution engine.
//!
//! Runs ALL CPU-intensive vector and raster computation on `tokio::task::spawn_blocking`,
//! preserves raster `nodata`, logs compact sanitized history entries (without
//! multi-MB inline payloads), and populates `structured_metrics` + `run_id`.

use crate::db::AppDb;
use crate::error::{AppError, AppResult};
use crate::gis::raster::RasterGrid;
use crate::gis::validate::now_rfc3339;
use crate::gis::{
    bbox::calculate_bounding_boxes, buffer::calculate_buffer, centroid::calculate_centroids,
    convex_hull::calculate_convex_hull, distance_matrix::calculate_nearest_neighbors,
    geostatistics, metrics::calculate_metrics, network, parser::parse_geojson_str,
    random_points::generate_random_points, raster, simplify::simplify_geometries,
    spatial_binning::calculate_spatial_binning, spatial_query::execute_spatial_query,
    spatial_statistics, table_join, topology,
};
use crate::models::{CalculationHistory, RasterSummary, SpatialAnalysisResult, StructuredMetric};
use geojson::{FeatureCollection, GeoJson};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::time::Instant;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Buffer,
    ConvexHull,
    Centroid,
    BoundingBox,
    Simplify,
    Metrics,
    SpatialQuery,
    SpatialBinning,
    DistanceMatrix,
    RandomPoints,
    Overlay,
    Dissolve,
    SpatialJoin,
    MeanCenter,
    MedianCenter,
    DirectionalMean,
    MoransI,
    GetisOrd,
    OlsRegression,
    Idw,
    Kriging,
    ShortestPath,
    ServiceArea,
    OdMatrix,
    TopologyCheck,
    JoinCsv,
    Slope,
    Hillshade,
    RasterCalculator,
    D8Flow,
    ZonalStats,
    Viewshed,
    Contours,
}

impl ToolKind {
    pub fn title(self) -> &'static str {
        match self {
            ToolKind::Buffer => "Buffer Analysis",
            ToolKind::ConvexHull => "Convex Hull",
            ToolKind::Centroid => "Centroids / Centers of Mass",
            ToolKind::BoundingBox => "Bounding Box / Envelope",
            ToolKind::Simplify => "Douglas-Peucker Simplification",
            ToolKind::Metrics => "Area, Length & Attribute Metrics",
            ToolKind::SpatialQuery => "Spatial Query & Filter",
            ToolKind::SpatialBinning => "Spatial Binning & Density",
            ToolKind::DistanceMatrix => "Nearest Neighbor Distance",
            ToolKind::RandomPoints => "Random Point Generator",
            ToolKind::Overlay => "Overlay Analysis",
            ToolKind::Dissolve => "Dissolve & Union",
            ToolKind::SpatialJoin => "Spatial Join",
            ToolKind::MeanCenter => "Mean Center",
            ToolKind::MedianCenter => "Median Center",
            ToolKind::DirectionalMean => "Linear Directional Mean",
            ToolKind::MoransI => "Global Moran's I",
            ToolKind::GetisOrd => "Hot Spot Analysis (Getis-Ord Gi*)",
            ToolKind::OlsRegression => "OLS Regression",
            ToolKind::Idw => "IDW Interpolation",
            ToolKind::Kriging => "Ordinary Kriging",
            ToolKind::ShortestPath => "Shortest Path (Dijkstra / A*)",
            ToolKind::ServiceArea => "Service Area",
            ToolKind::OdMatrix => "OD Cost Matrix",
            ToolKind::TopologyCheck => "Topology Validation",
            ToolKind::JoinCsv => "CSV Attribute Join",
            ToolKind::Slope => "Slope Surface",
            ToolKind::Hillshade => "Hillshade",
            ToolKind::RasterCalculator => "Raster Calculator",
            ToolKind::D8Flow => "D8 Flow Direction & Accumulation",
            ToolKind::ZonalStats => "Zonal Statistics",
            ToolKind::Viewshed => "Viewshed",
            ToolKind::Contours => "Contour Lines",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ToolKind::Buffer => "buffer",
            ToolKind::ConvexHull => "convex_hull",
            ToolKind::Centroid => "centroid",
            ToolKind::BoundingBox => "bbox",
            ToolKind::Simplify => "simplify",
            ToolKind::Metrics => "metrics",
            ToolKind::SpatialQuery => "spatial_query",
            ToolKind::SpatialBinning => "spatial_binning",
            ToolKind::DistanceMatrix => "distance_matrix",
            ToolKind::RandomPoints => "random_points",
            ToolKind::Overlay => "overlay",
            ToolKind::Dissolve => "dissolve",
            ToolKind::SpatialJoin => "spatial_join",
            ToolKind::MeanCenter => "mean_center",
            ToolKind::MedianCenter => "median_center",
            ToolKind::DirectionalMean => "directional_mean",
            ToolKind::MoransI => "morans_i",
            ToolKind::GetisOrd => "getis_ord",
            ToolKind::OlsRegression => "ols_regression",
            ToolKind::Idw => "idw",
            ToolKind::Kriging => "kriging",
            ToolKind::ShortestPath => "shortest_path",
            ToolKind::ServiceArea => "service_area",
            ToolKind::OdMatrix => "od_matrix",
            ToolKind::TopologyCheck => "topology_check",
            ToolKind::JoinCsv => "join_csv",
            ToolKind::Slope => "slope",
            ToolKind::Hillshade => "hillshade",
            ToolKind::RasterCalculator => "raster_calculator",
            ToolKind::D8Flow => "d8_flow",
            ToolKind::ZonalStats => "zonal_stats",
            ToolKind::Viewshed => "viewshed",
            ToolKind::Contours => "contours",
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ToolParams {
    pub distance_meters: Option<f64>,
    pub steps: Option<usize>,
    #[serde(default)]
    pub per_feature: bool,
    pub tolerance_deg: Option<f64>,
    pub grid_type: Option<String>,
    pub cell_size_km: Option<f64>,
    pub count: Option<usize>,
    #[serde(default)]
    pub restrict_to_polygons: bool,
    pub filter_dataset_id: Option<String>,
    pub filter_geojson: Option<String>,
    pub spatial_relation: Option<String>,
    pub attribute_field: Option<String>,
    pub attribute_op: Option<String>,
    pub attribute_val: Option<String>,
    pub operation: Option<String>,
    pub group_field: Option<String>,
    pub explanatory_csv: Option<String>,
    pub band_meters: Option<f64>,
    pub idw_power: Option<f64>,
    pub max_neighbors: Option<usize>,
    pub variogram_model: Option<String>,
    pub start_lng: Option<f64>,
    pub start_lat: Option<f64>,
    pub end_lng: Option<f64>,
    pub end_lat: Option<f64>,
    pub algorithm: Option<String>,
    pub max_distance_m: Option<f64>,
    pub target_dataset_id: Option<String>,
    pub key_field: Option<String>,
    pub csv_key: Option<String>,
    pub csv_text: Option<String>,
    pub raster_id: Option<String>,
    pub second_raster_id: Option<String>,
    pub expression: Option<String>,
    pub azimuth: Option<f64>,
    pub altitude: Option<f64>,
    pub observer_lng: Option<f64>,
    pub observer_lat: Option<f64>,
    pub observer_height_m: Option<f64>,
    pub contour_interval: Option<f64>,
}

impl ToolParams {
    /// Strip bulky inline payloads (`filter_geojson`, `csv_text`) before logging
    /// parameters to the SQLite `calculations` history table.
    fn compact_for_history(&self) -> JsonValue {
        let mut copy = self.clone();
        if let Some(ref raw) = copy.filter_geojson {
            if raw.len() > 256 {
                copy.filter_geojson = Some(format!("<inline GeoJSON {} bytes>", raw.len()));
            }
        }
        if let Some(ref csv) = copy.csv_text {
            if csv.len() > 256 {
                copy.csv_text = Some(format!("<inline CSV {} bytes>", csv.len()));
            }
        }
        serde_json::to_value(copy).unwrap_or(JsonValue::Null)
    }
}

/// Execute a geoprocessing tool end-to-end on the blocking threadpool.
#[tracing::instrument(skip(db, params, raw_geojson), fields(tool = kind.key()))]
pub async fn run_tool(
    db: &AppDb,
    kind: ToolKind,
    params: ToolParams,
    dataset_id: Option<String>,
    raw_geojson: Option<String>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    let started = Instant::now();

    if is_raster_kind(kind) {
        return run_raster_tool(db, kind, params, tab_id, started).await;
    }

    let fc = resolve_fc(db, dataset_id.as_deref(), raw_geojson.as_deref()).await?;
    let filter_fc = resolve_filter_fc(db, kind, &params).await?;
    let destinations = resolve_destinations_fc(db, kind, &params).await?;

    let params_for_compute = params.clone();
    let (out_fc, summary, output_geojson) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let (out_fc, summary) =
            compute_sync(kind, &fc, filter_fc, destinations, &params_for_compute)?;
        let output_geojson = serde_json::to_string(&out_fc)?;
        Ok((out_fc, summary, output_geojson))
    })
    .await??;

    let elapsed = started.elapsed().as_millis() as i64;
    let run_id = Uuid::new_v4().to_string();
    let structured_metrics = build_structured_metrics(&summary);
    let layer_name = layer_name_for(kind, &params, out_fc.features.len());

    let result = SpatialAnalysisResult {
        tool_name: kind.title().to_string(),
        layer_name,
        output_geojson,
        feature_count: out_fc.features.len(),
        execution_time_ms: elapsed,
        summary_metrics: summary.clone(),
        structured_metrics,
        run_id: Some(run_id.clone()),
    };

    let _ = db
        .log_calculation(&CalculationHistory {
            id: run_id,
            tab_id,
            tool_name: kind.key().to_string(),
            parameters_json: params.compact_for_history().to_string(),
            result_summary_json: summary.to_string(),
            execution_time_ms: elapsed,
            created_at: now_rfc3339(),
        })
        .await;

    Ok(result)
}

async fn resolve_fc(
    db: &AppDb,
    dataset_id: Option<&str>,
    raw_geojson: Option<&str>,
) -> AppResult<FeatureCollection> {
    if let Some(raw) = raw_geojson {
        if !raw.trim().is_empty() {
            let owned = raw.to_string();
            return tokio::task::spawn_blocking(move || parse_fc(&owned)).await?;
        }
    }
    if let Some(id) = dataset_id {
        if !id.trim().is_empty() {
            if let Some(detail) = db.get_dataset_detail(id).await? {
                let raw = detail.geojson;
                return tokio::task::spawn_blocking(move || parse_fc(&raw)).await?;
            }
            return Err(AppError::NotFound(format!("dataset '{id}' was not found")));
        }
    }
    Err(AppError::Parse(
        "no dataset ID or GeoJSON payload provided".into(),
    ))
}

async fn resolve_filter_fc(
    db: &AppDb,
    kind: ToolKind,
    params: &ToolParams,
) -> AppResult<Option<FeatureCollection>> {
    if !matches!(
        kind,
        ToolKind::SpatialQuery
            | ToolKind::DistanceMatrix
            | ToolKind::Overlay
            | ToolKind::SpatialJoin
            | ToolKind::TopologyCheck
            | ToolKind::OdMatrix
            | ToolKind::ZonalStats
    ) {
        return Ok(None);
    }
    if let Some(raw) = params.filter_geojson.as_deref() {
        if !raw.trim().is_empty() {
            let owned = raw.to_string();
            return tokio::task::spawn_blocking(move || parse_fc(&owned).map(Some)).await?;
        }
    }
    if let Some(id) = params.filter_dataset_id.as_deref() {
        if !id.trim().is_empty() {
            return match db.get_dataset_detail(id).await? {
                Some(d) => {
                    let raw = d.geojson;
                    tokio::task::spawn_blocking(move || parse_fc(&raw).map(Some)).await?
                }
                None => Err(AppError::NotFound(format!(
                    "filter dataset '{id}' was not found"
                ))),
            };
        }
    }
    Ok(None)
}

async fn resolve_destinations_fc(
    db: &AppDb,
    kind: ToolKind,
    p: &ToolParams,
) -> AppResult<Option<FeatureCollection>> {
    if kind != ToolKind::OdMatrix {
        return Ok(None);
    }
    let Some(id) = p
        .target_dataset_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    else {
        return Ok(None);
    };
    match db.get_dataset_detail(id).await? {
        Some(d) => {
            let raw = d.geojson;
            tokio::task::spawn_blocking(move || parse_fc(&raw).map(Some)).await?
        }
        None => Err(AppError::NotFound(format!(
            "destination dataset '{id}' was not found"
        ))),
    }
}

// ---------------------------------------------------------------------------
// Raster (Spatial Analyst) execution on blocking pool
// ---------------------------------------------------------------------------

fn is_raster_kind(kind: ToolKind) -> bool {
    matches!(
        kind,
        ToolKind::Slope
            | ToolKind::Hillshade
            | ToolKind::RasterCalculator
            | ToolKind::D8Flow
            | ToolKind::ZonalStats
            | ToolKind::Viewshed
            | ToolKind::Contours
    )
}

pub fn grid_from_payload(payload: crate::models::RasterPayload) -> RasterGrid {
    RasterGrid {
        width: payload.summary.width,
        height: payload.summary.height,
        data: payload.data,
        nodata: payload.summary.nodata,
        bbox: (
            payload.summary.bbox.first().copied().unwrap_or(0.0),
            payload.summary.bbox.get(1).copied().unwrap_or(0.0),
            payload.summary.bbox.get(2).copied().unwrap_or(1.0),
            payload.summary.bbox.get(3).copied().unwrap_or(1.0),
        ),
    }
}

pub async fn load_raster(db: &AppDb, id: Option<&str>, label: &str) -> AppResult<RasterGrid> {
    let id = id.map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| {
        AppError::Parse(format!("{label} requires a raster (import a .tif first)"))
    })?;
    db.get_raster(id)
        .await?
        .map(grid_from_payload)
        .ok_or_else(|| AppError::NotFound(format!("raster '{id}' was not found")))
}

async fn run_raster_tool(
    db: &AppDb,
    kind: ToolKind,
    p: ToolParams,
    tab_id: String,
    started: Instant,
) -> AppResult<SpatialAnalysisResult> {
    let grid = load_raster(db, p.raster_id.as_deref(), kind.title()).await?;
    let second_grid = if kind == ToolKind::RasterCalculator {
        match p
            .second_raster_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            Some(id) => Some(load_raster(db, Some(id), "raster calculator").await?),
            None => None,
        }
    } else {
        None
    };
    let zonal_polys = if kind == ToolKind::ZonalStats {
        Some(
            resolve_filter_fc(db, ToolKind::ZonalStats, &p)
                .await?
                .ok_or_else(|| {
                    AppError::Parse("zonal statistics requires a polygon layer".into())
                })?,
        )
    } else {
        None
    };

    let p_compute = p.clone();
    let (out_fc, summary, layer_name, output_geojson) =
        tokio::task::spawn_blocking(move || -> AppResult<_> {
            let (out_fc, summary, layer_name) = match kind {
                ToolKind::Slope | ToolKind::Hillshade => {
                    let result_grid = match kind {
                        ToolKind::Slope => raster::slope_degrees(&grid),
                        _ => raster::hillshade(
                            &grid,
                            p_compute.azimuth.unwrap_or(315.0),
                            p_compute.altitude.unwrap_or(45.0),
                        ),
                    };
                    let (count, min, max, mean) = raster::grid_summary(&result_grid);
                    let name = if kind == ToolKind::Slope {
                        "Slope (deg)"
                    } else {
                        "Hillshade"
                    };
                    let out = raster::grid_to_points(&result_grid, "value", 20_000);
                    let summary = serde_json::json!({
                        "product": name,
                        "raster": p_compute.raster_id,
                        "cells": grid.width * grid.height,
                        "min": (min * 1000.0).round() / 1000.0,
                        "max": (max * 1000.0).round() / 1000.0,
                        "mean": (mean * 1000.0).round() / 1000.0,
                        "displayed_points": out.features.len(),
                        "sampled_of": count,
                        "azimuth": if kind == ToolKind::Hillshade { serde_json::json!(p_compute.azimuth.unwrap_or(315.0)) } else { JsonValue::Null },
                        "altitude": if kind == ToolKind::Hillshade { serde_json::json!(p_compute.altitude.unwrap_or(45.0)) } else { JsonValue::Null }
                    });
                    (out, summary, name.to_string())
                }
                ToolKind::RasterCalculator => {
                    let expr = p_compute
                        .expression
                        .clone()
                        .unwrap_or_else(|| "a * 1.0".into());
                    let result_grid =
                        raster::raster_calculator(&expr, &grid, second_grid.as_ref())
                            .map_err(AppError::Analysis)?;
                    let (_, min, max, mean) = raster::grid_summary(&result_grid);
                    let out = raster::grid_to_points(&result_grid, "value", 20_000);
                    let summary = serde_json::json!({
                        "expression": expr,
                        "cells": grid.width * grid.height,
                        "min": (min * 1000.0).round() / 1000.0,
                        "max": (max * 1000.0).round() / 1000.0,
                        "mean": (mean * 1000.0).round() / 1000.0,
                        "displayed_points": out.features.len()
                    });
                    (out, summary, format!("Map Algebra: {expr}"))
                }
                ToolKind::D8Flow => {
                    // Single pass: reuse D8 direction grid for accumulation!
                    let dirs = raster::d8_flow_direction(&grid);
                    let acc = raster::flow_accumulation_from_dirs(&grid, &dirs)
                        .map_err(AppError::Analysis)?;
                    // Fixed tuple destructuring: index 2 is MAX (v3 mistakenly bound index 1 = MIN!).
                    let (_, _, acc_max, acc_mean) = raster::grid_summary(&acc);
                    let mut out = raster::grid_to_points(&dirs, "flow_dir_code", 10_000);
                    let acc_points = raster::grid_to_points(&acc, "accumulation", 10_000);
                    out.features.extend(acc_points.features);
                    let summary = serde_json::json!({
                        "cells": grid.width * grid.height,
                        "max_accumulation_cells": (acc_max * 10.0).round() / 10.0,
                        "mean_accumulation_cells": (acc_mean * 10.0).round() / 10.0,
                        "displayed_points": out.features.len()
                    });
                    (out, summary, "D8 Flow & Accumulation".to_string())
                }
                ToolKind::ZonalStats => {
                    let polygons = zonal_polys.as_ref().unwrap();
                    let (out, summary) =
                        raster::zonal_statistics(&grid, polygons).map_err(AppError::Analysis)?;
                    (out, summary, "Zonal Statistics".to_string())
                }
                ToolKind::Viewshed => {
                    let obs_lng = p_compute
                        .observer_lng
                        .ok_or_else(|| AppError::Parse("observer_lng is required".into()))?;
                    let obs_lat = p_compute
                        .observer_lat
                        .ok_or_else(|| AppError::Parse("observer_lat is required".into()))?;
                    let obs_h = p_compute.observer_height_m.unwrap_or(10.0);
                    let result_grid = raster::viewshed(&grid, obs_lng, obs_lat, obs_h);
                    let visible = result_grid.data.iter().filter(|&&v| v == 1.0).count();
                    let total_cells = grid.width.saturating_mul(grid.height);
                    let visible_pct = if total_cells > 0 {
                        ((visible as f64 / total_cells as f64) * 1000.0).round() / 10.0
                    } else {
                        0.0
                    };
                    let out = raster::grid_to_points(&result_grid, "visible", 20_000);
                    let summary = serde_json::json!({
                        "observer": [obs_lng, obs_lat],
                        "observer_height_m": obs_h,
                        "visible_cells": visible,
                        "total_cells": total_cells,
                        "visible_percent": visible_pct,
                        "displayed_points": out.features.len()
                    });
                    (out, summary, "Viewshed".to_string())
                }
                ToolKind::Contours => {
                    let interval = p_compute.contour_interval.unwrap_or(100.0);
                    let (out, summary) =
                        raster::generate_contours(&grid, interval).map_err(AppError::Analysis)?;
                    (out, summary, format!("Contours ({interval}m)"))
                }
                _ => return Err(AppError::Analysis("unsupported raster tool".into())),
            };

            let output_geojson = serde_json::to_string(&out_fc)?;
            Ok((out_fc, summary, layer_name, output_geojson))
        })
        .await??;

    let elapsed = started.elapsed().as_millis() as i64;
    let run_id = Uuid::new_v4().to_string();
    let structured_metrics = build_structured_metrics(&summary);

    let result = SpatialAnalysisResult {
        tool_name: kind.title().to_string(),
        layer_name,
        output_geojson,
        feature_count: out_fc.features.len(),
        execution_time_ms: elapsed,
        summary_metrics: summary.clone(),
        structured_metrics,
        run_id: Some(run_id.clone()),
    };

    let _ = db
        .log_calculation(&CalculationHistory {
            id: run_id,
            tab_id,
            tool_name: kind.key().to_string(),
            parameters_json: p.compact_for_history().to_string(),
            result_summary_json: summary.to_string(),
            execution_time_ms: elapsed,
            created_at: now_rfc3339(),
        })
        .await;

    Ok(result)
}

/// Import a GeoTIFF into the raster store on the blocking pool, with fixed
/// `lat_center.to_radians().cos()` cell sizing and preserved `nodata`.
pub async fn import_raster(
    db: &AppDb,
    name: Option<String>,
    tiff_bytes: &[u8],
) -> AppResult<RasterSummary> {
    let owned = tiff_bytes.to_vec();
    let grid = tokio::task::spawn_blocking(move || {
        raster::parse_geotiff(&owned).map_err(AppError::Analysis)
    })
    .await??;

    let (dx_m, dy_m) = grid.cell_meters_xy();
    let cell_size_m = dx_m.max(dy_m);

    let summary = RasterSummary {
        id: Uuid::new_v4().to_string(),
        name: name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "DEM.tif".to_string()),
        width: grid.width,
        height: grid.height,
        cell_size_m: (cell_size_m * 100.0).round() / 100.0,
        bbox: vec![grid.bbox.0, grid.bbox.1, grid.bbox.2, grid.bbox.3],
        nodata: grid.nodata.filter(|v| v.is_finite()),
        created_at: now_rfc3339(),
    };
    db.save_raster(&summary, &grid.data).await?;
    Ok(summary)
}

pub fn parse_fc(raw: &str) -> AppResult<FeatureCollection> {
    match raw.parse::<GeoJson>() {
        Ok(GeoJson::FeatureCollection(fc)) => {
            crate::gis::validate::validate_feature_collection(&fc).map_err(AppError::Parse)?;
            Ok(fc)
        }
        Ok(_) => parse_geojson_str(raw)
            .map(|p| p.feature_collection)
            .map_err(|e| AppError::Parse(format!("invalid GeoJSON: {e}"))),
        Err(e) => Err(AppError::Parse(format!("invalid GeoJSON: {e}"))),
    }
}

fn compute_sync(
    kind: ToolKind,
    fc: &FeatureCollection,
    filter_fc: Option<FeatureCollection>,
    destinations: Option<FeatureCollection>,
    p: &ToolParams,
) -> AppResult<(FeatureCollection, JsonValue)> {
    let res = match kind {
        ToolKind::Buffer => {
            let distance = p.distance_meters.unwrap_or(50_000.0);
            let steps = p.steps.unwrap_or(24);
            calculate_buffer(fc, distance, steps)
        }
        ToolKind::ConvexHull => calculate_convex_hull(fc, p.per_feature),
        ToolKind::Centroid => calculate_centroids(fc),
        ToolKind::BoundingBox => calculate_bounding_boxes(fc, p.per_feature),
        ToolKind::Simplify => simplify_geometries(fc, p.tolerance_deg.unwrap_or(0.05)),
        ToolKind::Metrics => calculate_metrics(fc),
        ToolKind::SpatialQuery => execute_spatial_query(
            fc,
            filter_fc.as_ref(),
            p.spatial_relation.as_deref().unwrap_or("intersects"),
            p.attribute_field.as_deref(),
            p.attribute_op.as_deref(),
            p.attribute_val.as_deref(),
        ),
        ToolKind::SpatialBinning => calculate_spatial_binning(
            fc,
            p.grid_type.as_deref().unwrap_or("hexbin"),
            p.cell_size_km.unwrap_or(100.0),
        ),
        ToolKind::DistanceMatrix => calculate_nearest_neighbors(fc, filter_fc.as_ref()),
        ToolKind::RandomPoints => {
            generate_random_points(fc, p.count.unwrap_or(100), p.restrict_to_polygons)
        }
        ToolKind::Overlay => {
            let mask = filter_fc
                .as_ref()
                .ok_or_else(|| AppError::Parse("overlay requires a boundary dataset".into()))?;
            let op = p.operation.as_deref().unwrap_or("intersection");
            if op == "clip" {
                crate::gis::overlay::run_clip(fc, mask)
            } else {
                crate::gis::overlay::run_overlay(fc, mask, op)
            }
        }
        ToolKind::Dissolve => crate::gis::overlay::run_dissolve(fc, p.group_field.as_deref()),
        ToolKind::SpatialJoin => {
            let target = filter_fc
                .as_ref()
                .ok_or_else(|| AppError::Parse("spatial join requires a target dataset".into()))?;
            crate::gis::spatial_join::run_spatial_join(fc, target)
        }
        ToolKind::MeanCenter => spatial_statistics::mean_center(fc),
        ToolKind::MedianCenter => spatial_statistics::median_center(fc),
        ToolKind::DirectionalMean => spatial_statistics::linear_directional_mean(fc),
        ToolKind::MoransI => spatial_statistics::morans_i(
            fc,
            p.attribute_field
                .as_deref()
                .ok_or_else(|| AppError::Parse("a numeric attribute field is required".into()))?,
        ),
        ToolKind::GetisOrd => spatial_statistics::getis_ord_gi(
            fc,
            p.attribute_field
                .as_deref()
                .ok_or_else(|| AppError::Parse("a numeric attribute field is required".into()))?,
            p.band_meters,
        ),
        ToolKind::OlsRegression => spatial_statistics::ols_regression(
            fc,
            p.attribute_field
                .as_deref()
                .ok_or_else(|| AppError::Parse("a dependent field is required".into()))?,
            &p.explanatory_csv
                .as_deref()
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect::<Vec<_>>(),
        ),
        ToolKind::Idw => geostatistics::inverse_distance_weighting(
            fc,
            p.attribute_field
                .as_deref()
                .ok_or_else(|| AppError::Parse("a value field is required".into()))?,
            p.idw_power.unwrap_or(2.0),
            p.cell_size_km.unwrap_or(50.0),
            p.max_neighbors.unwrap_or(12),
        ),
        ToolKind::Kriging => geostatistics::ordinary_kriging(
            fc,
            p.attribute_field
                .as_deref()
                .ok_or_else(|| AppError::Parse("a value field is required".into()))?,
            p.variogram_model.as_deref(),
            p.cell_size_km.unwrap_or(50.0),
            p.max_neighbors.unwrap_or(12),
        ),
        ToolKind::ShortestPath => network::shortest_path(
            fc,
            p.start_lng
                .ok_or_else(|| AppError::Parse("start_lng is required".into()))?,
            p.start_lat
                .ok_or_else(|| AppError::Parse("start_lat is required".into()))?,
            p.end_lng
                .ok_or_else(|| AppError::Parse("end_lng is required".into()))?,
            p.end_lat
                .ok_or_else(|| AppError::Parse("end_lat is required".into()))?,
            p.algorithm.as_deref().unwrap_or("dijkstra"),
        ),
        ToolKind::ServiceArea => network::service_area(
            fc,
            p.start_lng
                .ok_or_else(|| AppError::Parse("start_lng is required".into()))?,
            p.start_lat
                .ok_or_else(|| AppError::Parse("start_lat is required".into()))?,
            p.max_distance_m.unwrap_or(10_000.0),
        ),
        ToolKind::OdMatrix => {
            let origins =
                filter_fc.ok_or_else(|| AppError::Parse("an origins layer is required".into()))?;
            let dest = destinations
                .ok_or_else(|| AppError::Parse("a destinations layer is required".into()))?;
            network::od_cost_matrix(fc, &origins, &dest)
        }
        ToolKind::TopologyCheck => topology::validate_topology(
            fc,
            p.operation.as_deref().unwrap_or("must_not_overlap"),
            filter_fc.as_ref(),
        ),
        ToolKind::JoinCsv => table_join::join_csv(
            fc,
            p.key_field
                .as_deref()
                .ok_or_else(|| AppError::Parse("key_field is required".into()))?,
            p.csv_text
                .as_deref()
                .ok_or_else(|| AppError::Parse("csv_text is required".into()))?,
            p.csv_key
                .as_deref()
                .unwrap_or(p.key_field.as_deref().unwrap_or("id")),
        ),
        _ => Err("unsupported vector tool".into()),
    };
    res.map_err(AppError::Analysis)
}

/// Convert summary JSON into clean structured KPI cards for the frontend.
pub fn build_structured_metrics(summary: &JsonValue) -> Vec<StructuredMetric> {
    let Some(obj) = summary.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, val) in obj {
        if val.is_null() || val.is_object() || val.is_array() {
            continue;
        }
        let unit = infer_metric_unit(key);
        let label = humanize_metric_key(key);
        let formatted_value = match val {
            JsonValue::Number(n) => {
                if let Some(i) = n.as_i64() {
                    i.to_string()
                } else if let Some(f) = n.as_f64() {
                    if (f - f.round()).abs() < 1e-6 {
                        format!("{:.0}", f)
                    } else if f.abs() >= 100.0 {
                        format!("{:.2}", f)
                    } else {
                        format!("{:.3}", f)
                    }
                } else {
                    n.to_string()
                }
            }
            JsonValue::Bool(b) => if *b { "Yes" } else { "No" }.to_string(),
            JsonValue::String(s) => s.clone(),
            _ => continue,
        };
        out.push(StructuredMetric {
            key: key.clone(),
            label,
            formatted_value,
            raw_value: val.clone(),
            unit: unit.map(String::from),
        });
    }
    out
}

fn infer_metric_unit(key: &str) -> Option<&'static str> {
    if key.ends_with("_sqkm") {
        Some("km²")
    } else if key.ends_with("_sqm") || key.ends_with("_m2") {
        Some("m²")
    } else if key.ends_with("_km") {
        Some("km")
    } else if key.ends_with("_meters") || key.ends_with("_m") {
        Some("m")
    } else if key.ends_with("_deg") {
        Some("°")
    } else if key.ends_with("_rad") {
        Some("rad")
    } else if key.ends_with("_percent") {
        Some("%")
    } else if key.contains("_min_") {
        Some("min")
    } else {
        None
    }
}

fn humanize_metric_key(key: &str) -> String {
    key.split('_')
        .filter(|s| !s.is_empty())
        .map(|w| match w {
            "sqkm" => "Area (km²)".to_string(),
            "sqm" => "Area (m²)".to_string(),
            "km" => "km".to_string(),
            "deg" => "°".to_string(),
            "idw" => "IDW".to_string(),
            "ols" => "OLS".to_string(),
            "aic" => "AIC".to_string(),
            _ => {
                let mut chars = w.chars();
                match chars.next() {
                    Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn layer_name_for(kind: ToolKind, p: &ToolParams, count: usize) -> String {
    match kind {
        ToolKind::Buffer => format!("Buffer ({}m)", p.distance_meters.unwrap_or(50_000.0)),
        ToolKind::ConvexHull => {
            if p.per_feature {
                "Feature Convex Hulls".into()
            } else {
                "Layer Convex Hull".into()
            }
        }
        ToolKind::Centroid => "Feature Centroids".into(),
        ToolKind::BoundingBox => {
            if p.per_feature {
                "Feature Envelopes".into()
            } else {
                "Layer Envelope".into()
            }
        }
        ToolKind::Simplify => format!("Simplified (tol: {})", p.tolerance_deg.unwrap_or(0.05)),
        ToolKind::Metrics => "Enriched Metrics Layer".into(),
        ToolKind::SpatialQuery => "Query Result Layer".into(),
        ToolKind::SpatialBinning => format!(
            "{} Bins ({}km)",
            if p.grid_type.as_deref() == Some("square") {
                "Square"
            } else {
                "Hexagonal"
            },
            p.cell_size_km.unwrap_or(100.0)
        ),
        ToolKind::DistanceMatrix => "Nearest Distance Vectors".into(),
        ToolKind::RandomPoints => format!("Random Points ({count})"),
        ToolKind::Overlay => format!(
            "{} Result",
            match p.operation.as_deref() {
                Some("difference") => "Difference",
                Some("symmetric_difference") => "Symmetric Difference",
                Some("clip") => "Clipped",
                _ => "Intersection",
            }
        ),
        ToolKind::Dissolve => "Dissolved Boundaries".into(),
        ToolKind::SpatialJoin => "Spatially Joined Layer".into(),
        ToolKind::MeanCenter => "Mean Center".into(),
        ToolKind::MedianCenter => "Median Center".into(),
        ToolKind::DirectionalMean => "Linear Directional Mean".into(),
        ToolKind::MoransI => "Moran's I Input Layer".into(),
        ToolKind::GetisOrd => "Hot Spot Analysis (Gi*)".into(),
        ToolKind::OlsRegression => "OLS Regression Residuals".into(),
        ToolKind::Idw => "IDW Prediction Surface".into(),
        ToolKind::Kriging => "Kriging Prediction Surface".into(),
        ToolKind::ShortestPath => "Shortest Path Route".into(),
        ToolKind::ServiceArea => "Service Area".into(),
        ToolKind::OdMatrix => "OD Cost Matrix Links".into(),
        ToolKind::TopologyCheck => "Topology Violations".into(),
        ToolKind::JoinCsv => "CSV-Joined Layer".into(),
        _ => kind.title().to_string(),
    }
}
