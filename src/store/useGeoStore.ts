import { create } from "zustand";
import { toast } from "sonner";
import { api } from "@/api/client";
import {
  DEFAULT_SETTINGS,
  type AppSettings,
  type AppView,
  type BasemapKey,
  type CalculationRun,
  type CalculationTab,
  type ClassificationMethod,
  type ColorRamp,
  type CoordFormat,
  type DatabaseStats,
  type DatasetDetail,
  type DatasetSummary,
  type ElevationProfileResult,
  type Layer,
  type MapBookmark,
  type RasterSummary,
  type SamplePreset,
  type SpatialAnalysisResult,
  type SystemInfo,
} from "@/api/types";
import { createDefaultToolDraft, type ToolDraft } from "@/lib/toolCatalog";
import { normalizeFontScale, resolveEffectiveTheme } from "@/lib/utils";

export interface TabRunOutput {
  result: SpatialAnalysisResult;
  inputLabel: string;
  addedToMap: boolean;
  profile?: ElevationProfileResult | null;
}

export interface ZoomTarget {
  type: "layer" | "point" | "bbox" | "fitAll";
  layerId?: string;
  lat?: number;
  lng?: number;
  zoom?: number;
  bbox?: number[];
  nonce: number;
}

interface GeoStoreState {
  // Initialization & errors
  initialized: boolean;
  loading: boolean;
  error: string | null;

  // Navigation & UI shell
  activeView: AppView;
  viewportMode: "2d" | "3d";
  currentBasemap: BasemapKey;
  tableOpen: boolean;
  importModalOpen: boolean;
  commandPaletteOpen: boolean;
  compareMode: boolean;

  // Core data from Rust SQLite
  datasets: DatasetSummary[];
  datasetCache: Record<string, DatasetDetail>;
  datasetVersions: Record<string, number>;
  layers: Layer[];
  rasters: RasterSummary[];
  bookmarks: MapBookmark[];
  tabs: CalculationTab[];
  recentRuns: CalculationRun[];
  stats: DatabaseStats | null;
  settings: AppSettings;
  systemInfo: SystemInfo | null;

  // Selection & map coordination
  activeLayerId: string | null;
  activeFeatureIndex: number | null;
  activeTabId: string | null;
  pendingAutoFocusLayerId: string | null;
  zoomTarget: ZoomTarget | null;

  // Per-tab isolated calculation state (fixes v3 ghost multi-tab bug)
  tabDrafts: Record<string, ToolDraft>;
  tabResults: Record<string, TabRunOutput>;

  // Actions
  initialize: () => Promise<void>;
  refreshCore: () => Promise<void>;
  refreshStats: () => Promise<void>;
  dismissError: () => void;

  setActiveView: (view: AppView) => void;
  setViewportMode: (mode: "2d" | "3d") => void;
  setCurrentBasemap: (basemap: BasemapKey) => void;
  setTableOpen: (open: boolean) => void;
  setImportModalOpen: (open: boolean) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  setCompareMode: (open: boolean) => void;

  // Dataset / Layer ops
  resolveDataset: (datasetId: string, force?: boolean) => Promise<DatasetDetail | null>;
  selectLayer: (layerId: string | null) => Promise<void>;
  setActiveFeature: (index: number | null) => void;
  consumeAutoFocus: () => string | null;
  requestZoom: (target: Omit<ZoomTarget, "nonce">) => void;

  importDataset: (name: string | null, payload: string, sourceFormat: string) => Promise<void>;
  importRaster: (name: string | null, tiffBase64: string) => Promise<RasterSummary>;
  loadSampleDataset: (preset: SamplePreset) => Promise<void>;
  toggleLayerVisibility: (layerId: string) => Promise<void>;
  updateLayer: (layer: Layer, persist?: boolean) => Promise<void>;
  reorderLayers: (layerIds: string[]) => Promise<void>;
  deleteLayer: (layerId: string) => Promise<void>;
  deleteRaster: (rasterId: string) => Promise<void>;
  classifyLayer: (
    layerId: string,
    field: string,
    method: ClassificationMethod,
    numClasses: number,
    ramp: ColorRamp,
  ) => Promise<void>;
  clearClassification: (layerId: string) => Promise<void>;
  invalidateDatasetCache: (datasetId: string) => void;

