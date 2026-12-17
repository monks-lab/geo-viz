import { invokeCommand } from "./transport";
import type {
  AppSettings,
  CalculationRun,
  CalculationTab,
  ClassBreak,
  ColumnStats,
  ConvertFormatResult,
  DatabaseStats,
  DatasetDetail,
  DatasetSummary,
  DeleteLayerResult,
  ElevationProfileResult,
  ExtrusionMeshData,
  FeatureQueryResult,
  ImportOutcome,
  Layer,
  MapBookmark,
  MeasureResult,
  ProjectImportSummary,
  RasterSummary,
  SampleDatasetOutcome,
  SamplePreset,
  SpatialAnalysisResult,
  SpatialSearchResult,
  SqlQueryResult,
  SystemInfo,
  TerrainMeshData,
} from "./types";

export const api = {
  // ---- Ingestion & Provisioning ----
  importDataset: (name: string | null, payload: string, sourceFormat: string) =>
    invokeCommand<ImportOutcome>("import_dataset", {
      name,
      payload,
      source_format: sourceFormat,
    }),

  addResultLayer: (result: SpatialAnalysisResult) =>
    invokeCommand<Layer>("add_result_layer", { result }),

  createSampleDataset: (preset: SamplePreset) =>
    invokeCommand<SampleDatasetOutcome>("create_sample_dataset", { preset }),

  // ---- Datasets ----
  listDatasets: () => invokeCommand<DatasetSummary[]>("list_datasets"),
  getDataset: (id: string) => invokeCommand<DatasetDetail | null>("get_dataset", { id }),
  saveDataset: (dataset: DatasetDetail) => invokeCommand<void>("save_dataset", { dataset }),
  deleteDataset: (id: string) => invokeCommand<boolean>("delete_dataset", { id }),

  // ---- Attribute Engine ----
  queryDatasetFeatures: (params: {
    dataset_id: string;
    search?: string | null;
    sort_by?: string | null;
    sort_dir?: "asc" | "desc" | null;
    offset?: number;
    limit?: number;
  }) => invokeCommand<FeatureQueryResult>("query_dataset_features", params),

  computeColumnStats: (datasetId: string, field: string) =>
    invokeCommand<ColumnStats>("compute_column_stats", {
      dataset_id: datasetId,
      field,
    }),

  editFeatureProperties: (
    datasetId: string,
    featureIndex: number,
    properties: Record<string, unknown>,
  ) =>
    invokeCommand<DatasetSummary>("edit_feature_properties", {
      dataset_id: datasetId,
      feature_index: featureIndex,
      properties,
    }),

  deleteDatasetFeatures: (datasetId: string, featureIndices: number[]) =>
    invokeCommand<DatasetSummary>("delete_dataset_features", {
      dataset_id: datasetId,
      feature_indices: featureIndices,
    }),

  // ---- Layers ----
  listLayers: () => invokeCommand<Layer[]>("list_layers"),
  saveLayer: (layer: Layer) => invokeCommand<void>("save_layer", { layer }),
  deleteLayer: (id: string) => invokeCommand<DeleteLayerResult | boolean>("delete_layer", { id }),
  reorderLayers: (layerIds: string[]) =>
    invokeCommand<Layer[]>("reorder_layers", { layer_ids: layerIds }),

  // ---- Symbology ----
  computeClassBreaks: (
    datasetId: string,
    field: string,
    method: string,
    numClasses: number,
    ramp?: string,
  ) =>
    invokeCommand<ClassBreak[]>("compute_class_breaks", {
      dataset_id: datasetId,
      field,
      method,
      n_classes: numClasses,
      num_classes: numClasses,
      ramp,
    }),

  // ---- Rasters ----
  importRaster: (name: string | null, tiffBase64: string) =>
    invokeCommand<RasterSummary>("import_raster", { name, tiff_base64: tiffBase64 }),
  listRasters: () => invokeCommand<RasterSummary[]>("list_rasters"),
  deleteRaster: (id: string) => invokeCommand<boolean>("delete_raster", { id }),

  // ---- Measurement & Spatial Search ----
  measureGeometry: (mode: "distance" | "area", coords: [number, number][]) =>
    invokeCommand<MeasureResult>("measure_geometry", { mode, coords }),

  queryNearestFeatures: (datasetId: string, lng: number, lat: number, k = 5) =>
    invokeCommand<SpatialSearchResult>("query_nearest_features", {
      dataset_id: datasetId,
      lng,
      lat,
      k,
    }),

  queryWithinRadius: (datasetId: string, lng: number, lat: number, radiusMeters: number) =>
    invokeCommand<SpatialSearchResult>("query_within_radius", {
      dataset_id: datasetId,
      lng,
      lat,
      radius_meters: radiusMeters,
    }),

  // ---- 3D Mesh & Terrain Analytics ----
  generateTerrainMesh: (rasterId: string, maxRes = 128, verticalExaggeration = 2.0) =>
    invokeCommand<TerrainMeshData>("generate_terrain_mesh", {
      raster_id: rasterId,
      max_res: maxRes,
      vertical_exaggeration: verticalExaggeration,
    }),

  generateExtrusionMesh: (params: {
    dataset_id: string;
    height_field?: string | null;
    height_scale?: number;
    color_field?: string | null;
    ramp?: string | null;
  }) => invokeCommand<ExtrusionMeshData>("generate_extrusion_mesh", params),

  extractElevationProfile: (rasterId: string, coords: [number, number][], samples = 64) =>
    invokeCommand<ElevationProfileResult>("extract_elevation_profile", {
      raster_id: rasterId,
      coords,
      samples,
    }),

  generateContours: (rasterId: string, interval: number, layerName?: string) =>
    invokeCommand<SpatialAnalysisResult>("generate_contours", {
      raster_id: rasterId,
      interval,
      layer_name: layerName,
    }),

  reprojectDataset: (
    datasetId: string,
    sourceEpsg: number,
    targetEpsg: number,
    outputName?: string,
  ) =>
    invokeCommand<ImportOutcome>("reproject_dataset", {
      dataset_id: datasetId,
      source_epsg: sourceEpsg,
      target_epsg: targetEpsg,
      output_name: outputName,
    }),

  // ---- Bookmarks ----
  listBookmarks: () => invokeCommand<MapBookmark[]>("list_bookmarks"),
  saveBookmark: (bookmark: MapBookmark) => invokeCommand<void>("save_bookmark", { bookmark }),
  deleteBookmark: (id: string) => invokeCommand<boolean>("delete_bookmark", { id }),

  // ---- Calculation Tabs & History ----
  listCalculationTabs: () => invokeCommand<CalculationTab[]>("list_calculation_tabs"),
  saveCalculationTab: (tab: CalculationTab) =>
    invokeCommand<void>("save_calculation_tab", { tab }),
  deleteCalculationTab: (id: string) =>
    invokeCommand<boolean>("delete_calculation_tab", { id }),
  listCalculationHistory: (limit = 25) =>
    invokeCommand<CalculationRun[]>("list_calculation_history", { limit }),
  clearCalculationHistory: () => invokeCommand<number>("clear_calculation_history"),

  // ---- Generic Geoprocessing Dispatch (32+ tools) ----
  runToolCommand: (command: string, args: Record<string, unknown>) =>
    invokeCommand<SpatialAnalysisResult>(command, args),

  // ---- Format Conversion & Export ----
  convertFormat: (inputFormat: string, outputFormat: string, content: string) =>
    invokeCommand<ConvertFormatResult>("convert_format", {
      input_format: inputFormat,
      output_format: outputFormat,
      content,
    }),

  exportDataset: (datasetId: string, format: string) =>
    invokeCommand<ConvertFormatResult>("export_dataset", {
      dataset_id: datasetId,
      format,
    }),

  // ---- SQL & Database ----
  executeSqlQuery: (sql: string) => invokeCommand<SqlQueryResult>("execute_sql_query", { sql }),
  getDatabaseStats: () => invokeCommand<DatabaseStats>("get_database_stats"),
  vacuumDatabase: () => invokeCommand<DatabaseStats>("vacuum_database"),

  // ---- Settings & Project Bundle & System Info ----
  getSettings: () => invokeCommand<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invokeCommand<AppSettings>("save_settings", { settings }),
  resetSettings: () => invokeCommand<AppSettings>("reset_settings"),
  exportProjectBundle: () => invokeCommand<string>("export_project_bundle"),
  importProjectBundle: (bundleJson: string) =>
    invokeCommand<ProjectImportSummary>("import_project_bundle", { bundle_json: bundleJson }),
  getSystemInfo: () => invokeCommand<SystemInfo>("get_system_info"),
};
