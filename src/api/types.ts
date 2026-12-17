// 1:1 snake_case TypeScript contracts matching src-tauri/src/models.rs & locked v4 IPC (#10)

export type AppView = "map" | "tools" | "database" | "converter" | "settings";

export type ThemeMode = "system" | "dark" | "light";
export type AccentPreset = "ocean" | "emerald" | "amber" | "violet";
export type UiDensity = "compact" | "comfortable";
export type AnimationLevel = "full" | "reduced" | "off";
export type BasemapKey = "offline" | "dark" | "light" | "osm" | "satellite" | "topo";
export type CoordFormat = "dd" | "dms" | "utm";
export type UnitSystem = "metric" | "imperial" | "nautical";
export type ClassificationMethod =
  | "equal_interval"
  | "quantile"
  | "jenks"
  | "std_dev"
  | "categorical";
export type ColorRamp =
  | "viridis"
  | "plasma"
  | "magma"
  | "cividis"
  | "blues"
  | "spectral"
  | "rdylbu"
  | "ylgnbu"
  | "teal";

export type SamplePreset = "world_cities" | "urban_districts" | "road_network" | "alpine_dem";

export interface FieldSchema {
  name: string;
  field_type: string;
  sample_value?: string | null;
}

export interface DatasetSummary {
  id: string;
  name: string;
  format: string;
  feature_count: number;
  geom_types: string[];
  bbox?: number[] | null;
  properties_schema: FieldSchema[];
  created_at: string;
  updated_at: string;
}

export interface DatasetDetail extends DatasetSummary {
  geojson: string;
}

export interface ClassBreak {
  min: number;
  max: number;
  color: string;
  label: string;
  category?: string | null;
}

export interface Classification {
  field: string;
  method: string;
  ramp?: string | null;
  breaks: ClassBreak[];
}

export interface LayerStyle {
  fill_color: string;
  fill_opacity: number;
  stroke_color: string;
  stroke_width: number;
  stroke_opacity: number;
  point_radius: number;
  dash_array?: string | null;
  shape_type: string;
  classification?: Classification | null;
  label_field?: string | null;
  blend_mode?: string | null;
}

export interface Layer {
  id: string;
  dataset_id: string;
  name: string;
  is_visible: boolean;
  opacity: number;
  style: LayerStyle;
  z_index: number;
  created_at: string;
}

export interface ImportOutcome {
  dataset: DatasetDetail;
  layer: Layer;
}

export interface DeleteLayerResult {
  deleted_layer_id: string;
  deleted_dataset_id?: string | null;
}

export interface RasterSummary {
  id: string;
  name: string;
  width: number;
  height: number;
  cell_size_m: number;
  bbox: number[];
  nodata?: number | null;
  created_at: string;
}

export interface SampleDatasetOutcome {
  dataset?: DatasetDetail | null;
  layer?: Layer | null;
  raster?: RasterSummary | null;
}

export interface MapBookmark {
  id: string;
  name: string;
  center_lat: number;
  center_lng: number;
  zoom: number;
  created_at: string;
}

export interface CalculationTab {
  id: string;
  title: string;
  active_tool: string;
  created_at: string;
  updated_at: string;
}

export interface StructuredMetric {
  key: string;
  label: string;
  formatted_value: string;
  raw_value?: unknown;
  unit?: string | null;
}

export interface SpatialAnalysisResult {
  tool_name: string;
  output_geojson: string;
  feature_count: number;
  execution_time_ms: number;
  summary_metrics: Record<string, unknown>;
  layer_name: string;
  structured_metrics?: StructuredMetric[];
  run_id?: string | null;
}

export interface CalculationRun {
  id: string;
  tab_id: string;
  tool_name: string;
  parameters_json: string;
  result_summary_json: string;
  execution_time_ms: number;
  created_at: string;
}

export interface DatabaseStats {
  dataset_count: number;
  layer_count: number;
  raster_count?: number;
  calculation_count: number;
  bookmark_count?: number;
  tab_count?: number;
  db_size_bytes: number;
  wal_mode?: boolean;
  sqlite_version?: string;
}

export interface SqlQueryResult {
  columns: string[];
  rows: unknown[][];
  row_count: number;
  truncated?: boolean;
  execution_time_ms: number;
}

