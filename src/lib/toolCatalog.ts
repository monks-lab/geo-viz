export type ToolIconName =
  | "circle"
  | "hexagon"
  | "target"
  | "square"
  | "activity"
  | "bar-chart-2"
  | "grid"
  | "git-commit"
  | "filter"
  | "dices"
  | "layers"
  | "combine"
  | "table"
  | "file-spreadsheet"
  | "shield-check"
  | "crosshair"
  | "move-up-right"
  | "flame"
  | "trending-up"
  | "cloud"
  | "gem"
  | "route"
  | "circle-dashed"
  | "table-2"
  | "mountain"
  | "sun"
  | "calculator"
  | "waves"
  | "chart-column"
  | "eye"
  | "spline"
  | "globe"
  | "radar"
  | "trending-down";

export interface ToolInfo {
  key: string;
  command: string;
  name: string;
  icon: ToolIconName;
  shortHint: string;
  category: string;
  isRaster?: boolean;
  isNewV4?: boolean;
}

export interface ToolCategory {
  id: string;
  name: string;
  tools: ToolInfo[];
}

export const TOOL_CATEGORIES: ToolCategory[] = [
  {
    id: "proximity",
    name: "Proximity & Envelopes",
    tools: [
      {
        key: "buffer",
        command: "run_buffer_tool",
        name: "Buffer",
        icon: "circle",
        shortHint: "Geodesic outward buffer polygons",
        category: "Proximity & Envelopes",
      },
      {
        key: "convex_hull",
        command: "run_convex_hull_tool",
        name: "Convex Hull",
        icon: "hexagon",
        shortHint: "Minimum enclosing convex polygon",
        category: "Proximity & Envelopes",
      },
      {
        key: "centroid",
        command: "run_centroid_tool",
        name: "Centroids",
        icon: "target",
        shortHint: "Feature geometric center points",
        category: "Proximity & Envelopes",
      },
      {
        key: "bbox",
        command: "run_bounding_box_tool",
        name: "Bounding Box",
        icon: "square",
        shortHint: "Minimum bounding rectangle",
        category: "Proximity & Envelopes",
      },
      {
        key: "distance_matrix",
        command: "run_distance_matrix_tool",
        name: "Nearest Neighbor Matrix",
        icon: "git-commit",
        shortHint: "Pairwise links to nearest target",
        category: "Proximity & Envelopes",
      },
      {
        key: "radius_search",
        command: "query_within_radius",
        name: "Radius / k-NN Search",
        icon: "radar",
        shortHint: "R-tree spatial index lookup",
        category: "Proximity & Envelopes",
        isNewV4: true,
      },
    ],
  },
  {
    id: "generalization",
    name: "Generalization & CRS",
    tools: [
      {
        key: "simplify",
        command: "run_simplify_tool",
        name: "Simplify Geometry",
        icon: "activity",
        shortHint: "Douglas-Peucker decimation",
        category: "Generalization & CRS",
      },
      {
        key: "metrics",
        command: "run_metrics_tool",
        name: "Spatial Metrics",
        icon: "bar-chart-2",
        shortHint: "Geodesic area, perimeter & summary",
        category: "Generalization & CRS",
      },
      {
        key: "reproject",
        command: "reproject_dataset",
        name: "CRS Reprojection",
        icon: "globe",
        shortHint: "Transform between EPSG projections",
        category: "Generalization & CRS",
        isNewV4: true,
      },
    ],
  },
  {
    id: "density",
    name: "Density & Sampling",
    tools: [
      {
        key: "spatial_binning",
        command: "run_spatial_binning_tool",
        name: "Hexbin & Grid Density",
        icon: "grid",
        shortHint: "Aggregate points into hex/square cells",
        category: "Density & Sampling",
      },
      {
        key: "spatial_query",
        command: "run_spatial_query_tool",
        name: "Spatial & Attribute Filter",
        icon: "filter",
        shortHint: "Geometric predicate & attribute query",
        category: "Density & Sampling",
      },
      {
        key: "random_points",
        command: "run_random_points_tool",
        name: "Random Sampling",
        icon: "dices",
        shortHint: "Uniform synthetic points in extent",
        category: "Density & Sampling",
      },
    ],
  },
  {
    id: "overlay",
    name: "Overlay, Joins & Topology",
    tools: [
      {
        key: "overlay",
        command: "run_overlay_tool",
        name: "Overlay Analysis",
        icon: "layers",
        shortHint: "Intersect, difference, XOR or clip",
        category: "Overlay, Joins & Topology",
      },
      {
        key: "dissolve",
        command: "run_dissolve_tool",
        name: "Dissolve / Union",
        icon: "combine",
        shortHint: "Merge adjacent polygons by attribute",
        category: "Overlay, Joins & Topology",
      },
      {
        key: "spatial_join",
        command: "run_spatial_join_tool",
        name: "Spatial Join",
        icon: "table",
        shortHint: "Attach target polygon attributes",
        category: "Overlay, Joins & Topology",
      },
      {
        key: "join_csv",
        command: "run_join_csv_tool",
        name: "CSV Attribute Join",
        icon: "file-spreadsheet",
        shortHint: "Join tabular CSV columns by key",
        category: "Overlay, Joins & Topology",
      },
      {
        key: "topology_check",
        command: "run_topology_tool",
        name: "Topology Validation",
        icon: "shield-check",
        shortHint: "Check overlaps, dangles & coverage",
        category: "Overlay, Joins & Topology",
      },
    ],
  },
  {
    id: "statistics",
    name: "Spatial Statistics",
    tools: [
      {
        key: "mean_center",
        command: "run_mean_center_tool",
        name: "Mean Center",
        icon: "crosshair",
        shortHint: "Geographic mean of centroids",
        category: "Spatial Statistics",
      },
      {
        key: "median_center",
        command: "run_median_center_tool",
        name: "Median Center",
        icon: "target",
        shortHint: "Weiszfeld geometric median",
        category: "Spatial Statistics",
      },
      {
        key: "directional_mean",
        command: "run_directional_mean_tool",
        name: "Directional Trend",
        icon: "move-up-right",
        shortHint: "Linear directional mean bearing",
        category: "Spatial Statistics",
      },
      {
        key: "morans_i",
        command: "run_morans_i_tool",
        name: "Moran's I",
        icon: "activity",
        shortHint: "Global spatial autocorrelation",
        category: "Spatial Statistics",
      },
      {
        key: "getis_ord",
        command: "run_getis_ord_tool",
        name: "Hot Spot (Gi*)",
        icon: "flame",
        shortHint: "Getis-Ord Gi* significance z-scores",
        category: "Spatial Statistics",
      },
      {
        key: "ols_regression",
        command: "run_ols_tool",
        name: "OLS Regression",
        icon: "trending-up",
        shortHint: "Multivariate spatial linear model",
        category: "Spatial Statistics",
      },
    ],
  },
  {
    id: "geostatistics",
    name: "Geostatistics",
    tools: [
      {
        key: "idw",
        command: "run_idw_tool",
        name: "IDW Interpolation",
        icon: "cloud",
        shortHint: "Inverse-distance weighted surface",
        category: "Geostatistics",
      },
      {
        key: "kriging",
        command: "run_kriging_tool",
        name: "Ordinary Kriging",
        icon: "gem",
        shortHint: "Variogram prediction + std error",
        category: "Geostatistics",
      },
    ],
  },
  {
    id: "network",
    name: "Network Analysis",
    tools: [
      {
        key: "shortest_path",
        command: "run_shortest_path_tool",
        name: "Shortest Path",
        icon: "route",
        shortHint: "Dijkstra / A* network routing",
        category: "Network Analysis",
      },
      {
        key: "service_area",
        command: "run_service_area_tool",
        name: "Service Area",
        icon: "circle-dashed",
        shortHint: "Reachable network isochrone",
        category: "Network Analysis",
      },
      {
        key: "od_matrix",
        command: "run_od_matrix_tool",
        name: "OD Cost Matrix",
        icon: "table-2",
        shortHint: "Origin–destination network costs",
        category: "Network Analysis",
      },
    ],
  },
  {
    id: "raster",
    name: "Raster & Terrain",
    tools: [
      {
        key: "slope",
        command: "run_slope_tool",
        name: "Slope & Aspect",
        icon: "mountain",
        shortHint: "3×3 Horn terrain gradient (°)",
        category: "Raster & Terrain",
        isRaster: true,
      },
      {
        key: "hillshade",
        command: "run_hillshade_tool",
        name: "Hillshade",
        icon: "sun",
        shortHint: "Lambertian shaded relief",
        category: "Raster & Terrain",
        isRaster: true,
      },
      {
        key: "contours",
        command: "generate_contours",
        name: "Contour Lines",
        icon: "spline",
        shortHint: "Marching-squares elevation isolines",
        category: "Raster & Terrain",
        isRaster: true,
        isNewV4: true,
      },
      {
        key: "elevation_profile",
        command: "extract_elevation_profile",
        name: "Elevation Profile",
        icon: "trending-down",
        shortHint: "Terrain transect cross-section",
        category: "Raster & Terrain",
        isRaster: true,
        isNewV4: true,
      },
      {
        key: "raster_calculator",
        command: "run_raster_calculator_tool",
        name: "Raster Calculator",
        icon: "calculator",
        shortHint: "Cell-by-cell map algebra",
        category: "Raster & Terrain",
        isRaster: true,
      },
      {
        key: "d8_flow",
        command: "run_d8_tool",
        name: "D8 Flow Hydrology",
        icon: "waves",
        shortHint: "Flow direction & accumulation",
        category: "Raster & Terrain",
        isRaster: true,
      },
      {
        key: "zonal_stats",
        command: "run_zonal_stats_tool",
        name: "Zonal Statistics",
        icon: "chart-column",
        shortHint: "Raster stats per polygon zone",
        category: "Raster & Terrain",
        isRaster: true,
      },
      {
        key: "viewshed",
        command: "run_viewshed_tool",
        name: "Viewshed",
        icon: "eye",
        shortHint: "Line-of-sight visibility",
        category: "Raster & Terrain",
        isRaster: true,
      },
    ],
  },
];

