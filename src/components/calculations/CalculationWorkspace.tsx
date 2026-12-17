import * as React from "react";
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Loader2,
  PanelLeft,
  Play,
  Plus,
  Search,
} from "lucide-react";
import { toast } from "sonner";
import { api } from "@/api/client";
import type { SpatialAnalysisResult } from "@/api/types";
import { AnimatedTabs, type AnimatedTabItem } from "@/components/aceternity/AnimatedTabs";
import { ToolIcon } from "@/components/layout/ToolIcon";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, NativeSelect, Textarea } from "@/components/ui/input";
import { HelpTip, Slider, Switch } from "@/components/ui/primitives";
import {
  ALL_TOOLS,
  createDefaultToolDraft,
  TOOL_BY_KEY,
  TOOL_CATEGORIES,
  type ToolDraft,
  type ToolInfo,
} from "@/lib/toolCatalog";
import { prefersReducedMotion } from "@/lib/utils";
import { useGeoStore } from "@/store/useGeoStore";
import { TelemetryPanel } from "./TelemetryPanel";

export const BUFFER_MIN_M = 100;
export const BUFFER_MAX_M = 250000;
const LOG_MIN = Math.log10(BUFFER_MIN_M);
const LOG_MAX = Math.log10(BUFFER_MAX_M);

/** Maps a buffer distance in meters [100..250,000] to a logarithmic slider position [0..1000]. */
export function bufferMetersToLogSlider(meters: number): number {
  const clamped = Math.min(BUFFER_MAX_M, Math.max(BUFFER_MIN_M, meters));
  return Math.round(((Math.log10(clamped) - LOG_MIN) / (LOG_MAX - LOG_MIN)) * 1000);
}

/** Maps a logarithmic slider position [0..1000] back to a nicely rounded distance in meters. */
export function logSliderToBufferMeters(position: number): number {
  const t = Math.min(1, Math.max(0, position / 1000));
  const raw = Math.pow(10, LOG_MIN + t * (LOG_MAX - LOG_MIN));
  let rounded: number;
  if (raw < 1000) {
    rounded = Math.round(raw / 10) * 10;
  } else if (raw < 10000) {
    rounded = Math.round(raw / 100) * 100;
  } else if (raw < 50000) {
    rounded = Math.round(raw / 500) * 500;
  } else {
    rounded = Math.round(raw / 1000) * 1000;
  }
  return Math.min(BUFFER_MAX_M, Math.max(BUFFER_MIN_M, rounded));
}

/**
 * Pure helper exported for unit testing: builds clean snake_case payload for any tool.
 */
export function buildToolCommandArgs(
  toolKey: string,
  draft: ToolDraft,
  tabId: string,
): { command: string; args: Record<string, unknown> } {
  const ds = draft.datasetId || null;
  const raster = draft.rasterId || null;

  switch (toolKey) {
    case "buffer":
      return {
        command: "run_buffer_tool",
        args: {
          dataset_id: ds,
          tab_id: tabId,
          distance_meters: draft.bufferDistance,
          steps: draft.bufferSteps,
        },
      };
    case "convex_hull":
      return {
        command: "run_convex_hull_tool",
        args: { dataset_id: ds, tab_id: tabId, per_feature: draft.perFeature },
      };
    case "centroid":
      return { command: "run_centroid_tool", args: { dataset_id: ds, tab_id: tabId } };
    case "bbox":
      return {
        command: "run_bounding_box_tool",
        args: { dataset_id: ds, tab_id: tabId, per_feature: draft.perFeature },
      };
    case "simplify":
      return {
        command: "run_simplify_tool",
        args: { dataset_id: ds, tab_id: tabId, tolerance_deg: draft.toleranceDeg },
      };
    case "metrics":
      return { command: "run_metrics_tool", args: { dataset_id: ds, tab_id: tabId } };
    case "spatial_binning":
      return {
        command: "run_spatial_binning_tool",
        args: {
          dataset_id: ds,
          tab_id: tabId,
          grid_type: draft.gridType,
          cell_size_km: draft.cellSizeKm,
        },
      };
    case "distance_matrix":
      return {
        command: "run_distance_matrix_tool",
        args: {
          source_dataset_id: ds,
          target_dataset_id: draft.distanceTargetId || null,
          tab_id: tabId,
        },
      };
    case "spatial_query":
      return {
        command: "run_spatial_query_tool",
        args: {
          source_dataset_id: ds,
          filter_dataset_id: draft.queryMaskId || null,
          spatial_relation: draft.spatialRelation,
          attribute_field: draft.filterField.trim() || null,
          attribute_op: draft.filterOp,
          attribute_val: draft.filterValue.trim() || null,
          tab_id: tabId,
        },
      };
    case "random_points":
      return {
        command: "run_random_points_tool",
        args: {
          dataset_id: ds,
          tab_id: tabId,
          count: draft.pointCount,
          restrict_to_polygons: draft.restrictToPolygons,
        },
      };
    case "overlay":
      return {
        command: "run_overlay_tool",
        args: {
          dataset_id: ds,
          overlay_dataset_id: draft.overlayBoundaryId || null,
          operation: draft.overlayOp,
          tab_id: tabId,
        },
      };
    case "dissolve":
      return {
        command: "run_dissolve_tool",
        args: {
          dataset_id: ds,
          group_field: draft.groupField.trim() || null,
          tab_id: tabId,
        },
      };
    case "spatial_join":
      return {
        command: "run_spatial_join_tool",
        args: {
          dataset_id: ds,
          join_dataset_id: draft.joinTargetId || null,
          tab_id: tabId,
        },
      };
    case "topology_check":
      return {
        command: "run_topology_tool",
        args: {
          dataset_id: ds,
          operation: draft.topologyRule,
          filter_dataset_id: draft.topologyCoverId || null,
          tab_id: tabId,
        },
      };
    case "join_csv":
      return {
        command: "run_join_csv_tool",
        args: {
          dataset_id: ds,
          key_field: draft.keyField.trim(),
          csv_key: draft.csvKey.trim() || draft.keyField.trim(),
          csv_text: draft.csvText,
          tab_id: tabId,
        },
      };
    case "mean_center":
      return { command: "run_mean_center_tool", args: { dataset_id: ds, tab_id: tabId } };
    case "median_center":
      return { command: "run_median_center_tool", args: { dataset_id: ds, tab_id: tabId } };
    case "directional_mean":
      return { command: "run_directional_mean_tool", args: { dataset_id: ds, tab_id: tabId } };
    case "morans_i":
      return {
        command: "run_morans_i_tool",
        args: { dataset_id: ds, attribute_field: draft.statField, tab_id: tabId },
      };
    case "getis_ord": {
      const band = draft.bandMeters.trim() ? Number(draft.bandMeters) : null;
      return {
        command: "run_getis_ord_tool",
        args: {
          dataset_id: ds,
          attribute_field: draft.statField,
          band_meters: band && Number.isFinite(band) ? band : null,
          tab_id: tabId,
        },
      };
    }
    case "ols_regression":
      return {
        command: "run_ols_tool",
        args: {
          dataset_id: ds,
          attribute_field: draft.statField,
          explanatory_csv: draft.explanatoryCsv,
          tab_id: tabId,
        },
      };
    case "idw":
      return {
        command: "run_idw_tool",
        args: {
          dataset_id: ds,
          attribute_field: draft.statField,
          idw_power: draft.idwPower,
          cell_size_km: draft.statCellSizeKm,
          max_neighbors: draft.statMaxNeighbors,
          tab_id: tabId,
        },
      };
    case "kriging":
      return {
        command: "run_kriging_tool",
        args: {
          dataset_id: ds,
          attribute_field: draft.statField,
          variogram_model: draft.variogramModel,
          cell_size_km: draft.statCellSizeKm,
          max_neighbors: draft.statMaxNeighbors,
          tab_id: tabId,
        },
      };
    case "shortest_path":
      return {
        command: "run_shortest_path_tool",
        args: {
          dataset_id: ds,
          start_lng: draft.startLng,
          start_lat: draft.startLat,
          end_lng: draft.endLng,
          end_lat: draft.endLat,
          algorithm: draft.algorithm,
          tab_id: tabId,
        },
      };
    case "service_area":
      return {
        command: "run_service_area_tool",
        args: {
          dataset_id: ds,
          start_lng: draft.startLng,
          start_lat: draft.startLat,
          max_distance_m: draft.maxDistanceM,
          tab_id: tabId,
        },
      };
    case "od_matrix":
      return {
        command: "run_od_matrix_tool",
        args: {
          dataset_id: ds,
          filter_dataset_id: draft.odOriginsId || null,
          target_dataset_id: draft.odDestinationsId || null,
          tab_id: tabId,
        },
      };
    case "slope":
      return { command: "run_slope_tool", args: { raster_id: raster, tab_id: tabId } };
    case "hillshade":
      return {
        command: "run_hillshade_tool",
        args: { raster_id: raster, azimuth: draft.azimuth, altitude: draft.altitude, tab_id: tabId },
      };
    case "raster_calculator":
      return {
        command: "run_raster_calculator_tool",
        args: {
          raster_id: raster,
          expression: draft.expression,
          second_raster_id: draft.secondRasterId || null,
          tab_id: tabId,
        },
      };
    case "d8_flow":
      return { command: "run_d8_tool", args: { raster_id: raster, tab_id: tabId } };
    case "zonal_stats":
      return {
        command: "run_zonal_stats_tool",
        args: { raster_id: raster, filter_dataset_id: draft.zonalZonesId || null, tab_id: tabId },
      };
    case "viewshed":
      return {
        command: "run_viewshed_tool",
        args: {
          raster_id: raster,
          observer_lng: draft.observerLng,
          observer_lat: draft.observerLat,
          observer_height_m: draft.observerHeight,
          tab_id: tabId,
        },
      };
    case "contours":
      return {
        command: "generate_contours",
        args: { raster_id: raster, interval: draft.contourInterval },
      };
    default:
      return { command: TOOL_BY_KEY[toolKey]?.command ?? toolKey, args: { dataset_id: ds, tab_id: tabId } };
  }
}