export interface ConvertFormatResult {
  output: string;
  feature_count: number;
  warnings: string[];
}

export interface AppSettings {
  theme: ThemeMode;
  accent: AccentPreset;
  density: UiDensity;
  animations: AnimationLevel;
  font_scale: number;
  default_basemap: BasemapKey;
  coord_format: CoordFormat;
  unit_system: UnitSystem;
  auto_focus_small_imports: boolean;
  show_scale_bar: boolean;
  show_minimap: boolean;
  three_exaggeration: number;
  three_antialias: boolean;
  three_max_pixel_ratio: number;
  three_wireframe: boolean;
  default_buffer_steps: number;
  default_classification_method: ClassificationMethod;
  default_color_ramp: ColorRamp;
  auto_add_tool_results: boolean;
  max_preview_rows: number;
  single_key_shortcuts?: boolean;
}

export const DEFAULT_SETTINGS: AppSettings = {
  theme: "dark",
  accent: "ocean",
  density: "comfortable",
  animations: "full",
  font_scale: 1.0,
  default_basemap: "dark",
  coord_format: "dd",
  unit_system: "metric",
  auto_focus_small_imports: true,
  show_scale_bar: true,
  show_minimap: false,
  three_exaggeration: 1.5,
  three_antialias: true,
  three_max_pixel_ratio: 2,
  three_wireframe: false,
  default_buffer_steps: 24,
  default_classification_method: "quantile",
  default_color_ramp: "viridis",
  auto_add_tool_results: false,
  max_preview_rows: 250,
  single_key_shortcuts: true,
};

export interface FeatureColumnInfo {
  name: string;
  data_type: string;
}

export interface FeatureRow {
  index: number;
  geom_type: string;
  centroid?: [number, number] | null;
  bbox?: number[] | null;
  properties: Record<string, unknown>;
}

export interface FeatureQueryResult {
  total_count: number;
  filtered_count: number;
  columns: FeatureColumnInfo[];
  rows: FeatureRow[];
}

export interface ColumnStats {
  field: string;
  count: number;
  null_count: number;
  numeric_count: number;
  distinct_count: number;
  min?: number | null;
  max?: number | null;
  mean?: number | null;
  median?: number | null;
  std_dev?: number | null;
  sum?: number | null;
}

export interface MeasureResult {
  mode: string;
  length_meters: number;
  area_sq_meters: number;
  perimeter_meters: number;
  bearing_deg?: number | null;
  vertex_count: number;
}

export interface TerrainMeshData {
  width: number;
  height: number;
  positions: number[];
  normals: number[];
  colors: number[];
  indices: number[];
  min_elevation: number;
  max_elevation: number;
  width_meters: number;
  height_meters: number;
  bbox: number[];
}

export interface ExtrusionPickRange {
  feature_index: number;
  start_triangle: number;
  triangle_count: number;
  value?: number | null;
  label?: string | null;
  centroid?: [number, number];
}

export interface ExtrusionMeshData {
  positions: number[];
  normals: number[];
  colors: number[];
  indices: number[];
  feature_count: number;
  min_value: number;
  max_value: number;
  extent_meters: [number, number];
  origin_lng_lat: [number, number];
  feature_picks: ExtrusionPickRange[];
}

export interface ElevationProfilePoint {
  distance_m: number;
  lng: number;
  lat: number;
  elevation?: number | null;
}

export interface ElevationProfileResult {
  points: ElevationProfilePoint[];
  min_elevation: number;
  max_elevation: number;
  total_distance_m: number;
  elevation_gain_m: number;
  elevation_loss_m: number;
}

export interface SpatialSearchMatch {
  feature_index: number;
  distance_meters: number;
  centroid?: [number, number] | null;
  properties: Record<string, unknown>;
}

export interface SpatialSearchResult {
  matches: SpatialSearchMatch[];
}

export interface ProjectImportSummary {
  datasets_imported: number;
  layers_imported: number;
  bookmarks_imported: number;
  settings_restored: boolean;
}

export interface SystemInfo {
  app_version: string;
  rust_edition: string;
  sqlite_version: string;
  cpu_threads: number;
  wal_enabled: boolean;
  active_mode: string;
}
