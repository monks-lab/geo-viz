import * as React from "react";
import {
  ArrowDown,
  ArrowUp,
  Box,
  ChevronLeft,
  ChevronRight,
  Crosshair,
  Download,
  Eye,
  EyeOff,
  Layers,
  Mountain,
  Palette,
  Plus,
  Sparkles,
  Spline,
  Trash2,
  X,
} from "lucide-react";
import { toast } from "sonner";
import { api } from "@/api/client";
import type { ClassificationMethod, ColorRamp, Layer, SamplePreset } from "@/api/types";
import { SpotlightCard } from "@/components/aceternity/SpotlightCard";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, NativeSelect } from "@/components/ui/input";
import { Slider } from "@/components/ui/primitives";
import { BLEND_MODES, CLASSIFICATION_METHODS, COLOR_RAMPS } from "@/lib/colorRamps";
import { downloadTextFile, sanitizeFilename } from "@/lib/utils";
import { useGeoStore } from "@/store/useGeoStore";

interface ClassDraft {
  field: string;
  method: ClassificationMethod;
  numClasses: number;
  ramp: ColorRamp;
}

export function LayerSidebar() {
  const layers = useGeoStore((s) => s.layers);
  const datasets = useGeoStore((s) => s.datasets);
  const rasters = useGeoStore((s) => s.rasters);
  const activeLayerId = useGeoStore((s) => s.activeLayerId);
  const settings = useGeoStore((s) => s.settings);
  const selectLayer = useGeoStore((s) => s.selectLayer);
  const toggleLayerVisibility = useGeoStore((s) => s.toggleLayerVisibility);
  const updateLayer = useGeoStore((s) => s.updateLayer);
  const reorderLayers = useGeoStore((s) => s.reorderLayers);
  const deleteLayer = useGeoStore((s) => s.deleteLayer);
  const deleteRaster = useGeoStore((s) => s.deleteRaster);
  const classifyLayer = useGeoStore((s) => s.classifyLayer);
  const clearClassification = useGeoStore((s) => s.clearClassification);
  const requestZoom = useGeoStore((s) => s.requestZoom);
  const setImportModalOpen = useGeoStore((s) => s.setImportModalOpen);
  const loadSampleDataset = useGeoStore((s) => s.loadSampleDataset);
  const setViewportMode = useGeoStore((s) => s.setViewportMode);
  const setActiveView = useGeoStore((s) => s.setActiveView);
  const activeTabId = useGeoStore((s) => s.activeTabId);
  const setTabTool = useGeoStore((s) => s.setTabTool);
  const updateTabDraft = useGeoStore((s) => s.updateTabDraft);

  const [collapsed, setCollapsed] = React.useState(
    () => typeof window !== "undefined" && window.innerWidth < 1100,
  );
  const [expandedId, setExpandedId] = React.useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = React.useState<string | null>(null);
  const [confirmDeleteRasterId, setConfirmDeleteRasterId] = React.useState<string | null>(null);
  const [classDrafts, setClassDrafts] = React.useState<Record<string, ClassDraft>>({});
  const [classifyingId, setClassifyingId] = React.useState<string | null>(null);
  const [loadingSample, setLoadingSample] = React.useState<SamplePreset | null>(null);

  // Auto-collapse below 1100px viewport width
  React.useEffect(() => {
    if (typeof window === "undefined" || !window.matchMedia) return;
    const mq = window.matchMedia("(max-width: 1099px)");
    const onChange = (e: MediaQueryListEvent) => setCollapsed(e.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  // Auto-reset destructive confirmations after 5s
  React.useEffect(() => {
    if (!confirmDeleteId) return;
    const t = setTimeout(() => setConfirmDeleteId(null), 5000);
    return () => clearTimeout(t);
  }, [confirmDeleteId]);

  React.useEffect(() => {
    if (!confirmDeleteRasterId) return;
    const t = setTimeout(() => setConfirmDeleteRasterId(null), 5000);
    return () => clearTimeout(t);
  }, [confirmDeleteRasterId]);

  // Display topmost z_index first in the TOC
  const displayLayers = React.useMemo(() => [...layers].reverse(), [layers]);

  const datasetMap = React.useMemo(
    () => Object.fromEntries(datasets.map((d) => [d.id, d])),
    [datasets],
  );

  const getDraft = (layerId: string): ClassDraft =>
    classDrafts[layerId] ?? {
      field: "",
      method: settings.default_classification_method,
      numClasses: 5,
      ramp: settings.default_color_ramp,
    };

  const patchDraft = (layerId: string, patch: Partial<ClassDraft>) => {
    setClassDrafts((prev) => ({
      ...prev,
      [layerId]: { ...getDraft(layerId), ...patch },
    }));
  };

  const handleMove = (layerId: string, direction: "up" | "down") => {
    // layers array is bottom-to-top z_index; "up" moves toward the end of layers
    const ids = layers.map((l) => l.id);
    const idx = ids.indexOf(layerId);
    if (idx < 0) return;
    const swapIdx = direction === "up" ? idx + 1 : idx - 1;
    if (swapIdx < 0 || swapIdx >= ids.length) return;
    const next = [...ids];
    [next[idx], next[swapIdx]] = [next[swapIdx], next[idx]];
    void reorderLayers(next);
  };

  const handleExportLayer = async (layer: Layer) => {
    try {
      const res = await api.exportDataset(layer.dataset_id, "geojson");
      downloadTextFile(`${sanitizeFilename(layer.name)}.geojson`, res.output, "application/geo+json");
      toast.success(`Exported "${layer.name}.geojson"`);
    } catch {
      const detail = await useGeoStore.getState().resolveDataset(layer.dataset_id);
      if (detail?.geojson) {
        downloadTextFile(`${sanitizeFilename(layer.name)}.geojson`, detail.geojson, "application/geo+json");
        toast.success(`Exported "${layer.name}.geojson"`);
      }
    }
  };

  const handleApplyClassification = async (layer: Layer) => {
    const draft = getDraft(layer.id);
    if (!draft.field) return;
    setClassifyingId(layer.id);
    try {
      await classifyLayer(layer.id, draft.field, draft.method, draft.numClasses, draft.ramp);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setClassifyingId(null);
    }
  };

  const handleQuickSample = async (preset: SamplePreset) => {
    setLoadingSample(preset);
    try {
      await loadSampleDataset(preset);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingSample(null);
    }
  };

  if (collapsed) {
    return (
      <aside className="flex w-11 shrink-0 flex-col items-center gap-2 border-r border-border bg-card py-2.5">
        <Button
          variant="ghost"
          size="icon-sm"
          onClick={() => setCollapsed(false)}
          title="Expand layers panel"
          aria-label="Expand layers panel"
        >
          <ChevronRight className="h-4 w-4" />
        </Button>
        <Badge variant="secondary">{layers.length}</Badge>
        <Button
          variant="secondary"
          size="icon-sm"
          onClick={() => setImportModalOpen(true)}
          title="Import dataset"
          aria-label="Import dataset"
        >
          <Plus className="h-3.5 w-3.5" />
        </Button>
      </aside>
    );
  }

  return (
    <aside
      aria-label="Layers and Rasters"
      className="flex w-[290px] shrink-0 flex-col border-r border-border bg-card overflow-hidden"
    >
      {/* Header */}
      <div className="flex h-10 shrink-0 items-center justify-between border-b border-border px-3">
        <div className="flex items-center gap-1.5">
          <Layers className="h-3.5 w-3.5 text-accent-text" />
          <span className="text-xs font-semibold text-foreground">Layers</span>
          <Badge variant="secondary">{layers.length}</Badge>
        </div>
        <div className="flex items-center gap-1">
          <Button
            variant="ghost"
            size="icon-xs"
            className="h-6 w-6"
            onClick={() => setImportModalOpen(true)}
            title="Add layer"
            aria-label="Add layer"
          >
            <Plus className="h-3.5 w-3.5" />
          </Button>
          <Button
            variant="ghost"
            size="icon-xs"
            className="h-6 w-6"
            onClick={() => setCollapsed(true)}
            title="Collapse sidebar"
            aria-label="Collapse sidebar"
          >
            <ChevronLeft className="h-3.5 w-3.5" />
          </Button>
        </div>
      </div>

      {/* Scrollable Layer Stack */}
      <div className="flex-1 overflow-y-auto p-2.5 space-y-2">
        {displayLayers.length === 0 ? (
          <SpotlightCard className="p-3.5">
            <div className="flex items-center gap-2 text-xs font-semibold text-foreground">
              <Sparkles className="h-3.5 w-3.5 text-accent-text" />
              <span>Quick Start</span>
            </div>
            <p className="mt-1 text-[0.6875rem] text-muted-foreground">
              Load an offline sample or import GeoJSON, Shapefile, KML, GPX, GPKG, or GeoTIFF.
            </p>
            <div className="mt-3 grid grid-cols-2 gap-1.5">
              {(
                [
                  ["world_cities", "World Cities"],
                  ["urban_districts", "Urban Districts"],
                  ["road_network", "Road Network"],
                  ["alpine_dem", "Alpine DEM"],
                ] as const
              ).map(([preset, label]) => (
                <Button
                  key={preset}
                  variant="secondary"
                  size="xs"
                  disabled={loadingSample !== null}
                  onClick={() => void handleQuickSample(preset)}
                  className="justify-start truncate"
                >
                  {loadingSample === preset ? "Loading..." : label}
                </Button>
              ))}
            </div>
            <Button
              variant="default"
              size="sm"
              className="mt-2.5 w-full"
              onClick={() => setImportModalOpen(true)}
            >
              <Plus className="h-3.5 w-3.5" />
              Import File
            </Button>
          </SpotlightCard>
        ) : (
          displayLayers.map((layer, displayIdx) => {
            const ds = datasetMap[layer.dataset_id];
            const isActive = activeLayerId === layer.id;
            const isExpanded = expandedId === layer.id;
            const isConfirming = confirmDeleteId === layer.id;
            const fields = ds?.properties_schema.map((f) => f.name) ?? [];
            const draft = getDraft(layer.id);

            return (
              <div
                key={layer.id}
                className={`rounded-lg border transition-colors ${
                  isActive
                    ? "border-accent-glow/60 bg-surface-raised"
                    : "border-border bg-surface-raised/60 hover:border-border-strong"
                }`}
              >
                {/* Row Header: dedicated full-width title row + compact meta/actions row */}
                <div className="px-2.5 py-2 space-y-1">
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => void toggleLayerVisibility(layer.id)}
                      aria-label={layer.is_visible ? `Hide ${layer.name}` : `Show ${layer.name}`}
                      className="flex h-6 w-6 shrink-0 items-center justify-center rounded text-muted-foreground hover:bg-surface-hover hover:text-foreground cursor-pointer"
                    >
                      {layer.is_visible ? (
                        <Eye className="h-3.5 w-3.5 text-accent-text" />
                      ) : (
                        <EyeOff className="h-3.5 w-3.5 opacity-50" />
                      )}
                    </button>

                    <span
                      className="h-2.5 w-2.5 shrink-0 rounded-full border"
                      style={{
                        backgroundColor: layer.style.fill_color,
                        borderColor: layer.style.stroke_color,
                      }}
                    />

                    <button
                      type="button"
                      onClick={() => void selectLayer(layer.id)}
                      title={layer.name}
                      className="min-w-0 flex-1 text-left cursor-pointer"
                    >
                      <div className="truncate text-xs font-medium text-foreground" title={layer.name}>
                        {layer.name}
                      </div>
                    </button>
                  </div>

                  <div className="flex items-center justify-between gap-1 pl-7">
                    <div className="min-w-0 truncate font-mono text-[0.6875rem] text-muted-foreground">
                      {ds ? (
                        <>
                          {ds.feature_count.toLocaleString()} features
                          {ds.geom_types[0] ? ` · ${ds.geom_types[0]}` : ""}
                        </>
                      ) : (
                        "—"
                      )}
                    </div>

                    <div className="flex shrink-0 items-center gap-0.5">
                      <Button
                        variant="ghost"
                        size="icon-xs"
                        className="h-6 w-6"
                        disabled={displayIdx === 0}
                        onClick={() => handleMove(layer.id, "up")}
                        title="Move layer up"
                        aria-label={`Move ${layer.name} up`}
                      >
                        <ArrowUp className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        variant="ghost"
                        size="icon-xs"
                        className="h-6 w-6"
                        disabled={displayIdx === displayLayers.length - 1}
                        onClick={() => handleMove(layer.id, "down")}
                        title="Move layer down"
                        aria-label={`Move ${layer.name} down`}
                      >
                        <ArrowDown className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        variant="ghost"
                        size="icon-xs"
                        className="h-6 w-6"
                        onClick={() => requestZoom({ type: "layer", layerId: layer.id })}
                        title="Zoom to layer"
                        aria-label={`Zoom to ${layer.name}`}
                      >
                        <Crosshair className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        variant={isExpanded ? "accent" : "ghost"}
                        size="icon-xs"
                        className="h-6 w-6"
                        onClick={() => setExpandedId(isExpanded ? null : layer.id)}
                        title="Symbology"
                        aria-label={`Symbology for ${layer.name}`}
                        aria-expanded={isExpanded}
                      >
                        <Palette className="h-3.5 w-3.5" />
                      </Button>
                      {isConfirming ? (
                        <div className="flex items-center gap-1">
                          <Button
                            variant="destructive"
                            size="xs"
                            className="h-6 px-1.5 text-[0.6875rem]"
                            onClick={() => {
                              setConfirmDeleteId(null);
                              void deleteLayer(layer.id);
                            }}
                          >
                            Remove
                          </Button>
                          <Button
                            variant="ghost"
                            size="xs"
                            className="h-6 px-1.5 text-[0.6875rem]"
                            onClick={() => setConfirmDeleteId(null)}
                          >
                            Cancel
                          </Button>
                        </div>
                      ) : (
                        <Button
                          variant="ghost"
                          size="icon-xs"
                          className="h-6 w-6 hover:text-destructive"
                          onClick={() => setConfirmDeleteId(layer.id)}
                          title="Remove layer"
                          aria-label={`Remove ${layer.name}`}
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </Button>
                      )}
                    </div>
                  </div>
                </div>

                {/* Live Choropleth Legend Swatches (even when collapsed — all classes in scroll container) */}
                {layer.style.classification && layer.style.classification.breaks.length > 0 && (
                  <div className="border-t border-border/60 px-2.5 py-1.5">
                    <div className="mb-1 flex items-center justify-between text-[0.6875rem]">
                      <span className="font-medium text-muted-foreground">
                        {layer.style.classification.field} (
                        {layer.style.classification.method.replaceAll("_", " ")})
                      </span>
                      <button
                        type="button"
                        onClick={() => void clearClassification(layer.id)}
                        className="flex h-6 w-6 items-center justify-center rounded text-muted-foreground hover:text-destructive cursor-pointer"
                        aria-label="Clear classification"
                      >
                        <X className="h-3.5 w-3.5" />
                      </button>
                    </div>
                    <div className="max-h-36 overflow-y-auto grid grid-cols-1 gap-0.5 pr-1">
                      {layer.style.classification.breaks.map((b, i) => (
                        <div key={i} className="flex items-center gap-1.5 text-[0.6875rem]">
                          <span
                            className="h-2.5 w-3.5 shrink-0 rounded-xs border border-black/20"
                            style={{ backgroundColor: b.color }}
                          />
                          <span className="truncate font-mono text-muted-foreground">{b.label}</span>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {/* Symbology Accordion */}
                {isExpanded && (
                  <div className="space-y-2.5 border-t border-border px-2.5 py-2.5 text-[0.6875rem]">
                    {/* Colors */}
                    <div className="grid grid-cols-2 gap-2">
                      <label className="flex items-center justify-between rounded border border-border bg-card px-2 py-1">
                        <span className="text-muted-foreground">Fill</span>
                        <input
                          type="color"
                          value={layer.style.fill_color}
                          onChange={(e) =>
                            void updateLayer({
                              ...layer,
                              style: { ...layer.style, fill_color: e.target.value },
                            })
                          }
                          className="h-5 w-6 cursor-pointer border-0 bg-transparent"
                        />
                      </label>
                      <label className="flex items-center justify-between rounded border border-border bg-card px-2 py-1">
                        <span className="text-muted-foreground">Stroke</span>
                        <input
                          type="color"
                          value={layer.style.stroke_color}
                          onChange={(e) =>
                            void updateLayer({
                              ...layer,
                              style: { ...layer.style, stroke_color: e.target.value },
                            })
                          }
                          className="h-5 w-6 cursor-pointer border-0 bg-transparent"
                        />
                      </label>
                    </div>

                    {/* Opacity */}
                    <div className="space-y-1">
                      <div className="flex justify-between text-muted-foreground">
                        <span>Layer Opacity</span>
                        <span className="font-mono text-foreground">{Math.round(layer.opacity * 100)}%</span>
                      </div>
                      <Slider
                        ariaLabel={`Layer opacity for ${layer.name}`}
                        min={0}
                        max={100}
                        step={5}
                        value={[Math.round(layer.opacity * 100)]}
                        onValueChange={([v]) =>
                          void updateLayer({ ...layer, opacity: v / 100 }, false)
                        }
                        onValueCommit={([v]) =>
                          void updateLayer({ ...layer, opacity: v / 100 }, true)
                        }
                      />
                    </div>

                    {/* Stroke & Point size */}
                    <div className="grid grid-cols-2 gap-2.5">
                      <div className="space-y-1">
                        <div className="flex justify-between text-muted-foreground">
                          <span>Stroke</span>
                          <span className="font-mono text-foreground">{layer.style.stroke_width}px</span>
                        </div>
                        <Slider
                          ariaLabel={`Stroke width for ${layer.name}`}
                          min={0.5}
                          max={8}
                          step={0.5}
                          value={[layer.style.stroke_width]}
                          onValueChange={([v]) =>
                            void updateLayer(
                              { ...layer, style: { ...layer.style, stroke_width: v } },
                              false,
                            )
                          }
                          onValueCommit={([v]) =>
                            void updateLayer(
                              { ...layer, style: { ...layer.style, stroke_width: v } },
                              true,
                            )
                          }
                        />
                      </div>
                      <div className="space-y-1">
                        <div className="flex justify-between text-muted-foreground">
                          <span>Point</span>
                          <span className="font-mono text-foreground">{layer.style.point_radius}px</span>
                        </div>
                        <Slider
                          ariaLabel={`Point radius for ${layer.name}`}
                          min={2}
                          max={18}
                          step={1}
                          value={[layer.style.point_radius]}
                          onValueChange={([v]) =>
                            void updateLayer(
                              { ...layer, style: { ...layer.style, point_radius: v } },
                              false,
                            )
                          }
                          onValueCommit={([v]) =>
                            void updateLayer(
                              { ...layer, style: { ...layer.style, point_radius: v } },
                              true,
                            )
                          }
                        />
                      </div>
                    </div>

                    {/* Dash + Blend Mode */}
                    <div className="grid grid-cols-2 gap-2">
                      <div className="space-y-1">
                        <span className="text-[0.6875rem] text-muted-foreground">Line Dash</span>
                        <NativeSelect
                          className="h-7 text-[0.6875rem]"
                          value={layer.style.dash_array ?? ""}
                          onChange={(e) =>
                            void updateLayer({
                              ...layer,
                              style: { ...layer.style, dash_array: e.target.value || null },
                            })
                          }
                        >
                          <option value="">Solid</option>
                          <option value="6, 4">Dashed</option>
                          <option value="2, 4">Dotted</option>
                        </NativeSelect>
                      </div>
                      <div className="space-y-1">
                        <span className="text-[0.6875rem] text-muted-foreground">Blend Mode</span>
                        <NativeSelect
                          className="h-7 text-[0.6875rem]"
                          value={layer.style.blend_mode ?? "normal"}
                          onChange={(e) =>
                            void updateLayer({
                              ...layer,
                              style: {
                                ...layer.style,
                                blend_mode: e.target.value === "normal" ? null : e.target.value,
                              },
                            })
                          }
                        >
                          {BLEND_MODES.map((m) => (
                            <option key={m} value={m}>
                              {m}
                            </option>
                          ))}
                        </NativeSelect>
                      </div>
                    </div>

                    {/* Attribute Label */}
                    <div className="space-y-1">
                      <span className="text-[0.6875rem] text-muted-foreground">Feature Labels</span>
                      <NativeSelect
                        className="h-7 text-[0.6875rem]"
                        value={layer.style.label_field ?? ""}
                        onChange={(e) =>
                          void updateLayer({
                            ...layer,
                            style: { ...layer.style, label_field: e.target.value || null },
                          })
                        }
                      >
                        <option value="">None</option>
                        {fields.map((f) => (
                          <option key={f} value={f}>
                            {f}
                          </option>
                        ))}
                      </NativeSelect>
                    </div>

                    {/* Choropleth Classification */}
                    <div className="space-y-1.5 rounded-md border border-border bg-card p-2">
                      <span className="text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground">
                        Choropleth Classification
                      </span>
                      <NativeSelect
                        className="h-7 text-[0.6875rem]"
                        value={draft.field}
                        onChange={(e) => patchDraft(layer.id, { field: e.target.value })}
                        aria-label="Classification field"
                      >
                        <option value="">Select field...</option>
                        {fields.map((f) => (
                          <option key={f} value={f}>
                            {f}
                          </option>
                        ))}
                      </NativeSelect>

                      <div className="grid grid-cols-3 gap-1.5">
                        <NativeSelect
                          className="col-span-2 h-7 text-[0.6875rem]"
                          value={draft.method}
                          onChange={(e) =>
                            patchDraft(layer.id, {
                              method: e.target.value as ClassificationMethod,
                            })
                          }
                          aria-label="Classification method"
                        >
                          {CLASSIFICATION_METHODS.map((m) => (
                            <option key={m.key} value={m.key}>
                              {m.label}
                            </option>
                          ))}
                        </NativeSelect>
                        <Input
                          type="number"
                          min={2}
                          max={12}
                          value={draft.numClasses}
                          onChange={(e) =>
                            patchDraft(layer.id, {
                              numClasses: Math.min(12, Math.max(2, Number(e.target.value) || 5)),
                            })
                          }
                          className="h-7 px-2 text-[0.6875rem]"
                          aria-label="Class count"
                        />
                      </div>

                      <div className="flex items-center gap-1.5">
                        <NativeSelect
                          className="h-7 flex-1 text-[0.6875rem]"
                          value={draft.ramp}
                          onChange={(e) => patchDraft(layer.id, { ramp: e.target.value as ColorRamp })}
                          aria-label="Color ramp"
                        >
                          {COLOR_RAMPS.map((r) => (
                            <option key={r.key} value={r.key}>
                              {r.label}
                            </option>
                          ))}
                        </NativeSelect>
                        <Button
                          size="xs"
                          disabled={!draft.field || classifyingId === layer.id}
                          onClick={() => void handleApplyClassification(layer)}
                        >
                          Apply
                        </Button>
                      </div>

                      {/* Ramp Preview Bar */}
                      <div
                        className="h-1.5 w-full rounded-full"
                        style={{
                          background: `linear-gradient(90deg, ${(
                            COLOR_RAMPS.find((r) => r.key === draft.ramp)?.stops ?? []
                          ).join(", ")})`,
                        }}
                      />
                    </div>

                    <Button
                      variant="secondary"
                      size="xs"
                      className="w-full"
                      onClick={() => void handleExportLayer(layer)}
                    >
                      <Download className="h-3 w-3" />
                      Export GeoJSON
                    </Button>
                  </div>
                )}
              </div>
            );
          })
        )}

        {/* Raster / DEM Inventory Section */}
        {rasters.length > 0 && (
          <div className="pt-2">
            <div className="mb-1.5 flex items-center justify-between px-1">
              <span className="flex items-center gap-1.5 text-[0.6875rem] font-semibold uppercase tracking-wider text-muted-foreground">
                <Mountain className="h-3.5 w-3.5 text-accent-text" />
                Rasters &amp; DEMs ({rasters.length})
              </span>
            </div>
            <div className="space-y-1.5">
              {rasters.map((r) => {
                const isConfirmingRaster = confirmDeleteRasterId === r.id;
                return (
                  <div
                    key={r.id}
                    className="rounded-lg border border-border bg-surface-raised/60 p-2 text-xs"
                  >
                    <div className="flex items-center justify-between gap-1">
                      <div className="min-w-0">
                        <div className="truncate font-medium text-foreground" title={r.name}>
                          {r.name}
                        </div>
                        <div className="font-mono text-[0.6875rem] text-muted-foreground">
                          {r.width}×{r.height} · {r.cell_size_m.toFixed(0)}m
                        </div>
                      </div>
                      <div className="flex shrink-0 items-center gap-0.5">
                        <Button
                          variant="ghost"
                          size="icon-xs"
                          className="h-6 w-6"
                          title="Open in 3D Terrain"
                          aria-label={`View ${r.name} in 3D`}
                          onClick={() => setViewportMode("3d")}
                        >
                          <Box className="h-3.5 w-3.5 text-accent-text" />
                        </Button>
                        <Button
                          variant="ghost"
                          size="icon-xs"
                          className="h-6 w-6"
                          title="Generate Contours"
                          aria-label={`Contours for ${r.name}`}
                          onClick={() => {
                            if (activeTabId) {
                              void setTabTool(activeTabId, "contours");
                              updateTabDraft(activeTabId, { rasterId: r.id });
                            }
                            setActiveView("tools");
                          }}
                        >
                          <Spline className="h-3.5 w-3.5" />
                        </Button>
                        {isConfirmingRaster ? (
                          <div className="flex items-center gap-1">
                            <Button
                              variant="destructive"
                              size="xs"
                              className="h-6 px-1.5 text-[0.6875rem]"
                              onClick={() => {
                                setConfirmDeleteRasterId(null);
                                void deleteRaster(r.id);
                              }}
                            >
                              Confirm
                            </Button>
                            <Button
                              variant="ghost"
                              size="xs"
                              className="h-6 px-1.5 text-[0.6875rem]"
                              onClick={() => setConfirmDeleteRasterId(null)}
                            >
                              Cancel
                            </Button>
                          </div>
                        ) : (
                          <Button
                            variant="ghost"
                            size="icon-xs"
                            className="h-6 w-6 hover:text-destructive"
                            title="Delete raster"
                            aria-label={`Delete ${r.name}`}
                            onClick={() => setConfirmDeleteRasterId(r.id)}
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </Button>
                        )}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </aside>
  );
}