export function CalculationWorkspace() {
  const tabs = useGeoStore((s) => s.tabs);
  const activeTabId = useGeoStore((s) => s.activeTabId);
  const datasets = useGeoStore((s) => s.datasets);
  const rasters = useGeoStore((s) => s.rasters);
  const recentRuns = useGeoStore((s) => s.recentRuns);
  const settings = useGeoStore((s) => s.settings);
  const tabDrafts = useGeoStore((s) => s.tabDrafts);
  const tabResults = useGeoStore((s) => s.tabResults);

  const createTab = useGeoStore((s) => s.createTab);
  const switchTab = useGeoStore((s) => s.switchTab);
  const closeTab = useGeoStore((s) => s.closeTab);
  const setTabTool = useGeoStore((s) => s.setTabTool);
  const updateTabDraft = useGeoStore((s) => s.updateTabDraft);
  const setTabOutput = useGeoStore((s) => s.setTabOutput);
  const addTabResultToMap = useGeoStore((s) => s.addTabResultToMap);
  const clearCalculationHistory = useGeoStore((s) => s.clearCalculationHistory);
  const refreshCore = useGeoStore((s) => s.refreshCore);

  const [toolSearch, setToolSearch] = React.useState("");
  const [collapsedCats, setCollapsedCats] = React.useState<Record<string, boolean>>({});
  const [catalogOpen, setCatalogOpen] = React.useState(false);
  const [mobilePane, setMobilePane] = React.useState<"params" | "telemetry">("params");
  const [running, setRunning] = React.useState(false);
  const [runError, setRunError] = React.useState<string | null>(null);
  const perFeatureSwitchId = React.useId();
  const restrictPolygonsSwitchId = React.useId();

  const activeTab = tabs.find((t) => t.id === activeTabId) ?? tabs[0] ?? null;
  const activeTool: ToolInfo =
    (activeTab ? TOOL_BY_KEY[activeTab.active_tool] : null) ?? TOOL_BY_KEY.buffer;

  const draft: ToolDraft = React.useMemo(() => {
    if (!activeTab) return createDefaultToolDraft(datasets[0]?.id ?? "", settings.default_buffer_steps);
    return (
      tabDrafts[activeTab.id] ??
      createDefaultToolDraft(datasets[0]?.id ?? "", settings.default_buffer_steps)
    );
  }, [activeTab, tabDrafts, datasets, settings.default_buffer_steps]);

  const patch = React.useCallback(
    (partial: Partial<ToolDraft>) => {
      if (activeTab) updateTabDraft(activeTab.id, partial);
    },
    [activeTab, updateTabDraft],
  );

  // Auto-select first available dataset / raster for the active tab if empty
  React.useEffect(() => {
    if (!activeTab) return;
    if (!draft.datasetId && datasets.length > 0) {
      patch({ datasetId: datasets[0].id });
    }
    if (!draft.rasterId && rasters.length > 0) {
      patch({ rasterId: rasters[0].id });
    }
  }, [activeTab, draft.datasetId, draft.rasterId, datasets, rasters, patch]);

  const selectedDataset = React.useMemo(
    () => datasets.find((d) => d.id === draft.datasetId) ?? null,
    [datasets, draft.datasetId],
  );

  const polygonDatasets = React.useMemo(
    () =>
      datasets.filter((d) =>
        d.geom_types.some((g) => g === "Polygon" || g === "MultiPolygon"),
      ),
    [datasets],
  );

  const numericFields = React.useMemo(
    () =>
      (selectedDataset?.properties_schema ?? [])
        .filter((f) => f.field_type === "number" || f.field_type === "integer")
        .map((f) => f.name),
    [selectedDataset],
  );

  const allFields = React.useMemo(
    () => (selectedDataset?.properties_schema ?? []).map((f) => f.name),
    [selectedDataset],
  );

  const filteredCategories = React.useMemo(() => {
    const q = toolSearch.trim().toLowerCase();
    if (!q) return TOOL_CATEGORIES;
    return TOOL_CATEGORIES.map((cat) => ({
      ...cat,
      tools: cat.tools.filter(
        (t) =>
          t.name.toLowerCase().includes(q) ||
          t.shortHint.toLowerCase().includes(q) ||
          cat.name.toLowerCase().includes(q),
      ),
    })).filter((c) => c.tools.length > 0);
  }, [toolSearch]);

  const canRun = !running && (activeTool.isRaster ? Boolean(draft.rasterId) : Boolean(draft.datasetId));

  const disabledReason = React.useMemo(() => {
    if (running) return null;
    if (activeTool.isRaster && !draft.rasterId) {
      return rasters.length === 0
        ? "Import a GeoTIFF raster first to run this tool."
        : "Select an input raster to run.";
    }
    if (!activeTool.isRaster && !draft.datasetId) {
      return datasets.length === 0
        ? "Import or load a vector dataset first to run this tool."
        : "Select an input layer to run.";
    }
    return null;
  }, [running, activeTool.isRaster, draft.rasterId, draft.datasetId, rasters.length, datasets.length]);

  const execute = async () => {
    if (!activeTab || !canRun) return;
    setRunning(true);
    setRunError(null);

    try {
      const inputLabel = activeTool.isRaster
        ? rasters.find((r) => r.id === draft.rasterId)?.name ?? "Raster"
        : selectedDataset?.name ?? "Dataset";

      let result: SpatialAnalysisResult;
      let profile = null;

      if (activeTool.key === "reproject") {
        const t0 = performance.now();
        const outcome = await api.reprojectDataset(
          draft.datasetId,
          draft.sourceEpsg,
          draft.targetEpsg,
          draft.reprojectName.trim() || undefined,
        );
        const dt = Math.round(performance.now() - t0);
        await refreshCore();
        result = {
          tool_name: "reproject_dataset",
          output_geojson: outcome.dataset.geojson,
          feature_count: outcome.dataset.feature_count,
          execution_time_ms: dt,
          summary_metrics: {
            source_epsg: draft.sourceEpsg,
            target_epsg: draft.targetEpsg,
          },
          layer_name: outcome.layer.name,
          structured_metrics: [
            { key: "source_epsg", label: "Source CRS", formatted_value: `EPSG:${draft.sourceEpsg}` },
            { key: "target_epsg", label: "Target CRS", formatted_value: `EPSG:${draft.targetEpsg}` },
          ],
        };
        toast.success(`Reprojected into "${outcome.layer.name}"`);
      } else if (activeTool.key === "elevation_profile") {
        const t0 = performance.now();
        profile = await api.extractElevationProfile(
          draft.rasterId,
          [
            [draft.profileStartLng, draft.profileStartLat],
            [draft.profileEndLng, draft.profileEndLat],
          ],
          draft.profileSamples,
        );
        const dt = Math.round(performance.now() - t0);
        const fc = {
          type: "FeatureCollection",
          features: profile.points.map((p, idx) => ({
            type: "Feature",
            geometry: { type: "Point", coordinates: [p.lng, p.lat] },
            properties: { sample: idx, distance_m: p.distance_m, elevation_m: p.elevation },
          })),
        };
        result = {
          tool_name: "extract_elevation_profile",
          output_geojson: JSON.stringify(fc),
          feature_count: profile.points.length,
          execution_time_ms: dt,
          summary_metrics: {
            min_elevation_m: profile.min_elevation,
            max_elevation_m: profile.max_elevation,
            elevation_gain_m: profile.elevation_gain_m,
            total_distance_m: profile.total_distance_m,
          },
          layer_name: `${inputLabel} Profile`,
          structured_metrics: [
            { key: "min_elev", label: "Min Elevation", formatted_value: profile.min_elevation.toFixed(1), unit: "m" },
            { key: "max_elev", label: "Max Elevation", formatted_value: profile.max_elevation.toFixed(1), unit: "m" },
            { key: "gain", label: "Elevation Gain", formatted_value: profile.elevation_gain_m.toFixed(1), unit: "m" },
            { key: "loss", label: "Elevation Loss", formatted_value: profile.elevation_loss_m.toFixed(1), unit: "m" },
          ],
        };
      } else if (activeTool.key === "radius_search") {
        const t0 = performance.now();
        const searchRes =
          draft.searchMode === "radius"
            ? await api.queryWithinRadius(
                draft.datasetId,
                draft.searchLng,
                draft.searchLat,
                draft.searchRadiusM,
              )
            : await api.queryNearestFeatures(
                draft.datasetId,
                draft.searchLng,
                draft.searchLat,
                draft.searchK,
              );
        const dt = Math.round(performance.now() - t0);
        const fc = {
          type: "FeatureCollection",
          features: searchRes.matches
            .filter((m) => m.centroid)
            .map((m) => ({
              type: "Feature",
              geometry: { type: "Point", coordinates: m.centroid },
              properties: { ...m.properties, distance_m: Math.round(m.distance_meters) },
            })),
        };
        result = {
          tool_name: draft.searchMode === "radius" ? "query_within_radius" : "query_nearest_features",
          output_geojson: JSON.stringify(fc),
          feature_count: searchRes.matches.length,
          execution_time_ms: dt,
          summary_metrics: { match_count: searchRes.matches.length },
          layer_name: `${inputLabel} Search Matches`,
          structured_metrics: [
            { key: "matches", label: "Matched Features", formatted_value: String(searchRes.matches.length) },
            {
              key: "nearest_m",
              label: "Nearest Distance",
              formatted_value:
                searchRes.matches[0] !== undefined
                  ? (searchRes.matches[0].distance_meters / 1000).toFixed(2)
                  : "—",
              unit: "km",
            },
          ],
        };
      } else {
        const { command, args } = buildToolCommandArgs(activeTool.key, draft, activeTab.id);
        result = await api.runToolCommand(command, args);
      }

      setTabOutput(activeTab.id, {
        result,
        inputLabel,
        addedToMap: activeTool.key === "reproject",
        profile,
      });
      setMobilePane("telemetry");

      if (settings.auto_add_tool_results && activeTool.key !== "reproject" && result.output_geojson) {
        await addTabResultToMap(activeTab.id);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setRunError(msg);
      toast.error(msg);
    } finally {
      setRunning(false);
    }
  };

  const tabItems: AnimatedTabItem[] = tabs.map((t) => ({
    id: t.id,
    label: t.title,
    closable: tabs.length > 1,
  }));

  const currentOutput = activeTab ? tabResults[activeTab.id] ?? null : null;

  return (
    <section
      aria-label="Spatial Analysis Workspace"
      className="flex h-full w-full flex-1 flex-col overflow-hidden bg-background"
    >
      {/* Multi-Tab Bar (isolated state per tab!) */}
      <div className="flex h-10 shrink-0 items-center gap-2 border-b border-border bg-card px-3 overflow-x-auto">
        <Button
          variant={catalogOpen ? "secondary" : "ghost"}
          size="xs"
          className="lg:hidden shrink-0"
          onClick={() => setCatalogOpen((prev) => !prev)}
          aria-expanded={catalogOpen}
          aria-controls="spatial-tools-catalog"
        >
          <PanelLeft className="h-3.5 w-3.5" />
          Tools
        </Button>
        {activeTab && (
          <AnimatedTabs
            tabs={tabItems}
            activeId={activeTab.id}
            layoutId="calc-workspace-tabs"
            onSelect={switchTab}
            onClose={(id) => void closeTab(id)}
            size="sm"
            reducedMotion={settings.animations !== "full"}
          />
        )}
        <Button
          variant="ghost"
          size="xs"
          onClick={() => void createTab()}
          aria-label="New analysis tab"
        >
          <Plus className="h-3.5 w-3.5" />
          New Tab
        </Button>

        {/* Below 1200px: toggle between Parameter Form and Telemetry & Output */}
        <div
          role="tablist"
          aria-label="Workspace pane"
          className="ml-auto flex shrink-0 items-center rounded-md border border-border bg-background p-0.5 min-[1200px]:hidden"
        >
          <button
            type="button"
            role="tab"
            aria-selected={mobilePane === "params"}
            onClick={() => setMobilePane("params")}
            className={`rounded px-2 py-0.5 text-[0.6875rem] font-medium transition-colors cursor-pointer ${
              mobilePane === "params"
                ? "bg-accent text-foreground"
                : "text-muted-foreground hover:text-foreground"
            }`}
          >
            Parameters
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mobilePane === "telemetry"}
            onClick={() => setMobilePane("telemetry")}
            className={`flex items-center gap-1 rounded px-2 py-0.5 text-[0.6875rem] font-medium transition-colors cursor-pointer ${
              mobilePane === "telemetry"
                ? "bg-accent text-foreground"
                : "text-muted-foreground hover:text-foreground"
            }`}
          >
            <span>Telemetry</span>
            {currentOutput && (
              <span className="h-1.5 w-1.5 rounded-full bg-primary" aria-hidden="true" />
            )}
          </button>
        </div>
      </div>

      {/* 3-Column Analytical Body (responsive rails below lg / 1200px) */}
      <div className="relative flex min-h-0 flex-1 overflow-hidden">
        {/* Left: Searchable Collapsible Tool Catalog */}
        <aside
          id="spatial-tools-catalog"
          aria-label="Spatial tools catalog"
          className={`${
            catalogOpen
              ? "absolute inset-y-0 left-0 z-20 flex w-[264px] shadow-xl lg:static lg:shadow-none"
              : "hidden lg:flex lg:w-[264px]"
          } shrink-0 flex-col border-r border-border bg-card overflow-hidden`}
        >
          <div className="border-b border-border p-2.5">
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                value={toolSearch}
                onChange={(e) => setToolSearch(e.target.value)}
                placeholder={`Search ${ALL_TOOLS.length} tools...`}
                className="h-7 pl-8 text-xs"
                aria-label="Search spatial tools"
              />
            </div>
          </div>

          <div className="flex-1 overflow-y-auto p-2 space-y-2">
            {filteredCategories.map((cat) => {
              const isCollapsed = Boolean(collapsedCats[cat.id]) && !toolSearch.trim();
              return (
                <div key={cat.id}>
                  <button
                    type="button"
                    onClick={() =>
                      setCollapsedCats((prev) => ({ ...prev, [cat.id]: !prev[cat.id] }))
                    }
                    className="mb-1 flex w-full items-center gap-1 px-1.5 py-0.5 text-[0.6875rem] font-semibold uppercase tracking-wider text-muted-foreground hover:text-foreground cursor-pointer"
                  >
                    {isCollapsed ? (
                      <ChevronRight className="h-3 w-3" />
                    ) : (
                      <ChevronDown className="h-3 w-3" />
                    )}
                    <span>{cat.name}</span>
                    <span className="ml-auto font-mono text-[0.6875rem] opacity-70">{cat.tools.length}</span>
                  </button>

                  {!isCollapsed && (
                    <div className="space-y-1">
                      {cat.tools.map((tool) => {
                        const selected = activeTool.key === tool.key;
                        return (
                          <button
                            key={tool.key}
                            type="button"
                            onClick={() => {
                              if (activeTab) void setTabTool(activeTab.id, tool.key);
                              setRunError(null);
                              setCatalogOpen(false);
                              setMobilePane("params");
                            }}
                            className={`flex w-full items-center gap-2 rounded-lg border px-2.5 py-1.5 text-left transition-colors cursor-pointer ${
                              selected
                                ? "border-accent-glow/60 bg-accent text-foreground"
                                : "border-transparent bg-surface-raised/50 text-foreground hover:border-border hover:bg-surface-hover"
                            }`}
                          >
                            <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-background/80 text-accent-text">
                              <ToolIcon name={tool.icon} className="h-3.5 w-3.5" />
                            </span>
                            <div className="min-w-0 flex-1">
                              <div className="flex items-center gap-1.5">
                                <span className="truncate text-xs font-medium">{tool.name}</span>
                                {tool.isNewV4 && (
                                  <Badge variant="success" className="px-1 py-0 text-[0.6875rem]">
                                    NEW
                                  </Badge>
                                )}
                              </div>
                              <div className="truncate text-[0.6875rem] text-muted-foreground">
                                {tool.shortHint}
                              </div>
                            </div>
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </aside>

        {/* Center: Dynamic Parameter Form */}
        <div
          className={`${
            mobilePane === "telemetry" ? "hidden min-[1200px]:flex" : "flex"
          } min-w-0 flex-1 flex-col overflow-y-auto p-5`}
        >
          <div className="mx-auto flex w-full max-w-xl flex-1 flex-col gap-4">
            <header className="flex items-start justify-between border-b border-border pb-3">
              <div className="flex items-center gap-2.5">
                <div className="flex h-9 w-9 items-center justify-center rounded-lg border border-border-strong bg-surface-raised text-accent-text">
                  <ToolIcon name={activeTool.icon} className="h-4.5 w-4.5" />
                </div>
                <div>
                  <h2 className="text-sm font-semibold text-foreground">{activeTool.name}</h2>
                  <p className="text-xs text-muted-foreground">{activeTool.shortHint}</p>
                </div>
              </div>
              <Badge variant="secondary">{activeTool.category}</Badge>
            </header>

            {/* Primary Input Selector (Vector or Raster) */}
            {activeTool.isRaster ? (
              <ParamField label="Input Raster / DEM" unit="GeoTIFF">
                <NativeSelect
                  value={draft.rasterId}
                  onChange={(e) => patch({ rasterId: e.target.value })}
                >
                  <option value="">Select raster...</option>
                  {rasters.map((r) => (
                    <option key={r.id} value={r.id}>
                      {r.name} ({r.width}×{r.height} · {r.cell_size_m.toFixed(0)} m)
                    </option>
                  ))}
                </NativeSelect>
              </ParamField>
            ) : (
              <ParamField label="Input Vector Dataset" unit="Layer">
                <NativeSelect
                  value={draft.datasetId}
                  onChange={(e) => patch({ datasetId: e.target.value })}
                >
                  <option value="">Select dataset...</option>
                  {datasets.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.name} ({d.feature_count.toLocaleString()} features)
                    </option>
                  ))}
                </NativeSelect>
              </ParamField>
            )}

            {/* Tool-specific parameters */}
            {activeTool.key === "buffer" && (
              <>
                <ParamField
                  label="Buffer Radius"
                  unit="m"
                  tip="Geodesic outward buffer radius in meters around each geometry (logarithmic scale)."
                >
                  {(id) => (
                    <div className="flex items-center gap-3">
                      <Slider
                        min={0}
                        max={1000}
                        step={1}
                        ariaLabel="Buffer radius in meters"
                        value={[bufferMetersToLogSlider(draft.bufferDistance)]}
                        onValueChange={([pos]) =>
                          patch({ bufferDistance: logSliderToBufferMeters(pos) })
                        }
                      />
                      <Input
                        id={id}
                        type="number"
                        min={1}
                        value={draft.bufferDistance}
                        onChange={(e) =>
                          patch({ bufferDistance: Math.max(1, Number(e.target.value) || 1000) })
                        }
                        className="w-28 font-mono"
                      />
                    </div>
                  )}
                </ParamField>
                <ParamField label="Arc Segments" unit="steps" tip="Vertices per circular arc (higher = smoother).">
                  <Input
                    type="number"
                    min={8}
                    max={64}
                    value={draft.bufferSteps}
                    onChange={(e) =>
                      patch({ bufferSteps: Math.min(64, Math.max(8, Number(e.target.value) || 24)) })
                    }
                    className="w-28 font-mono"
                  />
                </ParamField>
              </>
            )}

            {(activeTool.key === "convex_hull" || activeTool.key === "bbox") && (
              <div className="flex items-center justify-between rounded-lg border border-border bg-card px-3 py-2.5">
                <div className="flex items-center gap-1.5 text-xs font-medium text-foreground">
                  <label htmlFor={perFeatureSwitchId} className="cursor-pointer">
                    Per-Feature Envelope
                  </label>
                  <HelpTip text="When enabled, builds an envelope per individual feature instead of one combined hull/box." />
                </div>
                <Switch
                  id={perFeatureSwitchId}
                  checked={draft.perFeature}
                  onCheckedChange={(v) => patch({ perFeature: v })}
                />
              </div>
            )}

            {activeTool.key === "simplify" && (
              <ParamField
                label="Douglas-Peucker Tolerance"
                unit="°"
                tip="Maximum perpendicular vertex deviation in degrees."
              >
                {(id) => (
                  <div className="flex items-center gap-3">
                    <Slider
                      min={0.001}
                      max={1}
                      step={0.005}
                      ariaLabel="Douglas-Peucker tolerance in degrees"
                      value={[Math.min(1, draft.toleranceDeg)]}
                      onValueChange={([v]) => patch({ toleranceDeg: v })}
                    />
                    <Input
                      id={id}
                      type="number"
                      step={0.001}
                      min={0.0001}
                      value={draft.toleranceDeg}
                      onChange={(e) => patch({ toleranceDeg: Number(e.target.value) || 0.01 })}
                      className="w-28 font-mono"
                    />
                  </div>
                )}
              </ParamField>
            )}

            {activeTool.key === "spatial_binning" && (
              <div className="grid grid-cols-2 gap-3">
                <ParamField label="Grid Pattern">
                  <NativeSelect
                    value={draft.gridType}
                    onChange={(e) => patch({ gridType: e.target.value as "hexbin" | "square" })}
                  >
                    <option value="hexbin">Hexagonal (Hexbin)</option>
                    <option value="square">Square Matrix</option>
                  </NativeSelect>
                </ParamField>
                <ParamField label="Cell Size" unit="km">
                  <Input
                    type="number"
                    min={0.5}
                    step={1}
                    value={draft.cellSizeKm}
                    onChange={(e) => patch({ cellSizeKm: Number(e.target.value) || 10 })}
                    className="font-mono"
                  />
                </ParamField>
              </div>
            )}

            {activeTool.key === "distance_matrix" && (
              <ParamField
                label="Target Dataset (Optional)"
                tip="Leave empty for self-nearest-neighbor matrix, or choose a target dataset."
              >
                <NativeSelect
                  value={draft.distanceTargetId}
                  onChange={(e) => patch({ distanceTargetId: e.target.value })}
                >
                  <option value="">Same dataset (self-matrix)</option>
                  {datasets.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.name}
                    </option>
                  ))}
                </NativeSelect>
              </ParamField>
            )}

            {activeTool.key === "spatial_query" && (
              <>
                <div className="grid grid-cols-2 gap-3">
                  <ParamField label="Spatial Relation">
                    <NativeSelect
                      value={draft.spatialRelation}
                      onChange={(e) =>
                        patch({
                          spatialRelation: e.target.value as
                            | "intersects"
                            | "within"
                            | "contains"
                            | "disjoint",
                        })
                      }
                    >
                      <option value="intersects">Intersects</option>
                      <option value="within">Within</option>
                      <option value="contains">Contains</option>
                      <option value="disjoint">Disjoint</option>
                    </NativeSelect>
                  </ParamField>
                  <ParamField label="Boundary Mask (Optional)">
                    <NativeSelect
                      value={draft.queryMaskId}
                      onChange={(e) => patch({ queryMaskId: e.target.value })}
                    >
                      <option value="">Attributes only</option>
                      {polygonDatasets.map((d) => (
                        <option key={d.id} value={d.id}>
                          {d.name}
                        </option>
                      ))}
                    </NativeSelect>
                  </ParamField>
                </div>
                <div className="grid grid-cols-3 gap-2">
                  <ParamField label="Field">
                    <NativeSelect
                      value={draft.filterField}
                      onChange={(e) => patch({ filterField: e.target.value })}
                    >
                      <option value="">Any</option>
                      {allFields.map((f) => (
                        <option key={f} value={f}>
                          {f}
                        </option>
                      ))}
                    </NativeSelect>
                  </ParamField>
                  <ParamField label="Operator">
                    <NativeSelect
                      value={draft.filterOp}
                      onChange={(e) => patch({ filterOp: e.target.value })}
                    >
                      {[">", ">=", "<", "<=", "=", "!=", "contains"].map((op) => (
                        <option key={op} value={op}>
                          {op}
                        </option>
                      ))}
                    </NativeSelect>
                  </ParamField>
                  <ParamField label="Value">
                    <Input
                      value={draft.filterValue}
                      onChange={(e) => patch({ filterValue: e.target.value })}
                    />
                  </ParamField>
                </div>
              </>
            )}

            {activeTool.key === "random_points" && (
              <>
                <ParamField label="Point Count" unit="pts">
                  <Input
                    type="number"
                    min={1}
                    max={10000}
                    value={draft.pointCount}
                    onChange={(e) => patch({ pointCount: Number(e.target.value) || 100 })}
                    className="w-36 font-mono"
                  />
                </ParamField>
                <div className="flex items-center justify-between rounded-lg border border-border bg-card px-3 py-2.5">
                  <label
                    htmlFor={restrictPolygonsSwitchId}
                    className="cursor-pointer text-xs font-medium text-foreground"
                  >
                    Restrict Inside Input Polygons
                  </label>
                  <Switch
                    id={restrictPolygonsSwitchId}
                    checked={draft.restrictToPolygons}
                    onCheckedChange={(v) => patch({ restrictToPolygons: v })}
                  />
                </div>
              </>
            )}

            {activeTool.key === "overlay" && (
              <div className="grid grid-cols-2 gap-3">
                <ParamField label="Boolean Operation">
                  <NativeSelect
                    value={draft.overlayOp}
                    onChange={(e) =>
                      patch({
                        overlayOp: e.target.value as
                          | "intersection"
                          | "difference"
                          | "symmetric_difference"
                          | "clip",
                      })
                    }
                  >
                    <option value="intersection">Intersection (A ∩ B)</option>
                    <option value="difference">Difference (A − B)</option>
                    <option value="symmetric_difference">Symmetric Diff (A △ B)</option>
                    <option value="clip">Clip (A inside B)</option>
                  </NativeSelect>
                </ParamField>
                <ParamField label="Boundary Dataset (B)">
                  <NativeSelect
                    value={draft.overlayBoundaryId}
                    onChange={(e) => patch({ overlayBoundaryId: e.target.value })}
                  >
                    <option value="">Select polygon layer...</option>
                    {polygonDatasets.map((d) => (
                      <option key={d.id} value={d.id}>
                        {d.name}
                      </option>
                    ))}
                  </NativeSelect>
                </ParamField>
              </div>
            )}

            {activeTool.key === "dissolve" && (
              <ParamField label="Group By Field (Optional)">
                <NativeSelect
                  value={draft.groupField}
                  onChange={(e) => patch({ groupField: e.target.value })}
                >
                  <option value="">Merge all polygons</option>
                  {allFields.map((f) => (
                    <option key={f} value={f}>
                      {f}
                    </option>
                  ))}
                </NativeSelect>
              </ParamField>
            )}

            {activeTool.key === "spatial_join" && (
              <ParamField label="Polygon Target Dataset">
                <NativeSelect
                  value={draft.joinTargetId}
                  onChange={(e) => patch({ joinTargetId: e.target.value })}
                >
                  <option value="">Select target layer...</option>
                  {polygonDatasets.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.name}
                    </option>
                  ))}
                </NativeSelect>
              </ParamField>
            )}

            {activeTool.key === "topology_check" && (
              <>
                <ParamField label="Topology Rule">
                  <NativeSelect
                    value={draft.topologyRule}
                    onChange={(e) =>
                      patch({
                        topologyRule: e.target.value as
                          | "must_not_overlap"
                          | "must_not_have_dangles"
                          | "must_be_covered_by",
                      })
                    }
                    aria-label="Topology rule"
                  >
                    <option value="must_not_overlap">Must Not Overlap (Polygons)</option>
                    <option value="must_not_have_dangles">Must Not Have Dangles (Lines)</option>
                    <option value="must_be_covered_by">Must Be Covered By (Polygons)</option>
                  </NativeSelect>
                </ParamField>
                {draft.topologyRule === "must_be_covered_by" && (
                  <ParamField label="Covering Polygon Layer">
                    <NativeSelect
                      value={draft.topologyCoverId}
                      onChange={(e) => patch({ topologyCoverId: e.target.value })}
                    >
                      <option value="">Select covering layer...</option>
                      {polygonDatasets.map((d) => (
                        <option key={d.id} value={d.id}>
                          {d.name}
                        </option>
                      ))}
                    </NativeSelect>
                  </ParamField>
                )}
              </>
            )}

            {activeTool.key === "join_csv" && (
              <>
                <div className="grid grid-cols-2 gap-3">
                  <ParamField label="Layer Key Field">
                    <NativeSelect
                      value={draft.keyField}
                      onChange={(e) => patch({ keyField: e.target.value })}
                    >
                      <option value="">Select key field...</option>
                      {allFields.map((f) => (
                        <option key={f} value={f}>
                          {f}
                        </option>
                      ))}
                    </NativeSelect>
                  </ParamField>
                  <ParamField label="CSV Key Column">
                    <Input
                      value={draft.csvKey}
                      onChange={(e) => patch({ csvKey: e.target.value })}
                      placeholder="Matches layer key if blank"
                    />
                  </ParamField>
                </div>
                <ParamField label="CSV Table">
                  <Textarea
                    rows={5}
                    value={draft.csvText}
                    onChange={(e) => patch({ csvText: e.target.value })}
                    className="font-mono text-[0.6875rem]"
                    placeholder={"id,metric\nD01,420"}
                  />
                </ParamField>
              </>
            )}

            {(activeTool.key === "morans_i" ||
              activeTool.key === "getis_ord" ||
              activeTool.key === "ols_regression" ||
              activeTool.key === "idw" ||
              activeTool.key === "kriging") && (
              <>
                <ParamField
                  label={activeTool.key === "ols_regression" ? "Dependent Variable" : "Numeric Field"}
                >
                  <NativeSelect
                    value={draft.statField}
                    onChange={(e) => patch({ statField: e.target.value })}
                  >
                    <option value="">Select numeric field...</option>
                    {numericFields.map((f) => (
                      <option key={f} value={f}>
                        {f}
                      </option>
                    ))}
                  </NativeSelect>
                </ParamField>

                {activeTool.key === "ols_regression" && (
                  <ParamField
                    label="Explanatory Fields"
                    tip="Comma-separated numeric fields (up to 6)."
                  >
                    <Input
                      value={draft.explanatoryCsv}
                      onChange={(e) => patch({ explanatoryCsv: e.target.value })}
                      placeholder="density, income"
                    />
                  </ParamField>
                )}

                {activeTool.key === "getis_ord" && (
                  <ParamField
                    label="Distance Band (Optional)"
                    unit="m"
                    tip="Leave empty for adaptive 3× nearest-neighbor band."
                  >
                    <Input
                      type="number"
                      min={1}
                      value={draft.bandMeters}
                      onChange={(e) => patch({ bandMeters: e.target.value })}
                      placeholder="Adaptive"
                      className="font-mono"
                    />
                  </ParamField>
                )}

                {(activeTool.key === "idw" || activeTool.key === "kriging") && (
                  <div className="grid grid-cols-2 gap-3">
                    <ParamField label="Grid Cell Size" unit="km">
                      <Input
                        type="number"
                        min={0.1}
                        step={1}
                        value={draft.statCellSizeKm}
                        onChange={(e) => patch({ statCellSizeKm: Number(e.target.value) || 20 })}
                        className="font-mono"
                      />
                    </ParamField>
                    <ParamField label="Max Neighbors">
                      <Input
                        type="number"
                        min={1}
                        max={64}
                        value={draft.statMaxNeighbors}
                        onChange={(e) => patch({ statMaxNeighbors: Number(e.target.value) || 12 })}
                        className="font-mono"
                      />
                    </ParamField>
                  </div>
                )}

                {activeTool.key === "idw" && (
                  <ParamField label="Distance Power" tip="Exponent controlling decay weight with distance.">
                    <Input
                      type="number"
                      min={0.5}
                      step={0.5}
                      value={draft.idwPower}
                      onChange={(e) => patch({ idwPower: Number(e.target.value) || 2 })}
                      className="w-28 font-mono"
                    />
                  </ParamField>
                )}

                {activeTool.key === "kriging" && (
                  <ParamField label="Semivariogram Model">
                    <NativeSelect
                      value={draft.variogramModel}
                      onChange={(e) =>
                        patch({
                          variogramModel: e.target.value as "spherical" | "exponential" | "gaussian",
                        })
                      }
                    >
                      <option value="spherical">Spherical</option>
                      <option value="exponential">Exponential</option>
                      <option value="gaussian">Gaussian</option>
                    </NativeSelect>
                  </ParamField>
                )}
              </>
            )}

            {(activeTool.key === "shortest_path" || activeTool.key === "service_area") && (
              <>
                <div className="grid grid-cols-2 gap-3">
                  <ParamField label="Start Longitude" unit="°">
                    <Input
                      type="number"
                      step={0.0001}
                      value={draft.startLng}
                      onChange={(e) => patch({ startLng: Number(e.target.value) })}
                      className="font-mono"
                    />
                  </ParamField>
                  <ParamField label="Start Latitude" unit="°">
                    <Input
                      type="number"
                      step={0.0001}
                      value={draft.startLat}
                      onChange={(e) => patch({ startLat: Number(e.target.value) })}
                      className="font-mono"
                    />
                  </ParamField>
                </div>
                {activeTool.key === "shortest_path" ? (
                  <>
                    <div className="grid grid-cols-2 gap-3">
                      <ParamField label="End Longitude" unit="°">
                        <Input
                          type="number"
                          step={0.0001}
                          value={draft.endLng}
                          onChange={(e) => patch({ endLng: Number(e.target.value) })}
                          className="font-mono"
                        />
                      </ParamField>
                      <ParamField label="End Latitude" unit="°">
                        <Input
                          type="number"
                          step={0.0001}
                          value={draft.endLat}
                          onChange={(e) => patch({ endLat: Number(e.target.value) })}
                          className="font-mono"
                        />
                      </ParamField>
                    </div>
                    <ParamField label="Routing Algorithm">
                      <NativeSelect
                        value={draft.algorithm}
                        onChange={(e) => patch({ algorithm: e.target.value as "dijkstra" | "astar" })}
                      >
                        <option value="dijkstra">Dijkstra</option>
                        <option value="astar">A* (Geodesic Heuristic)</option>
                      </NativeSelect>
                    </ParamField>
                  </>
                ) : (
                  <ParamField label="Max Network Distance" unit="m">
                    <Input
                      type="number"
                      min={100}
                      step={100}
                      value={draft.maxDistanceM}
                      onChange={(e) => patch({ maxDistanceM: Number(e.target.value) || 5000 })}
                      className="font-mono"
                    />
                  </ParamField>
                )}
              </>
            )}

            {activeTool.key === "od_matrix" && (
              <div className="grid grid-cols-2 gap-3">
                <ParamField label="Origins Layer">
                  <NativeSelect
                    value={draft.odOriginsId}
                    onChange={(e) => patch({ odOriginsId: e.target.value })}
                  >
                    <option value="">Select origins...</option>
                    {datasets.map((d) => (
                      <option key={d.id} value={d.id}>
                        {d.name}
                      </option>
                    ))}
                  </NativeSelect>
                </ParamField>
                <ParamField label="Destinations Layer">
                  <NativeSelect
                    value={draft.odDestinationsId}
                    onChange={(e) => patch({ odDestinationsId: e.target.value })}
                  >
                    <option value="">Select destinations...</option>
                    {datasets.map((d) => (
                      <option key={d.id} value={d.id}>
                        {d.name}
                      </option>
                    ))}
                  </NativeSelect>
                </ParamField>
              </div>
            )}

            {activeTool.key === "hillshade" && (
              <div className="grid grid-cols-2 gap-3">
                <ParamField label="Light Azimuth" unit="°">
                  <Input
                    type="number"
                    min={0}
                    max={360}
                    value={draft.azimuth}
                    onChange={(e) => patch({ azimuth: Number(e.target.value) })}
                    className="font-mono"
                  />
                </ParamField>
                <ParamField label="Light Altitude" unit="°">
                  <Input
                    type="number"
                    min={0}
                    max={90}
                    value={draft.altitude}
                    onChange={(e) => patch({ altitude: Number(e.target.value) })}
                    className="font-mono"
                  />
                </ParamField>
              </div>
            )}

            {activeTool.key === "raster_calculator" && (
              <>
                <ParamField label="Algebra Expression" tip="Use a (first raster) and optional b (second raster).">
                  <Input
                    value={draft.expression}
                    onChange={(e) => patch({ expression: e.target.value })}
                    className="font-mono"
                    placeholder="a * 2 + 1"
                  />
                </ParamField>
                <ParamField label="Second Raster (b, optional)">
                  <NativeSelect
                    value={draft.secondRasterId}
                    onChange={(e) => patch({ secondRasterId: e.target.value })}
                  >
                    <option value="">None</option>
                    {rasters.map((r) => (
                      <option key={r.id} value={r.id}>
                        {r.name}
                      </option>
                    ))}
                  </NativeSelect>
                </ParamField>
              </>
            )}

            {activeTool.key === "zonal_stats" && (
              <ParamField label="Polygon Zones Layer">
                <NativeSelect
                  value={draft.zonalZonesId}
                  onChange={(e) => patch({ zonalZonesId: e.target.value })}
                >
                  <option value="">Select zones...</option>
                  {polygonDatasets.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.name}
                    </option>
                  ))}
                </NativeSelect>
              </ParamField>
            )}

            {activeTool.key === "viewshed" && (
              <div className="grid grid-cols-3 gap-2.5">
                <ParamField label="Observer Lng" unit="°">
                  <Input
                    type="number"
                    step={0.0001}
                    value={draft.observerLng}
                    onChange={(e) => patch({ observerLng: Number(e.target.value) })}
                    className="font-mono"
                  />
                </ParamField>
                <ParamField label="Observer Lat" unit="°">
                  <Input
                    type="number"
                    step={0.0001}
                    value={draft.observerLat}
                    onChange={(e) => patch({ observerLat: Number(e.target.value) })}
                    className="font-mono"
                  />
                </ParamField>
                <ParamField label="Height" unit="m">
                  <Input
                    type="number"
                    min={0}
                    value={draft.observerHeight}
                    onChange={(e) => patch({ observerHeight: Number(e.target.value) })}
                    className="font-mono"
                  />
                </ParamField>
              </div>
            )}

            {activeTool.key === "contours" && (
              <ParamField label="Contour Interval" unit="m" tip="Vertical elevation step between isolines.">
                <Input
                  type="number"
                  min={1}
                  value={draft.contourInterval}
                  onChange={(e) => patch({ contourInterval: Math.max(1, Number(e.target.value) || 100) })}
                  className="w-36 font-mono"
                />
              </ParamField>
            )}

            {activeTool.key === "elevation_profile" && (
              <div className="grid grid-cols-2 gap-3">
                <ParamField label="Start Lng / Lat" unit="°">
                  {(id) => (
                    <div className="grid grid-cols-2 gap-1.5">
                      <Input
                        id={id}
                        type="number"
                        step={0.001}
                        aria-label="Start longitude"
                        value={draft.profileStartLng}
                        onChange={(e) => patch({ profileStartLng: Number(e.target.value) })}
                        className="font-mono"
                      />
                      <Input
                        type="number"
                        step={0.001}
                        aria-label="Start latitude"
                        value={draft.profileStartLat}
                        onChange={(e) => patch({ profileStartLat: Number(e.target.value) })}
                        className="font-mono"
                      />
                    </div>
                  )}
                </ParamField>
                <ParamField label="End Lng / Lat" unit="°">
                  {(id) => (
                    <div className="grid grid-cols-2 gap-1.5">
                      <Input
                        id={id}
                        type="number"
                        step={0.001}
                        aria-label="End longitude"
                        value={draft.profileEndLng}
                        onChange={(e) => patch({ profileEndLng: Number(e.target.value) })}
                        className="font-mono"
                      />
                      <Input
                        type="number"
                        step={0.001}
                        aria-label="End latitude"
                        value={draft.profileEndLat}
                        onChange={(e) => patch({ profileEndLat: Number(e.target.value) })}
                        className="font-mono"
                      />
                    </div>
                  )}
                </ParamField>
              </div>
            )}

            {activeTool.key === "reproject" && (
              <>
                <div className="grid grid-cols-2 gap-3">
                  <ParamField label="Source CRS" unit="EPSG">
                    <NativeSelect
                      value={draft.sourceEpsg}
                      onChange={(e) => patch({ sourceEpsg: Number(e.target.value) })}
                    >
                      <option value={4326}>EPSG:4326 (WGS 84)</option>
                      <option value={3857}>EPSG:3857 (Web Mercator)</option>
                      <option value={4269}>EPSG:4269 (NAD83)</option>
                      <option value={32632}>EPSG:32632 (UTM 32N)</option>
                      <option value={32633}>EPSG:32633 (UTM 33N)</option>
                    </NativeSelect>
                  </ParamField>
                  <ParamField label="Target CRS" unit="EPSG">
                    <NativeSelect
                      value={draft.targetEpsg}
                      onChange={(e) => patch({ targetEpsg: Number(e.target.value) })}
                    >
                      <option value={3857}>EPSG:3857 (Web Mercator)</option>
                      <option value={4326}>EPSG:4326 (WGS 84)</option>
                      <option value={4269}>EPSG:4269 (NAD83)</option>
                      <option value={32632}>EPSG:32632 (UTM 32N)</option>
                      <option value={32633}>EPSG:32633 (UTM 33N)</option>
                    </NativeSelect>
                  </ParamField>
                </div>
                <ParamField label="Output Layer Name (Optional)">
                  <Input
                    value={draft.reprojectName}
                    onChange={(e) => patch({ reprojectName: e.target.value })}
                    placeholder="Auto-named with EPSG suffix"
                  />
                </ParamField>
              </>
            )}

            {activeTool.key === "radius_search" && (
              <>
                <div className="grid grid-cols-3 gap-2.5">
                  <ParamField label="Mode">
                    <NativeSelect
                      value={draft.searchMode}
                      onChange={(e) => patch({ searchMode: e.target.value as "radius" | "nearest" })}
                    >
                      <option value="radius">Within Radius</option>
                      <option value="nearest">k-Nearest</option>
                    </NativeSelect>
                  </ParamField>
                  <ParamField label="Center Lng" unit="°">
                    <Input
                      type="number"
                      step={0.01}
                      value={draft.searchLng}
                      onChange={(e) => patch({ searchLng: Number(e.target.value) })}
                      className="font-mono"
                    />
                  </ParamField>
                  <ParamField label="Center Lat" unit="°">
                    <Input
                      type="number"
                      step={0.01}
                      value={draft.searchLat}
                      onChange={(e) => patch({ searchLat: Number(e.target.value) })}
                      className="font-mono"
                    />
                  </ParamField>
                </div>
                {draft.searchMode === "radius" ? (
                  <ParamField label="Search Radius" unit="m">
                    <Input
                      type="number"
                      min={1}
                      value={draft.searchRadiusM}
                      onChange={(e) => patch({ searchRadiusM: Number(e.target.value) || 50000 })}
                      className="w-40 font-mono"
                    />
                  </ParamField>
                ) : (
                  <ParamField label="k Neighbors">
                    <Input
                      type="number"
                      min={1}
                      max={100}
                      value={draft.searchK}
                      onChange={(e) => patch({ searchK: Number(e.target.value) || 5 })}
                      className="w-28 font-mono"
                    />
                  </ParamField>
                )}
              </>
            )}

            {runError && (
              <div
                role="alert"
                className="flex items-center gap-2 rounded-md border border-destructive/40 bg-destructive-bg px-3 py-2 font-mono text-[0.6875rem] text-destructive"
              >
                <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                <span>{runError}</span>
              </div>
            )}

            <div className="mt-auto pt-4">
              <Button
                size="lg"
                className="w-full"
                disabled={!canRun}
                onClick={() => void execute()}
              >
                {running ? (
                  <>
                    <Loader2 className="h-4 w-4 animate-spin" />
                    Running...
                  </>
                ) : (
                  <>
                    <Play className="h-4 w-4" />
                    Run {activeTool.name}
                  </>
                )}
              </Button>
              {disabledReason && (
                <p className="mt-1.5 text-center text-xs text-muted-foreground" role="status">
                  {disabledReason}
                </p>
              )}
            </div>
          </div>
        </div>

        {/* Right: Telemetry & History (side rail >= 1200px, tabbed pane below 1200px) */}
        <TelemetryPanel
          className={
            mobilePane === "telemetry"
              ? "flex w-full min-[1200px]:w-[320px] min-[1200px]:border-l"
              : "hidden min-[1200px]:flex min-[1200px]:w-[320px] min-[1200px]:border-l"
          }
          output={currentOutput}
          recentRuns={recentRuns}
          maxPreviewRows={settings.max_preview_rows}
          animationsOff={prefersReducedMotion(settings.animations)}
          onAddToMap={async () => {
            if (activeTab) await addTabResultToMap(activeTab.id);
          }}
          onClearHistory={clearCalculationHistory}
        />
      </div>
    </section>
  );
}

function ParamField({
  label,
  unit,
  tip,
  children,
}: {
  label: string;
  unit?: string;
  tip?: string;
  children: React.ReactNode | ((id: string) => React.ReactNode);
}) {
  const id = React.useId();
  const control =
    typeof children === "function"
      ? children(id)
      : React.isValidElement<{ id?: string }>(children)
        ? React.cloneElement(children, { id: children.props.id ?? id })
        : children;

  return (
    <div className="space-y-1.5">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-1.5">
          <label htmlFor={id} className="text-xs font-medium text-foreground">
            {label}
          </label>
          {tip && <HelpTip text={tip} />}
        </div>
        {unit && (
          <span className="rounded bg-surface-raised px-1.5 py-0.5 font-mono text-[0.6875rem] text-muted-foreground">
            {unit}
          </span>
        )}
      </div>
      {control}
    </div>
  );
}
