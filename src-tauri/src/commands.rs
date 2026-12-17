//! Tauri IPC command layer.
//!
//! Thin `snake_case` adapters delegating 100% of orchestration to `services::*`
//! and persistence to `db::AppDb`. Every command here has a 1:1 mirror in the
//! optional dev/test `http_bridge` binary.

use crate::db::AppDb;
use crate::error::{AppError, AppResult};
use crate::gis::validate::{validate_payload_size, MAX_BASE64_PAYLOAD_BYTES};
use crate::models::*;
use crate::services::{
    dataset_service,
    tool_service::{self, ToolKind, ToolParams},
    workspace_service,
};
use serde_json::{Map, Value as JsonValue};
use tauri::State;

// ---------------------------------------------------------------------------
// Ingestion & provisioning
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn import_dataset(
    state: State<'_, AppDb>,
    name: Option<String>,
    payload: String,
    source_format: String,
) -> AppResult<dataset_service::ImportOutcome> {
    dataset_service::import_dataset(&state, name, &payload, &source_format).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn add_result_layer(
    state: State<'_, AppDb>,
    result: SpatialAnalysisResult,
) -> AppResult<Layer> {
    let outcome =
        dataset_service::add_result_layer(&state, result.layer_name, &result.output_geojson)
            .await?;
    Ok(outcome.layer)
}

// ---------------------------------------------------------------------------
// Datasets
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn save_dataset(state: State<'_, AppDb>, dataset: DatasetDetail) -> AppResult<()> {
    let raw = dataset.geojson.clone();
    tokio::task::spawn_blocking(move || crate::gis::parser::parse_geojson_str(&raw))
        .await?
        .map_err(AppError::Parse)?;
    state.save_dataset(&dataset).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_datasets(state: State<'_, AppDb>) -> AppResult<Vec<DatasetSummary>> {
    state.list_datasets().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_dataset(state: State<'_, AppDb>, id: String) -> AppResult<Option<DatasetDetail>> {
    state.get_dataset_detail(&id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_dataset(state: State<'_, AppDb>, id: String) -> AppResult<bool> {
    state.delete_dataset(&id).await
}

// ---------------------------------------------------------------------------
// Layers
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn save_layer(state: State<'_, AppDb>, layer: Layer) -> AppResult<()> {
    state.save_layer(&layer).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_layers(state: State<'_, AppDb>) -> AppResult<Vec<Layer>> {
    state.list_layers().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_layer(state: State<'_, AppDb>, id: String) -> AppResult<DeleteLayerOutcome> {
    state.delete_layer_atomic(&id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn reorder_layers(
    state: State<'_, AppDb>,
    layer_ids: Vec<String>,
) -> AppResult<Vec<Layer>> {
    state.reorder_layers(&layer_ids).await
}

// ---------------------------------------------------------------------------
// Calculation tabs & history
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn save_calculation_tab(state: State<'_, AppDb>, tab: CalculationTab) -> AppResult<()> {
    state.save_tab(&tab).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_calculation_tabs(state: State<'_, AppDb>) -> AppResult<Vec<CalculationTab>> {
    state.list_tabs().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_calculation_tab(state: State<'_, AppDb>, id: String) -> AppResult<bool> {
    state.delete_tab(&id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_calculation_history(
    state: State<'_, AppDb>,
    limit: Option<i64>,
) -> AppResult<Vec<CalculationHistory>> {
    state.list_calculations(limit.unwrap_or(20)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn clear_calculation_history(state: State<'_, AppDb>) -> AppResult<usize> {
    state.clear_calculation_history().await
}

// ---------------------------------------------------------------------------
// SQL console, stats & DB maintenance
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn execute_sql_query(state: State<'_, AppDb>, sql: String) -> AppResult<SqlQueryResult> {
    state.execute_sql_query(&sql).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_database_stats(state: State<'_, AppDb>) -> AppResult<DatabaseStats> {
    state.get_stats().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn vacuum_database(state: State<'_, AppDb>) -> AppResult<DatabaseStats> {
    state.vacuum().await
}

// ---------------------------------------------------------------------------
// Settings (v4 SQLite-persisted)
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn get_settings(state: State<'_, AppDb>) -> AppResult<AppSettings> {
    state.get_settings().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn save_settings(
    state: State<'_, AppDb>,
    settings: AppSettings,
) -> AppResult<AppSettings> {
    state.save_settings(&settings).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn reset_settings(state: State<'_, AppDb>) -> AppResult<AppSettings> {
    state.reset_settings().await
}

// ---------------------------------------------------------------------------
// Format conversion & export
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn convert_format(
    input_format: String,
    output_format: String,
    content: String,
) -> AppResult<FormatConvertResult> {
    workspace_service::convert_format(input_format, output_format, content).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_dataset(
    state: State<'_, AppDb>,
    dataset_id: String,
    format: String,
) -> AppResult<FormatConvertResult> {
    workspace_service::export_dataset(&state, &dataset_id, format).await
}

// ---------------------------------------------------------------------------
// Backend Attribute Table Engine
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::too_many_arguments)]
pub async fn query_dataset_features(
    state: State<'_, AppDb>,
    dataset_id: String,
    search: Option<String>,
    sort_by: Option<String>,
    sort_dir: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
) -> AppResult<FeatureQueryPage> {
    workspace_service::query_dataset_features(
        &state,
        &dataset_id,
        search,
        sort_by,
        sort_dir,
        offset.unwrap_or(0),
        limit.unwrap_or(200),
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn compute_column_stats(
    state: State<'_, AppDb>,
    dataset_id: String,
    field: String,
) -> AppResult<ColumnStats> {
    workspace_service::compute_column_stats(&state, &dataset_id, field).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn edit_feature_properties(
    state: State<'_, AppDb>,
    dataset_id: String,
    feature_index: usize,
    properties: Map<String, JsonValue>,
) -> AppResult<DatasetSummary> {
    workspace_service::edit_feature_properties(&state, &dataset_id, feature_index, properties).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_dataset_features(
    state: State<'_, AppDb>,
    dataset_id: String,
    feature_indices: Vec<usize>,
) -> AppResult<DatasetSummary> {
    workspace_service::delete_dataset_features(&state, &dataset_id, feature_indices).await
}

// ---------------------------------------------------------------------------
// Measurement, Symbology, 3D Meshes, Terrain & CRS Reprojection, R-Tree Search
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn measure_geometry(mode: String, coords: Vec<[f64; 2]>) -> AppResult<MeasureResult> {
    workspace_service::measure_geometry(&mode, &coords)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn compute_class_breaks(
    state: State<'_, AppDb>,
    dataset_id: String,
    field: String,
    method: String,
    num_classes: Option<usize>,
    n_classes: Option<usize>,
    ramp: Option<String>,
) -> AppResult<Vec<crate::gis::classification::ClassBreak>> {
    let classes = num_classes.or(n_classes).unwrap_or(5);
    workspace_service::compute_class_breaks(&state, &dataset_id, field, method, classes, ramp).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn generate_terrain_mesh(
    state: State<'_, AppDb>,
    raster_id: String,
    max_res: Option<usize>,
    vertical_exaggeration: Option<f64>,
) -> AppResult<TerrainMeshResult> {
    workspace_service::generate_terrain_mesh(&state, &raster_id, max_res, vertical_exaggeration)
        .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn generate_extrusion_mesh(
    state: State<'_, AppDb>,
    dataset_id: String,
    height_field: Option<String>,
    height_scale: Option<f64>,
    color_field: Option<String>,
    ramp: Option<String>,
) -> AppResult<ExtrusionMeshResult> {
    workspace_service::generate_extrusion_mesh(
        &state,
        &dataset_id,
        height_field,
        height_scale,
        color_field,
        ramp,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn extract_elevation_profile(
    state: State<'_, AppDb>,
    raster_id: String,
    coords: Vec<[f64; 2]>,
    samples: Option<usize>,
) -> AppResult<ElevationProfileResult> {
    workspace_service::extract_elevation_profile(&state, &raster_id, coords, samples).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn generate_contours(
    state: State<'_, AppDb>,
    raster_id: String,
    interval: f64,
    layer_name: Option<String>,
) -> AppResult<SpatialAnalysisResult> {
    workspace_service::generate_contours(&state, raster_id, interval, layer_name).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn reproject_dataset(
    state: State<'_, AppDb>,
    dataset_id: String,
    source_epsg: EpsgSpec,
    target_epsg: EpsgSpec,
    output_name: Option<String>,
) -> AppResult<dataset_service::ImportOutcome> {
    workspace_service::reproject_dataset(
        &state,
        &dataset_id,
        source_epsg.to_crs_string(),
        target_epsg.to_crs_string(),
        output_name,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn query_nearest_features(
    state: State<'_, AppDb>,
    dataset_id: String,
    lng: f64,
    lat: f64,
    k: Option<usize>,
) -> AppResult<SpatialSearchResult> {
    workspace_service::query_nearest_features(&state, &dataset_id, lng, lat, k.unwrap_or(5)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn query_within_radius(
    state: State<'_, AppDb>,
    dataset_id: String,
    lng: f64,
    lat: f64,
    radius_meters: f64,
) -> AppResult<SpatialSearchResult> {
    workspace_service::query_within_radius(&state, &dataset_id, lng, lat, radius_meters).await
}

// ---------------------------------------------------------------------------
// Workspace Bundles, Samples & System Diagnostics
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn export_project_bundle(state: State<'_, AppDb>) -> AppResult<String> {
    workspace_service::export_project_bundle(&state).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn import_project_bundle(
    state: State<'_, AppDb>,
    bundle_json: String,
) -> AppResult<ProjectBundleImportResult> {
    workspace_service::import_project_bundle(&state, &bundle_json).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_sample_dataset(
    state: State<'_, AppDb>,
    preset: String,
) -> AppResult<SampleDatasetOutcome> {
    workspace_service::create_sample_dataset(&state, &preset).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_system_info(state: State<'_, AppDb>) -> AppResult<SystemInfo> {
    Ok(workspace_service::get_system_info(&state, "tauri"))
}

// ---------------------------------------------------------------------------
// Spatial bookmarks
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn save_bookmark(state: State<'_, AppDb>, bookmark: MapBookmark) -> AppResult<()> {
    state.save_bookmark(&bookmark).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_bookmarks(state: State<'_, AppDb>) -> AppResult<Vec<MapBookmark>> {
    state.list_bookmarks().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_bookmark(state: State<'_, AppDb>, id: String) -> AppResult<bool> {
    state.delete_bookmark(&id).await
}

// ---------------------------------------------------------------------------
// Geoprocessing tools (32 existing tools preserved 1:1)
// ---------------------------------------------------------------------------

macro_rules! tool_command {
    ($name:ident { $($arg:ident : $ty:ty),* } => $kind:expr, $params:expr) => {
        #[tauri::command(rename_all = "snake_case")]
        pub async fn $name(
            state: State<'_, AppDb>,
            dataset_id: Option<String>,
            raw_geojson: Option<String>,
            tab_id: String,
            $($arg: $ty,)*
        ) -> AppResult<SpatialAnalysisResult> {
            tool_service::run_tool(&state, $kind, $params, dataset_id, raw_geojson, tab_id).await
        }
    };
}

tool_command!(run_buffer_tool { distance_meters: f64, steps: usize } => ToolKind::Buffer,
    ToolParams { distance_meters: Some(distance_meters), steps: Some(steps), ..Default::default() });

tool_command!(run_convex_hull_tool { per_feature: bool } => ToolKind::ConvexHull,
    ToolParams { per_feature, ..Default::default() });

tool_command!(run_centroid_tool { } => ToolKind::Centroid, ToolParams::default());

tool_command!(run_bounding_box_tool { per_feature: bool } => ToolKind::BoundingBox,
    ToolParams { per_feature, ..Default::default() });

tool_command!(run_simplify_tool { tolerance_deg: f64 } => ToolKind::Simplify,
    ToolParams { tolerance_deg: Some(tolerance_deg), ..Default::default() });

tool_command!(run_metrics_tool { } => ToolKind::Metrics, ToolParams::default());

tool_command!(run_spatial_binning_tool { grid_type: String, cell_size_km: f64 } => ToolKind::SpatialBinning,
    ToolParams { grid_type: Some(grid_type), cell_size_km: Some(cell_size_km), ..Default::default() });

tool_command!(run_random_points_tool { count: usize, restrict_to_polygons: bool } => ToolKind::RandomPoints,
    ToolParams { count: Some(count), restrict_to_polygons, ..Default::default() });

#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::too_many_arguments)]
pub async fn run_spatial_query_tool(
    state: State<'_, AppDb>,
    source_dataset_id: Option<String>,
    source_geojson: Option<String>,
    filter_dataset_id: Option<String>,
    filter_geojson: Option<String>,
    spatial_relation: String,
    attribute_field: Option<String>,
    attribute_op: Option<String>,
    attribute_val: Option<String>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::SpatialQuery,
        ToolParams {
            filter_dataset_id,
            filter_geojson,
            spatial_relation: Some(spatial_relation),
            attribute_field,
            attribute_op,
            attribute_val,
            ..Default::default()
        },
        source_dataset_id,
        source_geojson,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_distance_matrix_tool(
    state: State<'_, AppDb>,
    source_dataset_id: Option<String>,
    source_geojson: Option<String>,
    target_dataset_id: Option<String>,
    target_geojson: Option<String>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::DistanceMatrix,
        ToolParams {
            filter_dataset_id: target_dataset_id,
            filter_geojson: target_geojson,
            ..Default::default()
        },
        source_dataset_id,
        source_geojson,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_overlay_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    raw_geojson: Option<String>,
    overlay_dataset_id: Option<String>,
    operation: String,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::Overlay,
        ToolParams {
            filter_dataset_id: overlay_dataset_id,
            operation: Some(operation),
            ..Default::default()
        },
        dataset_id,
        raw_geojson,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_dissolve_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    raw_geojson: Option<String>,
    group_field: Option<String>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::Dissolve,
        ToolParams {
            group_field,
            ..Default::default()
        },
        dataset_id,
        raw_geojson,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_spatial_join_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    raw_geojson: Option<String>,
    join_dataset_id: Option<String>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::SpatialJoin,
        ToolParams {
            filter_dataset_id: join_dataset_id,
            ..Default::default()
        },
        dataset_id,
        raw_geojson,
        tab_id,
    )
    .await
}

tool_command!(run_mean_center_tool { } => ToolKind::MeanCenter, ToolParams::default());
tool_command!(run_median_center_tool { } => ToolKind::MedianCenter, ToolParams::default());
tool_command!(run_directional_mean_tool { } => ToolKind::DirectionalMean, ToolParams::default());

#[tauri::command(rename_all = "snake_case")]
pub async fn run_morans_i_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    attribute_field: String,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::MoransI,
        ToolParams {
            attribute_field: Some(attribute_field),
            ..Default::default()
        },
        dataset_id,
        None,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_getis_ord_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    attribute_field: String,
    band_meters: Option<f64>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::GetisOrd,
        ToolParams {
            attribute_field: Some(attribute_field),
            band_meters,
            ..Default::default()
        },
        dataset_id,
        None,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_ols_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    attribute_field: String,
    explanatory_csv: String,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::OlsRegression,
        ToolParams {
            attribute_field: Some(attribute_field),
            explanatory_csv: Some(explanatory_csv),
            ..Default::default()
        },
        dataset_id,
        None,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_idw_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    attribute_field: String,
    idw_power: Option<f64>,
    cell_size_km: Option<f64>,
    max_neighbors: Option<usize>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::Idw,
        ToolParams {
            attribute_field: Some(attribute_field),
            idw_power,
            cell_size_km,
            max_neighbors,
            ..Default::default()
        },
        dataset_id,
        None,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_kriging_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    attribute_field: String,
    variogram_model: Option<String>,
    cell_size_km: Option<f64>,
    max_neighbors: Option<usize>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::Kriging,
        ToolParams {
            attribute_field: Some(attribute_field),
            variogram_model,
            cell_size_km,
            max_neighbors,
            ..Default::default()
        },
        dataset_id,
        None,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::too_many_arguments)]
pub async fn run_shortest_path_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    start_lng: f64,
    start_lat: f64,
    end_lng: f64,
    end_lat: f64,
    algorithm: Option<String>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::ShortestPath,
        ToolParams {
            start_lng: Some(start_lng),
            start_lat: Some(start_lat),
            end_lng: Some(end_lng),
            end_lat: Some(end_lat),
            algorithm,
            ..Default::default()
        },
        dataset_id,
        None,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_service_area_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    start_lng: f64,
    start_lat: f64,
    max_distance_m: f64,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::ServiceArea,
        ToolParams {
            start_lng: Some(start_lng),
            start_lat: Some(start_lat),
            max_distance_m: Some(max_distance_m),
            ..Default::default()
        },
        dataset_id,
        None,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_od_matrix_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    filter_dataset_id: Option<String>,
    target_dataset_id: Option<String>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::OdMatrix,
        ToolParams {
            filter_dataset_id,
            target_dataset_id,
            ..Default::default()
        },
        dataset_id,
        None,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_topology_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    operation: String,
    filter_dataset_id: Option<String>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::TopologyCheck,
        ToolParams {
            operation: Some(operation),
            filter_dataset_id,
            ..Default::default()
        },
        dataset_id,
        None,
        tab_id,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_join_csv_tool(
    state: State<'_, AppDb>,
    dataset_id: Option<String>,
    key_field: String,
    csv_text: String,
    csv_key: Option<String>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::JoinCsv,
        ToolParams {
            key_field: Some(key_field),
            csv_text: Some(csv_text),
            csv_key,
            ..Default::default()
        },
        dataset_id,
        None,
        tab_id,
    )
    .await
}

// ---------------------------------------------------------------------------
// Raster (Spatial Analyst)
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn import_raster(
    state: State<'_, AppDb>,
    name: Option<String>,
    tiff_base64: String,
) -> AppResult<RasterSummary> {
    validate_payload_size(
        tiff_base64.len(),
        MAX_BASE64_PAYLOAD_BYTES,
        "GeoTIFF base64 payload",
    )
    .map_err(AppError::Validation)?;
    let bytes =
        tokio::task::spawn_blocking(move || dataset_service::decode_base64(&tiff_base64)).await??;
    tool_service::import_raster(&state, name, &bytes).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_rasters(state: State<'_, AppDb>) -> AppResult<Vec<RasterSummary>> {
    state.list_rasters().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_raster(state: State<'_, AppDb>, id: String) -> AppResult<bool> {
    state.delete_raster(&id).await
}

macro_rules! raster_command {
    ($name:ident { $($arg:ident : $ty:ty),* } => $kind:expr, $params:expr) => {
        #[tauri::command(rename_all = "snake_case")]
        #[allow(clippy::field_reassign_with_default)]
        pub async fn $name(
            state: State<'_, AppDb>,
            raster_id: Option<String>,
            tab_id: String,
            $($arg: $ty,)*
        ) -> AppResult<SpatialAnalysisResult> {
            let mut params: ToolParams = $params;
            params.raster_id = raster_id;
            tool_service::run_tool(&state, $kind, params, None, None, tab_id).await
        }
    };
}

raster_command!(run_slope_tool { } => ToolKind::Slope, ToolParams::default());

raster_command!(run_hillshade_tool { azimuth: Option<f64>, altitude: Option<f64> } => ToolKind::Hillshade,
    ToolParams { azimuth, altitude, ..Default::default() });

raster_command!(run_raster_calculator_tool { expression: String, second_raster_id: Option<String> } => ToolKind::RasterCalculator,
    ToolParams { expression: Some(expression), second_raster_id, ..Default::default() });

raster_command!(run_d8_tool { } => ToolKind::D8Flow, ToolParams::default());

raster_command!(run_viewshed_tool { observer_lng: f64, observer_lat: f64, observer_height_m: Option<f64> } => ToolKind::Viewshed,
    ToolParams { observer_lng: Some(observer_lng), observer_lat: Some(observer_lat), observer_height_m, ..Default::default() });

#[tauri::command(rename_all = "snake_case")]
pub async fn run_zonal_stats_tool(
    state: State<'_, AppDb>,
    raster_id: Option<String>,
    filter_dataset_id: Option<String>,
    tab_id: String,
) -> AppResult<SpatialAnalysisResult> {
    tool_service::run_tool(
        &state,
        ToolKind::ZonalStats,
        ToolParams {
            raster_id,
            filter_dataset_id,
            ..Default::default()
        },
        None,
        None,
        tab_id,
    )
    .await
}