export const ALL_TOOLS: ToolInfo[] = TOOL_CATEGORIES.flatMap((c) => c.tools);

export const TOOL_BY_KEY: Record<string, ToolInfo> = Object.fromEntries(
  ALL_TOOLS.map((t) => [t.key, t]),
);

/**
 * Isolated per-tab parameter draft with clean non-overlapping keys
 * (eliminates v3's `_overlayOp` / `_maskDatasetId` collision bugs!).
 */
export interface ToolDraft {
  datasetId: string;
  rasterId: string;
  secondRasterId: string;
  // Buffer
  bufferDistance: number;
  bufferSteps: number;
  // Hull & BBox
  perFeature: boolean;
  // Simplify
  toleranceDeg: number;
  // Binning
  gridType: "hexbin" | "square";
  cellSizeKm: number;
  // Distance matrix
  distanceTargetId: string;
  // Spatial Query
  queryMaskId: string;
  spatialRelation: "intersects" | "within" | "contains" | "disjoint";
  filterField: string;
  filterOp: string;
  filterValue: string;
  // Random points
  pointCount: number;
  restrictToPolygons: boolean;
  // Overlay
  overlayOp: "intersection" | "difference" | "symmetric_difference" | "clip";
  overlayBoundaryId: string;
  // Dissolve
  groupField: string;
  // Spatial Join
  joinTargetId: string;
  // Topology (STRICTLY separate from overlayOp!)
  topologyRule: "must_not_overlap" | "must_not_have_dangles" | "must_be_covered_by";
  topologyCoverId: string;
  // CSV Join
  keyField: string;
  csvKey: string;
  csvText: string;
  // Spatial stats & geostatistics
  statField: string;
  explanatoryCsv: string;
  bandMeters: string;
  statCellSizeKm: number;
  statMaxNeighbors: number;
  idwPower: number;
  variogramModel: "spherical" | "exponential" | "gaussian";
  // Network
  startLng: number;
  startLat: number;
  endLng: number;
  endLat: number;
  algorithm: "dijkstra" | "astar";
  maxDistanceM: number;
  odOriginsId: string;
  odDestinationsId: string;
  // Raster
  azimuth: number;
  altitude: number;
  expression: string;
  zonalZonesId: string;
  observerLng: number;
  observerLat: number;
  observerHeight: number;
  contourInterval: number;
  // Elevation profile
  profileStartLng: number;
  profileStartLat: number;
  profileEndLng: number;
  profileEndLat: number;
  profileSamples: number;
  // Reproject
  sourceEpsg: number;
  targetEpsg: number;
  reprojectName: string;
  // Radius / k-NN search
  searchMode: "radius" | "nearest";
  searchLng: number;
  searchLat: number;
  searchRadiusM: number;
  searchK: number;
}