  // Bookmarks
  addBookmark: (name: string, lat: number, lng: number, zoom: number) => Promise<void>;
  deleteBookmark: (id: string) => Promise<void>;

  // Calculation tabs
  createTab: () => Promise<void>;
  switchTab: (tabId: string) => void;
  closeTab: (tabId: string) => Promise<void>;
  setTabTool: (tabId: string, toolKey: string) => Promise<void>;
  updateTabDraft: (tabId: string, patch: Partial<ToolDraft>) => void;
  setTabOutput: (tabId: string, output: TabRunOutput) => void;
  addTabResultToMap: (tabId: string) => Promise<Layer | null>;
  clearCalculationHistory: () => Promise<void>;

  // Settings
  updateSettings: (patch: Partial<AppSettings>) => Promise<void>;
  resetSettings: () => Promise<void>;
  toggleThemeQuick: () => Promise<void>;
  vacuumDatabase: () => Promise<void>;
}

export function applySettingsToDom(settings: AppSettings): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  const resolvedTheme = resolveEffectiveTheme(settings.theme);

  root.setAttribute("data-theme", resolvedTheme);
  root.classList.toggle("dark", resolvedTheme === "dark");
  root.setAttribute("data-accent", settings.accent);
  root.setAttribute("data-density", settings.density);
  root.setAttribute("data-animations", settings.animations);
  const scale = normalizeFontScale(settings.font_scale);
  root.style.fontSize = `${16 * scale}px`;

  try {
    localStorage.setItem("geoviz_theme_hint", resolvedTheme);
    if (typeof settings.single_key_shortcuts === "boolean") {
      localStorage.setItem(
        "geoviz_single_key_shortcuts",
        settings.single_key_shortcuts ? "1" : "0",
      );
    }
  } catch {
    // ignore storage errors
  }
}

function normalizeCoordFormat(raw: string | undefined): CoordFormat {
  const norm = (raw ?? "dd").toLowerCase();
  if (norm === "dms" || norm === "utm") return norm;
  return "dd";
}

export function mergeSettings(raw: Partial<AppSettings> | null | undefined): AppSettings {
  const merged = { ...DEFAULT_SETTINGS, ...(raw ?? {}) };
  return {
    ...merged,
    font_scale: normalizeFontScale(merged.font_scale),
    coord_format: normalizeCoordFormat(merged.coord_format),
  };
}

