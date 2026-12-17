use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasetSummary {
    pub id: String,
    pub name: String,
    pub format: String,
    pub feature_count: usize,
    #[serde(default)]
    pub geom_types: Vec<String>,
    #[serde(default)]
    pub bbox: Option<[f64; 4]>, // [min_lng, min_lat, max_lng, max_lat]
    #[serde(default)]
    pub properties_schema: Vec<FieldSchema>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasetDetail {
    pub id: String,
    pub name: String,
    pub format: String,
    pub feature_count: usize,
    #[serde(default)]
    pub geom_types: Vec<String>,
    #[serde(default)]
    pub bbox: Option<[f64; 4]>,
    #[serde(default)]
    pub properties_schema: Vec<FieldSchema>,
    pub geojson: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldSchema {
    pub name: String,
    pub field_type: String, // "string", "number", "boolean", "null", "array", "object"
    #[serde(default)]
    pub sample_value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerStyle {
    pub fill_color: String,
    pub fill_opacity: f64,
    pub stroke_color: String,
    pub stroke_width: f64,
    pub stroke_opacity: f64,
    pub point_radius: f64,
    pub dash_array: Option<String>,
    pub shape_type: String, // "point" | "line" | "polygon"
    /// Attribute-driven class breaks (categorized/graduated symbology).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub classification: Option<Classification>,
    /// Optional attribute used to render feature labels on the map.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_field: Option<String>,
    /// Cartographic blending mode applied to the whole layer (QGIS parity).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blend_mode: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Classification {
    pub field: String,
    pub method: String,
    #[serde(default)]
    pub breaks: Vec<crate::gis::classification::ClassBreak>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp: Option<String>,
}

impl Default for LayerStyle {
    fn default() -> Self {
        Self {
            fill_color: "#3b82f6".to_string(),
            fill_opacity: 0.35,
            stroke_color: "#2563eb".to_string(),
            stroke_width: 2.0,
            stroke_opacity: 0.9,
            point_radius: 6.0,
            dash_array: None,
            shape_type: "point".to_string(),
            classification: None,
            label_field: None,
            blend_mode: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapBookmark {
    pub id: String,
    pub name: String,
    pub center_lat: f64,
    pub center_lng: f64,
    pub zoom: f64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Layer {
    pub id: String,
    pub dataset_id: String,
    pub name: String,
    pub is_visible: bool,
    pub opacity: f64,
    #[serde(default)]
    pub style: LayerStyle,
    #[serde(default)]
    pub z_index: i32,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteLayerOutcome {
    pub deleted_layer_id: String,
    pub deleted_dataset_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalculationTab {
    pub id: String,
    pub title: String,
    pub active_tool: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalculationHistory {
    pub id: String,
    pub tab_id: String,
    pub tool_name: String,
    pub parameters_json: String,
    pub result_summary_json: String,
    pub execution_time_ms: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructuredMetric {
    pub key: String,
    pub label: String,
    pub formatted_value: String,
    pub raw_value: JsonValue,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpatialAnalysisResult {
    pub tool_name: String,
    pub output_geojson: String,
    pub feature_count: usize,
    pub execution_time_ms: i64,
    pub summary_metrics: JsonValue,
    pub layer_name: String,
    #[serde(default)]
    pub structured_metrics: Vec<StructuredMetric>,
    #[serde(default)]
    pub run_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseStats {
    pub dataset_count: usize,
    pub layer_count: usize,
    #[serde(default)]
    pub raster_count: usize,
    pub calculation_count: usize,
    pub tab_count: usize,
    #[serde(default)]
    pub bookmark_count: usize,
    pub db_size_bytes: u64,
    #[serde(default)]
    pub wal_mode: bool,
    #[serde(default)]
    pub sqlite_version: String,
}

/// Metadata for a stored raster grid (Spatial Analyst input).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RasterSummary {
    pub id: String,
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub cell_size_m: f64,
    pub bbox: Vec<f64>,
    #[serde(default)]
    pub nodata: Option<f64>,
    pub created_at: String,
}

/// Full raster grid payload for analysis (data is row-major f64 LE bytes).
#[derive(Debug, Clone, Serialize)]
pub struct RasterPayload {
    #[serde(flatten)]
    pub summary: RasterSummary,
    pub data: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SqlQueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<JsonValue>>,
    pub row_count: usize,
    #[serde(default)]
    pub truncated: bool,
    pub execution_time_ms: i64,
}

/// Application settings persisted in SQLite (`settings` table).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    pub theme: String,
    pub accent: String,
    pub density: String,
    pub animations: String,
    pub font_scale: f64,
    pub default_basemap: String,
    pub coord_format: String,
    pub unit_system: String,
    pub auto_focus_small_imports: bool,
    pub show_scale_bar: bool,
    pub show_minimap: bool,
    pub three_exaggeration: f64,
    pub three_antialias: bool,
    pub three_max_pixel_ratio: f64,
    pub three_wireframe: bool,
    pub default_buffer_steps: usize,
    pub default_classification_method: String,
    pub default_color_ramp: String,
    pub auto_add_tool_results: bool,
    pub max_preview_rows: usize,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            accent: "ocean".to_string(),
            density: "comfortable".to_string(),
            animations: "full".to_string(),
            font_scale: 1.0,
            default_basemap: "dark".to_string(),
            coord_format: "dd".to_string(),
            unit_system: "metric".to_string(),
            auto_focus_small_imports: true,
            show_scale_bar: true,
            show_minimap: false,
            three_exaggeration: 1.5,
            three_antialias: true,
            three_max_pixel_ratio: 2.0,
            three_wireframe: false,
            default_buffer_steps: 24,
            default_classification_method: "quantile".to_string(),
            default_color_ramp: "viridis".to_string(),
            auto_add_tool_results: false,
            max_preview_rows: 250,
        }
    }
}

/// Result of format conversion or dataset export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormatConvertResult {
    pub output: String,
    pub feature_count: usize,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Paginated attribute table column descriptor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureColumnInfo {
    pub name: String,
    pub data_type: String,
}

/// One row of a paginated attribute query.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureTableRow {
    pub index: usize,
    pub geom_type: String,
    pub centroid: Option<[f64; 2]>,
    pub bbox: Option<[f64; 4]>,
    pub properties: Map<String, JsonValue>,
}

/// Paginated, backend-filtered and backend-sorted feature table response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureQueryPage {
    pub total_count: usize,
    pub filtered_count: usize,
    pub columns: Vec<FeatureColumnInfo>,
    pub rows: Vec<FeatureTableRow>,
}

/// Summary statistics for a single dataset column.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnStats {
    pub field: String,
    pub count: usize,
    pub null_count: usize,
    pub numeric_count: usize,
    pub distinct_count: usize,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mean: Option<f64>,
    pub median: Option<f64>,
    pub std_dev: Option<f64>,
    pub sum: Option<f64>,
}

/// Geodesic measurement result computed by Rust.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeasureResult {
    pub mode: String,
    pub length_meters: f64,
    pub area_sq_meters: f64,
    pub perimeter_meters: f64,
    pub bearing_deg: Option<f64>,
    pub vertex_count: usize,
}

/// Local-origin meters-rebased 3D DEM terrain mesh ready for Three.js `BufferGeometry`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerrainMeshResult {
    pub width: usize,
    pub height: usize,
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub colors: Vec<f32>,
    pub indices: Vec<u32>,
    pub min_elevation: f64,
    pub max_elevation: f64,
    pub width_meters: f64,
    pub height_meters: f64,
    pub bbox: [f64; 4],
}

/// Feature triangle range metadata for 3D raycast picking.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtrusionPick {
    pub feature_index: usize,
    pub start_triangle: u32,
    pub triangle_count: u32,
    pub label: String,
    pub value: Option<f64>,
    pub centroid: [f64; 2],
}

/// Local-origin meters-rebased 3D vector extrusion mesh ready for Three.js.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtrusionMeshResult {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub colors: Vec<f32>,
    pub indices: Vec<u32>,
    pub feature_count: usize,
    pub min_value: f64,
    pub max_value: f64,
    pub extent_meters: [f64; 2],
    pub origin_lng_lat: [f64; 2],
    pub feature_picks: Vec<ExtrusionPick>,
}

/// Single sampled vertex along an elevation cross-section profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElevationProfilePoint {
    pub distance_m: f64,
    pub lng: f64,
    pub lat: f64,
    pub elevation: f64,
}

/// Terrain cross-section elevation profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElevationProfileResult {
    pub points: Vec<ElevationProfilePoint>,
    pub min_elevation: f64,
    pub max_elevation: f64,
    pub total_distance_m: f64,
    pub elevation_gain_m: f64,
    pub elevation_loss_m: f64,
}