export function createDefaultToolDraft(defaultDatasetId = "", defaultBufferSteps = 24): ToolDraft {
  return {
    datasetId: defaultDatasetId,
    rasterId: "",
    secondRasterId: "",
    bufferDistance: 25000,
    bufferSteps: defaultBufferSteps,
    perFeature: false,
    toleranceDeg: 0.05,
    gridType: "hexbin",
    cellSizeKm: 50,
    distanceTargetId: "",
    queryMaskId: "",
    spatialRelation: "intersects",
    filterField: "",
    filterOp: ">",
    filterValue: "0",
    pointCount: 100,
    restrictToPolygons: false,
    overlayOp: "intersection",
    overlayBoundaryId: "",
    groupField: "",
    joinTargetId: "",
    topologyRule: "must_not_overlap",
    topologyCoverId: "",
    keyField: "",
    csvKey: "",
    csvText: "",
    statField: "",
    explanatoryCsv: "",
    bandMeters: "",
    statCellSizeKm: 20,
    statMaxNeighbors: 12,
    idwPower: 2,
    variogramModel: "spherical",
    startLng: 0,
    startLat: 0,
    endLng: 0.1,
    endLat: 0.1,
    algorithm: "dijkstra",
    maxDistanceM: 10000,
    odOriginsId: "",
    odDestinationsId: "",
    azimuth: 315,
    altitude: 45,
    expression: "a * 1.0",
    zonalZonesId: "",
    observerLng: 7.5,
    observerLat: 46.5,
    observerHeight: 15,
    contourInterval: 200,
    profileStartLng: 7.2,
    profileStartLat: 46.3,
    profileEndLng: 7.8,
    profileEndLat: 46.7,
    profileSamples: 64,
    sourceEpsg: 4326,
    targetEpsg: 3857,
    reprojectName: "",
    searchMode: "radius",
    searchLng: 0,
    searchLat: 0,
    searchRadiusM: 500000,
    searchK: 5,
  };
}