export const useGeoStore = create<GeoStoreState>((set, get) => ({
  initialized: false,
  loading: false,
  error: null,

  activeView: "map",
  viewportMode: "2d",
  currentBasemap: "dark",
  tableOpen: false,
  importModalOpen: false,
  commandPaletteOpen: false,
  compareMode: false,

  datasets: [],
  datasetCache: {},
  datasetVersions: {},
  layers: [],
  rasters: [],
  bookmarks: [],
  tabs: [],
  recentRuns: [],
  stats: null,
  settings: DEFAULT_SETTINGS,
  systemInfo: null,

  activeLayerId: null,
  activeFeatureIndex: null,
  activeTabId: null,
  pendingAutoFocusLayerId: null,
  zoomTarget: null,

  tabDrafts: {},
  tabResults: {},

  initialize: async () => {
    if (get().initialized) return;
    set({ loading: true, error: null });
    try {
      // Load persisted settings first (gracefully fall back to defaults)
      let settings = DEFAULT_SETTINGS;
      try {
        const fetched = await api.getSettings();
        settings = mergeSettings(fetched);
      } catch {
        settings = DEFAULT_SETTINGS;
      }

      // One-time migration from legacy v3 localStorage keys if present
      try {
        const legacyTheme = localStorage.getItem("geoviz_theme");
        const legacyBasemap = localStorage.getItem("geoviz_basemap") as BasemapKey | null;
        if (legacyTheme === "light" || legacyTheme === "dark") {
          settings = { ...settings, theme: legacyTheme };
          localStorage.removeItem("geoviz_theme");
        }
        if (
          legacyBasemap &&
          ["offline", "dark", "light", "osm", "satellite", "topo"].includes(legacyBasemap)
        ) {
          settings = { ...settings, default_basemap: legacyBasemap };
          localStorage.removeItem("geoviz_basemap");
        }
        const savedShortcuts = localStorage.getItem("geoviz_single_key_shortcuts");
        if (savedShortcuts === "0" || savedShortcuts === "1") {
          settings = { ...settings, single_key_shortcuts: savedShortcuts === "1" };
        }
      } catch {
        // ignore storage errors
      }

      applySettingsToDom(settings);
      set({ settings, currentBasemap: settings.default_basemap });

      await get().refreshCore();
      set({ initialized: true, loading: false });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({ error: `Startup failed: ${msg}`, initialized: true, loading: false });
    }
  },

  refreshCore: async () => {
    const [layers, datasets, tabs, bookmarks, recentRuns, rasters, stats, systemInfo] =
      await Promise.all([
        api.listLayers().catch(() => [] as Layer[]),
        api.listDatasets().catch(() => [] as DatasetSummary[]),
        api.listCalculationTabs().catch(() => [] as CalculationTab[]),
        api.listBookmarks().catch(() => [] as MapBookmark[]),
        api.listCalculationHistory(25).catch(() => [] as CalculationRun[]),
        api.listRasters().catch(() => [] as RasterSummary[]),
        api.getDatabaseStats().catch(() => null),
        api.getSystemInfo().catch(() => null),
      ]);

    const sortedLayers = [...layers].sort((a, b) => a.z_index - b.z_index);

    let ensuredTabs = tabs;
    if (ensuredTabs.length === 0) {
      const defaultTab: CalculationTab = {
        id: crypto.randomUUID(),
        title: "Workspace 1",
        active_tool: "buffer",
        created_at: new Date().toISOString(),
        updated_at: new Date().toISOString(),
      };
      try {
        await api.saveCalculationTab(defaultTab);
      } catch {
        // non-fatal
      }
      ensuredTabs = [defaultTab];
    }

    const prevActiveLayer = get().activeLayerId;
    const nextActiveLayer =
      prevActiveLayer && sortedLayers.some((l) => l.id === prevActiveLayer)
        ? prevActiveLayer
        : sortedLayers[sortedLayers.length - 1]?.id ?? null;

    const prevActiveTab = get().activeTabId;
    const nextActiveTab =
      prevActiveTab && ensuredTabs.some((t) => t.id === prevActiveTab)
        ? prevActiveTab
        : ensuredTabs[0].id;

    const existingDrafts = { ...get().tabDrafts };
    const defaultDs = sortedLayers.find((l) => l.id === nextActiveLayer)?.dataset_id ?? datasets[0]?.id ?? "";
    const defaultSteps = get().settings.default_buffer_steps;
    for (const tab of ensuredTabs) {
      if (!existingDrafts[tab.id]) {
        existingDrafts[tab.id] = createDefaultToolDraft(defaultDs, defaultSteps);
      }
    }

    set({
      layers: sortedLayers,
      datasets,
      tabs: ensuredTabs,
      bookmarks,
      recentRuns,
      rasters,
      stats,
      systemInfo,
      activeLayerId: nextActiveLayer,
      activeTabId: nextActiveTab,
      tabDrafts: existingDrafts,
    });

    if (nextActiveLayer) {
      const active = sortedLayers.find((l) => l.id === nextActiveLayer);
      if (active) {
        void get().resolveDataset(active.dataset_id);
      }
    }
  },

  refreshStats: async () => {
    try {
      const stats = await api.getDatabaseStats();
      set({ stats });
    } catch {
      // non-critical
    }
  },

  dismissError: () => set({ error: null }),
  setActiveView: (activeView) => set({ activeView }),
  setViewportMode: (viewportMode) => set({ viewportMode }),
  setCurrentBasemap: (currentBasemap) => set({ currentBasemap }),
  setTableOpen: (tableOpen) => set({ tableOpen }),
  setImportModalOpen: (importModalOpen) => set({ importModalOpen }),
  setCommandPaletteOpen: (commandPaletteOpen) => set({ commandPaletteOpen }),
  setCompareMode: (compareMode) => set({ compareMode }),

  resolveDataset: async (datasetId, force = false) => {
    const cached = get().datasetCache[datasetId];
    if (cached && !force) return cached;
    try {
      const detail = await api.getDataset(datasetId);
      if (detail) {
        set((s) => ({ datasetCache: { ...s.datasetCache, [datasetId]: detail } }));
      }
      return detail;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({ error: msg });
      return null;
    }
  },

  invalidateDatasetCache: (datasetId) => {
    set((s) => {
      const next = { ...s.datasetCache };
      delete next[datasetId];
      return {
        datasetCache: next,
        datasetVersions: {
          ...s.datasetVersions,
          [datasetId]: (s.datasetVersions[datasetId] ?? 0) + 1,
        },
      };
    });
  },

  selectLayer: async (layerId) => {
    set({ activeLayerId: layerId, activeFeatureIndex: null });
    if (layerId) {
      const layer = get().layers.find((l) => l.id === layerId);
      if (layer) await get().resolveDataset(layer.dataset_id);
    }
  },

  setActiveFeature: (activeFeatureIndex) => set({ activeFeatureIndex }),

  consumeAutoFocus: () => {
    const pending = get().pendingAutoFocusLayerId;
    if (pending) set({ pendingAutoFocusLayerId: null });
    return pending;
  },

  requestZoom: (target) => set({ zoomTarget: { ...target, nonce: Date.now() + Math.random() } }),

  importDataset: async (name, payload, sourceFormat) => {
    const outcome = await api.importDataset(name, payload, sourceFormat);
    const { dataset, layer } = outcome;
    const summary: DatasetSummary = {
      id: dataset.id,
      name: dataset.name,
      format: dataset.format,
      feature_count: dataset.feature_count,
      geom_types: dataset.geom_types,
      bbox: dataset.bbox,
      properties_schema: dataset.properties_schema,
      created_at: dataset.created_at,
      updated_at: dataset.updated_at,
    };

    set((s) => ({
      datasetCache: { ...s.datasetCache, [dataset.id]: dataset },
      datasets: [summary, ...s.datasets.filter((d) => d.id !== dataset.id)],
      layers: [...s.layers, layer].sort((a, b) => a.z_index - b.z_index),
      activeLayerId: layer.id,
      pendingAutoFocusLayerId: s.settings.auto_focus_small_imports ? layer.id : null,
      error: null,
    }));
    toast.success(`Imported "${layer.name}" (${dataset.feature_count.toLocaleString()} features)`);
    void get().refreshStats();
  },

  importRaster: async (name, tiffBase64) => {
    const raster = await api.importRaster(name, tiffBase64);
    set((s) => ({
      rasters: [raster, ...s.rasters.filter((r) => r.id !== raster.id)],
      error: null,
    }));
    toast.success(`Imported raster "${raster.name}" (${raster.width}×${raster.height})`);
    void get().refreshStats();
    return raster;
  },

  loadSampleDataset: async (preset) => {
    const outcome = await api.createSampleDataset(preset);
    if (outcome.dataset && outcome.layer) {
      const { dataset, layer } = outcome;
      const summary: DatasetSummary = {
        id: dataset.id,
        name: dataset.name,
        format: dataset.format,
        feature_count: dataset.feature_count,
        geom_types: dataset.geom_types,
        bbox: dataset.bbox,
        properties_schema: dataset.properties_schema,
        created_at: dataset.created_at,
        updated_at: dataset.updated_at,
      };
      set((s) => ({
        datasetCache: { ...s.datasetCache, [dataset.id]: dataset },
        datasets: [summary, ...s.datasets.filter((d) => d.id !== dataset.id)],
        layers: [...s.layers, layer].sort((a, b) => a.z_index - b.z_index),
        activeLayerId: layer.id,
        pendingAutoFocusLayerId: layer.id,
      }));
      toast.success(`Loaded sample "${layer.name}"`);
    }
    if (outcome.raster) {
      const raster = outcome.raster;
      set((s) => ({
        rasters: [raster, ...s.rasters.filter((r) => r.id !== raster.id)],
      }));
      toast.success(`Loaded sample DEM "${raster.name}" (${raster.width}×${raster.height})`);
    }
    void get().refreshStats();
  },

  toggleLayerVisibility: async (layerId) => {
    const layer = get().layers.find((l) => l.id === layerId);
    if (!layer) return;
    const updated: Layer = { ...layer, is_visible: !layer.is_visible };
    await get().updateLayer(updated, true);
  },

  updateLayer: async (updated, persist = true) => {
    set((s) => ({
      layers: s.layers.map((l) => (l.id === updated.id ? updated : l)),
    }));
    if (persist) {
      try {
        await api.saveLayer(updated);
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        toast.error(`Failed to save layer: ${msg}`);
      }
    }
  },

  reorderLayers: async (layerIds) => {
    try {
      const updated = await api.reorderLayers(layerIds);
      set({ layers: [...updated].sort((a, b) => a.z_index - b.z_index) });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error(`Reorder failed: ${msg}`);
    }
  },

  deleteLayer: async (layerId) => {
    const target = get().layers.find((l) => l.id === layerId);
    if (!target) return;
    const res = await api.deleteLayer(layerId);
    const deletedDatasetId =
      typeof res === "object" && res !== null ? res.deleted_dataset_id : null;

    set((s) => {
      const layers = s.layers.filter((l) => l.id !== layerId);
      const datasets = deletedDatasetId
        ? s.datasets.filter((d) => d.id !== deletedDatasetId)
        : s.datasets;
      const datasetCache = { ...s.datasetCache };
      if (deletedDatasetId) delete datasetCache[deletedDatasetId];
      const activeLayerId =
        s.activeLayerId === layerId ? layers[layers.length - 1]?.id ?? null : s.activeLayerId;
      return { layers, datasets, datasetCache, activeLayerId };
    });

    toast.success(`Removed layer "${target.name}"`);
    void get().refreshStats();
  },

  deleteRaster: async (rasterId) => {
    const target = get().rasters.find((r) => r.id === rasterId);
    await api.deleteRaster(rasterId);
    set((s) => ({ rasters: s.rasters.filter((r) => r.id !== rasterId) }));
    toast.success(`Deleted raster "${target?.name ?? rasterId}"`);
    void get().refreshStats();
  },

  classifyLayer: async (layerId, field, method, numClasses, ramp) => {
    const layer = get().layers.find((l) => l.id === layerId);
    if (!layer) return;
    const breaks = await api.computeClassBreaks(layer.dataset_id, field, method, numClasses, ramp);
    const updated: Layer = {
      ...layer,
      style: {
        ...layer.style,
        classification: { field, method, ramp, breaks },
      },
    };
    await get().updateLayer(updated, true);
    toast.success(`Applied ${breaks.length}-class ${method.replace("_", " ")} on "${field}"`);
  },

  clearClassification: async (layerId) => {
    const layer = get().layers.find((l) => l.id === layerId);
    if (!layer) return;
    const updated: Layer = {
      ...layer,
      style: { ...layer.style, classification: null },
    };
    await get().updateLayer(updated, true);
  },

  addBookmark: async (name, lat, lng, zoom) => {
    const bookmark: MapBookmark = {
      id: crypto.randomUUID(),
      name: name.trim(),
      center_lat: lat,
      center_lng: lng,
      zoom,
      created_at: new Date().toISOString(),
    };
    await api.saveBookmark(bookmark);
    set((s) => ({ bookmarks: [bookmark, ...s.bookmarks] }));
    toast.success(`Saved bookmark "${bookmark.name}"`);
  },

  deleteBookmark: async (id) => {
    await api.deleteBookmark(id);
    set((s) => ({ bookmarks: s.bookmarks.filter((b) => b.id !== id) }));
  },

  createTab: async () => {
    const count = get().tabs.length + 1;
    const now = new Date().toISOString();
    const tab: CalculationTab = {
      id: crypto.randomUUID(),
      title: `Workspace ${count}`,
      active_tool: "buffer",
      created_at: now,
      updated_at: now,
    };
    await api.saveCalculationTab(tab);
    const defaultDs =
      get().layers.find((l) => l.id === get().activeLayerId)?.dataset_id ??
      get().datasets[0]?.id ??
      "";
    set((s) => ({
      tabs: [...s.tabs, tab],
      activeTabId: tab.id,
      tabDrafts: {
        ...s.tabDrafts,
        [tab.id]: createDefaultToolDraft(defaultDs, s.settings.default_buffer_steps),
      },
    }));
  },

  switchTab: (tabId) => set({ activeTabId: tabId }),

  closeTab: async (tabId) => {
    await api.deleteCalculationTab(tabId);
    set((s) => {
      const tabs = s.tabs.filter((t) => t.id !== tabId);
      const tabDrafts = { ...s.tabDrafts };
      const tabResults = { ...s.tabResults };
      delete tabDrafts[tabId];
      delete tabResults[tabId];
      const activeTabId = s.activeTabId === tabId ? tabs[0]?.id ?? null : s.activeTabId;
      return { tabs, tabDrafts, tabResults, activeTabId };
    });
  },

  setTabTool: async (tabId, toolKey) => {
    const tab = get().tabs.find((t) => t.id === tabId);
    if (!tab || tab.active_tool === toolKey) return;
    const updated: CalculationTab = {
      ...tab,
      active_tool: toolKey,
      updated_at: new Date().toISOString(),
    };
    set((s) => ({
      tabs: s.tabs.map((t) => (t.id === tabId ? updated : t)),
    }));
    try {
      await api.saveCalculationTab(updated);
    } catch {
      // non-fatal
    }
  },

  updateTabDraft: (tabId, patch) => {
    set((s) => {
      const current =
        s.tabDrafts[tabId] ??
        createDefaultToolDraft(s.datasets[0]?.id ?? "", s.settings.default_buffer_steps);
      return {
        tabDrafts: {
          ...s.tabDrafts,
          [tabId]: { ...current, ...patch },
        },
      };
    });
  },

  setTabOutput: (tabId, output) => {
    set((s) => ({
      tabResults: {
        ...s.tabResults,
        [tabId]: output,
      },
    }));
    // Refresh persisted history & DB stats asynchronously
    void api
      .listCalculationHistory(25)
      .then((recentRuns) => set({ recentRuns }))
      .catch(() => {});
    void get().refreshStats();
  },

  addTabResultToMap: async (tabId) => {
    const entry = get().tabResults[tabId];
    if (!entry) return null;
    const layer = await api.addResultLayer(entry.result);
    const detail = await api.getDataset(layer.dataset_id).catch(() => null);
    set((s) => {
      const nextCache = detail
        ? { ...s.datasetCache, [detail.id]: detail }
        : s.datasetCache;
      const nextDatasets =
        detail && !s.datasets.some((d) => d.id === detail.id)
          ? [
              {
                id: detail.id,
                name: detail.name,
                format: detail.format,
                feature_count: detail.feature_count,
                geom_types: detail.geom_types,
                bbox: detail.bbox,
                properties_schema: detail.properties_schema,
                created_at: detail.created_at,
                updated_at: detail.updated_at,
              },
              ...s.datasets,
            ]
          : s.datasets;
      return {
        layers: [...s.layers, layer].sort((a, b) => a.z_index - b.z_index),
        datasetCache: nextCache,
        datasets: nextDatasets,
        activeLayerId: layer.id,
        pendingAutoFocusLayerId: layer.id,
        zoomTarget: { type: "layer", layerId: layer.id, nonce: Date.now() },
        activeView: "map",
        tabResults: {
          ...s.tabResults,
          [tabId]: { ...entry, addedToMap: true },
        },
      };
    });
    toast.success(`Added "${layer.name}" to Map Studio`);
    void get().refreshStats();
    return layer;
  },

  clearCalculationHistory: async () => {
    const count = await api.clearCalculationHistory();
    set({ recentRuns: [] });
    toast.success(`Cleared ${count} history entries`);
    void get().refreshStats();
  },

  updateSettings: async (patch) => {
    const merged: AppSettings = mergeSettings({ ...get().settings, ...patch });
    applySettingsToDom(merged);
    set({ settings: merged });
    if (patch.default_basemap) {
      set({ currentBasemap: patch.default_basemap });
    }
    try {
      const saved = await api.saveSettings(merged);
      const clean = mergeSettings({
        ...saved,
        single_key_shortcuts: saved.single_key_shortcuts ?? merged.single_key_shortcuts,
      });
      applySettingsToDom(clean);
      set({ settings: clean });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error(`Failed to persist settings: ${msg}`);
    }
  },

  resetSettings: async () => {
    const reset = mergeSettings(await api.resetSettings());
    applySettingsToDom(reset);
    set({ settings: reset, currentBasemap: reset.default_basemap });
    toast.success("Settings restored to defaults");
  },

  toggleThemeQuick: async () => {
    const isCurrentlyDark = resolveEffectiveTheme(get().settings.theme) === "dark";
    await get().updateSettings({ theme: isCurrentlyDark ? "light" : "dark" });
  },

  vacuumDatabase: async () => {
    const stats = await api.vacuumDatabase();
    set({ stats });
    toast.success("SQLite database compacted");
  },
}));