/// Match returned by spatial R-tree nearest or radius search.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpatialSearchMatch {
    pub feature_index: usize,
    pub distance_meters: f64,
    pub centroid: [f64; 2],
    pub properties: Map<String, JsonValue>,
}

/// Spatial search results wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpatialSearchResult {
    pub matches: Vec<SpatialSearchMatch>,
}

/// Summary of importing a workspace project bundle.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectBundleImportResult {
    pub datasets_imported: usize,
    pub layers_imported: usize,
    pub bookmarks_imported: usize,
    pub settings_restored: bool,
}

/// Outcome of provisioning a built-in offline sample dataset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SampleDatasetOutcome {
    pub dataset: Option<DatasetDetail>,
    pub layer: Option<Layer>,
    pub raster: Option<RasterSummary>,
}

/// Runtime system diagnostics for the Settings page.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemInfo {
    pub app_version: String,
    pub rust_edition: String,
    pub sqlite_version: String,
    pub cpu_threads: usize,
    pub wal_enabled: bool,
    pub active_mode: String,
}

/// Flexible CRS / EPSG specification accepting either an integer EPSG code
/// (e.g. `4326`, `3857`) or a string (`"EPSG:4326"`, `"+proj=..."`).
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum EpsgSpec {
    Code(u32),
    Text(String),
}

impl EpsgSpec {
    pub fn to_crs_string(&self) -> String {
        match self {
            EpsgSpec::Code(code) => format!("EPSG:{code}"),
            EpsgSpec::Text(s) => s.clone(),
        }
    }
}
