import * as React from "react";
import {
  Box,
  Cpu,
  Database,
  Download,
  Keyboard,
  Map as MapIcon,
  Mountain,
  Palette,
  RotateCcw,
  SlidersHorizontal,
  Trash2,
  Upload,
} from "lucide-react";
import { toast } from "sonner";
import { api } from "@/api/client";
import { getTransport } from "@/api/transport";
import type {
  AccentPreset,
  AnimationLevel,
  BasemapKey,
  ClassificationMethod,
  ColorRamp,
  CoordFormat,
  ThemeMode,
  UiDensity,
  UnitSystem,
} from "@/api/types";
import { SpotlightCard } from "@/components/aceternity/SpotlightCard";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, NativeSelect } from "@/components/ui/input";
import { Slider, Switch } from "@/components/ui/primitives";
import { BASEMAPS, CLASSIFICATION_METHODS, COLOR_RAMPS } from "@/lib/colorRamps";
import { downloadTextFile, formatBytes } from "@/lib/utils";
import { useGeoStore } from "@/store/useGeoStore";

type SettingsSection =
  | "appearance"
  | "map"
  | "three"
  | "geoprocessing"
  | "storage"
  | "shortcuts";

const SECTIONS: { id: SettingsSection; label: string; icon: React.ReactNode }[] = [
  { id: "appearance", label: "Appearance & Motion", icon: <Palette className="h-3.5 w-3.5" /> },
  { id: "map", label: "Map & Viewport", icon: <MapIcon className="h-3.5 w-3.5" /> },
  { id: "three", label: "3D Viewport", icon: <Box className="h-3.5 w-3.5" /> },
  { id: "geoprocessing", label: "Geoprocessing", icon: <SlidersHorizontal className="h-3.5 w-3.5" /> },
  { id: "storage", label: "Data & Backup", icon: <Database className="h-3.5 w-3.5" /> },
  { id: "shortcuts", label: "Shortcuts & System", icon: <Keyboard className="h-3.5 w-3.5" /> },
];

const ACCENT_SWATCHES: { key: AccentPreset; label: string; color: string }[] = [
  { key: "ocean", label: "Ocean", color: "#0284c7" },
  { key: "emerald", label: "Emerald", color: "#059669" },
  { key: "amber", label: "Amber", color: "#d97706" },
  { key: "violet", label: "Violet", color: "#7c3aed" },
];

function isMacPlatform(): boolean {
  if (typeof navigator === "undefined") return false;
  const plat = navigator.platform || navigator.userAgent || "";
  return /Mac|iPhone|iPad|iPod/i.test(plat);
}

function getShortcuts(mod: string): [string, string][] {
  return [
    [`${mod} + K`, "Open Command Palette"],
    [`${mod} + I`, "Import Dataset / GeoTIFF"],
    [`${mod} + ,`, "Open Settings"],
    ["1 – 5", "Switch Primary Workspace View"],
    ["V", "Toggle 2D Map ↔ 3D Scene (Map Studio)"],
    ["M", "Measure Geodesic Distance (2D Map)"],
    ["T", "Toggle Attribute Table Drawer"],
    ["F", "Fit All Visible Layers"],
    [`${mod} + Enter`, "Execute SQL Query (SQL Console)"],
  ];
}

export function SettingsPage() {
  const settings = useGeoStore((s) => s.settings);
  const stats = useGeoStore((s) => s.stats);
  const rasters = useGeoStore((s) => s.rasters);
  const systemInfo = useGeoStore((s) => s.systemInfo);
  const updateSettings = useGeoStore((s) => s.updateSettings);
  const resetSettings = useGeoStore((s) => s.resetSettings);
  const vacuumDatabase = useGeoStore((s) => s.vacuumDatabase);
  const clearCalculationHistory = useGeoStore((s) => s.clearCalculationHistory);
  const deleteRaster = useGeoStore((s) => s.deleteRaster);
  const refreshCore = useGeoStore((s) => s.refreshCore);

  const [section, setSection] = React.useState<SettingsSection>("appearance");
  const [busy, setBusy] = React.useState(false);
  const [fontScalePctDraft, setFontScalePctDraft] = React.useState<number | null>(null);
  const [threeExagDraft, setThreeExagDraft] = React.useState<number | null>(null);
  const [confirmReset, setConfirmReset] = React.useState(false);
  const [confirmClearHistory, setConfirmClearHistory] = React.useState(false);
  const [confirmDeleteRasterId, setConfirmDeleteRasterId] = React.useState<string | null>(null);
  const bundleInputRef = React.useRef<HTMLInputElement>(null);

  const shortcuts = React.useMemo(() => getShortcuts(isMacPlatform() ? "⌘" : "Ctrl"), []);

  React.useEffect(() => {
    if (!confirmReset) return;
    const t = window.setTimeout(() => setConfirmReset(false), 5000);
    return () => window.clearTimeout(t);
  }, [confirmReset]);

  React.useEffect(() => {
    if (!confirmClearHistory) return;
    const t = window.setTimeout(() => setConfirmClearHistory(false), 5000);
    return () => window.clearTimeout(t);
  }, [confirmClearHistory]);

  React.useEffect(() => {
    if (!confirmDeleteRasterId) return;
    const t = window.setTimeout(() => setConfirmDeleteRasterId(null), 5000);
    return () => window.clearTimeout(t);
  }, [confirmDeleteRasterId]);

  const displayedFontPct = fontScalePctDraft ?? Math.round(settings.font_scale * 100);
  const displayedThreeExag = threeExagDraft ?? settings.three_exaggeration;

  const webglRenderer = React.useMemo(() => {
    try {
      const c = document.createElement("canvas");
      const gl = c.getContext("webgl2") || c.getContext("webgl");
      if (!gl) return "Unavailable";
      const ext = gl.getExtension("WEBGL_debug_renderer_info");
      if (ext) {
        return String(gl.getParameter(ext.UNMASKED_RENDERER_WEBGL));
      }
      return "WebGL Enabled";
    } catch {
      return "Unavailable";
    }
  }, []);

  const handleExportBundle = async () => {
    setBusy(true);
    try {
      const json = await api.exportProjectBundle();
      downloadTextFile("geoviz_project.geoviz.json", json, "application/json");
      toast.success("Exported project bundle (.geoviz.json)");
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleImportBundle = async (file: File | undefined) => {
    if (!file) return;
    setBusy(true);
    try {
      const text = await file.text();
      const summary = await api.importProjectBundle(text);
      await refreshCore();
      toast.success(
        `Restored ${summary.datasets_imported} dataset(s), ${summary.layers_imported} layer(s), ${summary.bookmarks_imported} bookmark(s)`,
      );
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section
      aria-label="Application Settings"
      className="bg-dot-grid flex h-full w-full flex-1 flex-col lg:flex-row overflow-hidden"
    >
      {/* Left Navigation (horizontal strip below 1024px, sidebar at lg+) */}
      <aside className="flex shrink-0 flex-row items-center gap-1.5 overflow-x-auto border-b border-border bg-card px-3 py-2 lg:w-60 lg:flex-col lg:items-stretch lg:gap-1 lg:overflow-x-visible lg:border-b-0 lg:border-r lg:p-3">
        <div className="hidden lg:block mb-2 px-2 text-xs font-semibold text-foreground">Settings</div>
        {SECTIONS.map((item) => {
          const active = section === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => setSection(item.id)}
              className={`flex shrink-0 items-center gap-2 rounded-lg px-2.5 py-2 text-xs font-medium transition-colors cursor-pointer ${
                active
                  ? "bg-accent text-accent-foreground border border-accent-glow/30"
                  : "text-muted-foreground hover:bg-surface-raised hover:text-foreground border border-transparent"
              }`}
            >
              {item.icon}
              <span>{item.label}</span>
            </button>
          );
        })}

        <div className="ml-auto shrink-0 lg:ml-0 lg:mt-auto lg:border-t lg:border-border lg:pt-3">
          {confirmReset ? (
            <div className="flex items-center gap-1.5">
              <Button
                variant="destructive"
                size="xs"
                className="flex-1"
                onClick={() => {
                  setConfirmReset(false);
                  void resetSettings();
                }}
              >
                Confirm?
              </Button>
              <Button
                variant="secondary"
                size="xs"
                onClick={() => setConfirmReset(false)}
              >
                Cancel
              </Button>
            </div>
          ) : (
            <Button
              variant="secondary"
              size="xs"
              className="w-full"
              onClick={() => setConfirmReset(true)}
            >
              <RotateCcw className="h-3 w-3" />
              Reset All Defaults
            </Button>
          )}
        </div>
      </aside>

      {/* Right Content Pane */}
      <div className="flex-1 overflow-y-auto p-4 lg:p-6">
        <div className="mx-auto max-w-2xl space-y-4">
          {section === "appearance" && (
            <SpotlightCard className="p-5 space-y-4">
              <SectionHeading title="Appearance & Motion" subtitle="Saved automatically." />

              <SettingRow label="Color Theme" hint="System follows OS dark/light preference">
                <NativeSelect
                  className="w-40"
                  value={settings.theme}
                  onChange={(e) => void updateSettings({ theme: e.target.value as ThemeMode })}
                >
                  <option value="dark">Onyx Dark</option>
                  <option value="light">Warm Off-White</option>
                  <option value="system">System</option>
                </NativeSelect>
              </SettingRow>

              <SettingRow label="Accent Palette" hint="Primary buttons, active tabs, telemetry" asGroup>
                {(labelId) => (
                  <div role="group" aria-labelledby={labelId} className="flex flex-wrap items-center gap-1.5">
                    {ACCENT_SWATCHES.map((sw) => (
                      <button
                        key={sw.key}
                        type="button"
                        aria-pressed={settings.accent === sw.key}
                        onClick={() => void updateSettings({ accent: sw.key })}
                        className={`flex items-center gap-1.5 rounded-md border px-2 py-1 text-[0.6875rem] font-medium cursor-pointer ${
                          settings.accent === sw.key
                            ? "border-accent-glow bg-accent text-foreground"
                            : "border-border bg-surface-raised text-muted-foreground hover:text-foreground"
                        }`}
                      >
                        <span
                          className="h-2.5 w-2.5 rounded-full"
                          style={{ backgroundColor: sw.color }}
                        />
                        {sw.label}
                      </button>
                    ))}
                  </div>
                )}
              </SettingRow>

              <SettingRow label="Interface Density">
                <NativeSelect
                  className="w-40"
                  value={settings.density}
                  onChange={(e) => void updateSettings({ density: e.target.value as UiDensity })}
                >
                  <option value="comfortable">Comfortable</option>
                  <option value="compact">Compact</option>
                </NativeSelect>
              </SettingRow>

              <SettingRow label="Interface Animations" hint="Controls dock transitions & counters">
                <NativeSelect
                  className="w-40"
                  value={settings.animations}
                  onChange={(e) =>
                    void updateSettings({ animations: e.target.value as AnimationLevel })
                  }
                >
                  <option value="full">Full</option>
                  <option value="reduced">Reduced</option>
                  <option value="off">Off</option>
                </NativeSelect>
              </SettingRow>

              <SettingRow label="UI Font Scale" hint={`${displayedFontPct}%`} asGroup>
                <div className="w-44">
                  <Slider
                    min={85}
                    max={120}
                    step={5}
                    ariaLabel="UI Font Scale"
                    value={[displayedFontPct]}
                    onValueChange={([v]) => setFontScalePctDraft(v)}
                    onValueCommit={([v]) => {
                      setFontScalePctDraft(null);
                      void updateSettings({ font_scale: Number((v / 100).toFixed(2)) });
                    }}
                  />
                </div>
              </SettingRow>
            </SpotlightCard>
          )}

          {section === "map" && (
            <SpotlightCard className="p-5 space-y-4">
              <SectionHeading title="Map & Viewport" subtitle="2D cartographic defaults and coordinate formatting." />

              <SettingRow label="Default Basemap">
                <NativeSelect
                  className="w-44"
                  value={settings.default_basemap}
                  onChange={(e) =>
                    void updateSettings({ default_basemap: e.target.value as BasemapKey })
                  }
                >
                  {BASEMAPS.map((bm) => (
                    <option key={bm.key} value={bm.key}>
                      {bm.label}
                    </option>
                  ))}
                </NativeSelect>
              </SettingRow>

              <SettingRow label="Coordinate Display Format">
                <NativeSelect
                  className="w-44"
                  value={settings.coord_format}
                  onChange={(e) =>
                    void updateSettings({ coord_format: e.target.value as CoordFormat })
                  }
                >
                  <option value="dd">Decimal Degrees (DD)</option>
                  <option value="dms">Degrees Min Sec (DMS)</option>
                  <option value="utm">UTM Grid</option>
                </NativeSelect>
              </SettingRow>

              <SettingRow label="Measurement Units">
                <NativeSelect
                  className="w-44"
                  value={settings.unit_system}
                  onChange={(e) =>
                    void updateSettings({ unit_system: e.target.value as UnitSystem })
                  }
                >
                  <option value="metric">Metric (m, km, ha, km²)</option>
                  <option value="imperial">Imperial (ft, mi, ac)</option>
                  <option value="nautical">Nautical (nmi)</option>
                </NativeSelect>
              </SettingRow>

              <SettingRow label="Auto-Focus Small Imports" hint="Automatically zoom to newly imported layers">
                <Switch
                  checked={settings.auto_focus_small_imports}
                  onCheckedChange={(v) => void updateSettings({ auto_focus_small_imports: v })}
                />
              </SettingRow>

              <SettingRow label="Show Map Scale Bar">
                <Switch
                  checked={settings.show_scale_bar}
                  onCheckedChange={(v) => void updateSettings({ show_scale_bar: v })}
                />
              </SettingRow>
            </SpotlightCard>
          )}

          {section === "three" && (
            <SpotlightCard className="p-5 space-y-4">
              <SectionHeading title="3D Viewport" subtitle="DEM terrain meshes and extruded 3D geometry." />

              <SettingRow
                label="Default Vertical Exaggeration"
                hint={`${displayedThreeExag.toFixed(1)}×`}
                asGroup
              >
                <div className="w-44">
                  <Slider
                    min={0.5}
                    max={10}
                    step={0.5}
                    ariaLabel="Default Vertical Exaggeration"
                    value={[displayedThreeExag]}
                    onValueChange={([v]) => setThreeExagDraft(v)}
                    onValueCommit={([v]) => {
                      setThreeExagDraft(null);
                      void updateSettings({ three_exaggeration: v });
                    }}
                  />
                </div>
              </SettingRow>

              <SettingRow label="Hardware Anti-Aliasing (MSAA)">
                <Switch
                  checked={settings.three_antialias}
                  onCheckedChange={(v) => void updateSettings({ three_antialias: v })}
                />
              </SettingRow>

              <SettingRow label="Max Pixel Ratio" hint="Caps HiDPI fill rate for smooth frame pacing">
                <NativeSelect
                  className="w-32"
                  value={settings.three_max_pixel_ratio}
                  onChange={(e) =>
                    void updateSettings({ three_max_pixel_ratio: Number(e.target.value) })
                  }
                >
                  <option value={1}>1.0×</option>
                  <option value={1.5}>1.5×</option>
                  <option value={2}>2.0×</option>
                </NativeSelect>
              </SettingRow>

              <SettingRow label="Default Wireframe Overlay">
                <Switch
                  checked={settings.three_wireframe}
                  onCheckedChange={(v) => void updateSettings({ three_wireframe: v })}
                />
              </SettingRow>

              <div className="rounded-lg border border-border bg-surface-raised p-3 text-[0.6875rem]">
                <span className="text-muted-foreground">WebGL Renderer: </span>
                <span className="font-mono text-foreground">{webglRenderer}</span>
              </div>
            </SpotlightCard>
          )}

          {section === "geoprocessing" && (
            <SpotlightCard className="p-5 space-y-4">
              <SectionHeading title="Geoprocessing Defaults" subtitle="Initial tool and choropleth parameters." />

              <SettingRow label="Default Buffer Segments" hint="8 – 64 vertices per arc">
                <Input
                  type="number"
                  min={8}
                  max={64}
                  className="w-28 font-mono"
                  value={settings.default_buffer_steps}
                  onChange={(e) =>
                    void updateSettings({
                      default_buffer_steps: Math.min(64, Math.max(8, Number(e.target.value) || 24)),
                    })
                  }
                />
              </SettingRow>

              <SettingRow label="Default Classification Method">
                <NativeSelect
                  className="w-48"
                  value={settings.default_classification_method}
                  onChange={(e) =>
                    void updateSettings({
                      default_classification_method: e.target.value as ClassificationMethod,
                    })
                  }
                >
                  {CLASSIFICATION_METHODS.map((m) => (
                    <option key={m.key} value={m.key}>
                      {m.label}
                    </option>
                  ))}
                </NativeSelect>
              </SettingRow>

              <SettingRow label="Default Color Ramp">
                <NativeSelect
                  className="w-48"
                  value={settings.default_color_ramp}
                  onChange={(e) =>
                    void updateSettings({ default_color_ramp: e.target.value as ColorRamp })
                  }
                >
                  {COLOR_RAMPS.map((r) => (
                    <option key={r.key} value={r.key}>
                      {r.label}
                    </option>
                  ))}
                </NativeSelect>
              </SettingRow>

              <SettingRow label="Auto-Add Tool Results to Map">
                <Switch
                  checked={settings.auto_add_tool_results}
                  onCheckedChange={(v) => void updateSettings({ auto_add_tool_results: v })}
                />
              </SettingRow>

              <SettingRow label="Max Telemetry Preview Rows">
                <Input
                  type="number"
                  min={50}
                  max={1000}
                  step={50}
                  className="w-28 font-mono"
                  value={settings.max_preview_rows}
                  onChange={(e) =>
                    void updateSettings({
                      max_preview_rows: Math.min(1000, Math.max(50, Number(e.target.value) || 200)),
                    })
                  }
                />
              </SettingRow>
            </SpotlightCard>
          )}

          {section === "storage" && (
            <div className="space-y-4">
              <SpotlightCard className="p-5 space-y-4">
                <SectionHeading title="Project Backup & SQLite Maintenance" subtitle="Portable offline JSON project archives." />

                <div className="grid grid-cols-3 gap-2.5 font-mono text-xs">
                  <div className="rounded-lg border border-border bg-surface-raised p-2.5">
                    <div className="text-[0.6875rem] text-muted-foreground">DB SIZE</div>
                    <div className="mt-0.5 font-bold text-accent-text">
                      {stats ? formatBytes(stats.db_size_bytes) : "—"}
                    </div>
                  </div>
                  <div className="rounded-lg border border-border bg-surface-raised p-2.5">
                    <div className="text-[0.6875rem] text-muted-foreground">DATASETS / LAYERS</div>
                    <div className="mt-0.5 font-bold text-foreground">
                      {stats ? `${stats.dataset_count} / ${stats.layer_count}` : "—"}
                    </div>
                  </div>
                  <div className="rounded-lg border border-border bg-surface-raised p-2.5">
                    <div className="text-[0.6875rem] text-muted-foreground">HISTORY RUNS</div>
                    <div className="mt-0.5 font-bold text-foreground">
                      {stats ? stats.calculation_count : "—"}
                    </div>
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <Button disabled={busy} onClick={() => void handleExportBundle()}>
                    <Download className="h-3.5 w-3.5" />
                    Export Project Bundle
                  </Button>
                  <Button
                    variant="secondary"
                    disabled={busy}
                    onClick={() => bundleInputRef.current?.click()}
                  >
                    <Upload className="h-3.5 w-3.5" />
                    Import Bundle
                  </Button>
                  <input
                    ref={bundleInputRef}
                    type="file"
                    accept=".json,.geoviz.json"
                    className="sr-only"
                    aria-label="Import project bundle file"
                    onChange={(e) => void handleImportBundle(e.target.files?.[0])}
                  />
                  <Button variant="secondary" onClick={() => void vacuumDatabase()}>
                    Vacuum SQLite
                  </Button>
                  {confirmClearHistory ? (
                    <div className="flex items-center gap-1.5">
                      <Button
                        variant="destructive"
                        onClick={() => {
                          setConfirmClearHistory(false);
                          void clearCalculationHistory();
                        }}
                      >
                        Confirm?
                      </Button>
                      <Button
                        variant="secondary"
                        onClick={() => setConfirmClearHistory(false)}
                      >
                        Cancel
                      </Button>
                    </div>
                  ) : (
                    <Button variant="destructive" onClick={() => setConfirmClearHistory(true)}>
                      Clear History
                    </Button>
                  )}
                </div>
              </SpotlightCard>

              <SpotlightCard className="p-5 space-y-3">
                <SectionHeading
                  title={`Imported Rasters (${rasters.length})`}
                  subtitle="Manage GeoTIFF elevation models stored locally."
                />
                {rasters.length === 0 ? (
                  <p className="text-xs text-muted-foreground">No rasters imported.</p>
                ) : (
                  <div className="space-y-1.5">
                    {rasters.map((r) => (
                      <div
                        key={r.id}
                        className="flex items-center justify-between gap-2 rounded-lg border border-border bg-surface-raised px-3 py-2 text-xs"
                      >
                        <div className="flex items-center gap-2 min-w-0">
                          <Mountain className="h-4 w-4 shrink-0 text-accent-text" />
                          <div className="min-w-0">
                            <div className="truncate font-medium text-foreground">{r.name}</div>
                            <div className="font-mono text-[0.6875rem] text-muted-foreground">
                              {r.width}×{r.height} · {r.cell_size_m.toFixed(0)} m
                            </div>
                          </div>
                        </div>
                        {confirmDeleteRasterId === r.id ? (
                          <div className="flex shrink-0 items-center gap-1.5">
                            <Button
                              variant="destructive"
                              size="xs"
                              onClick={() => {
                                setConfirmDeleteRasterId(null);
                                void deleteRaster(r.id);
                              }}
                            >
                              Confirm?
                            </Button>
                            <Button
                              variant="secondary"
                              size="xs"
                              onClick={() => setConfirmDeleteRasterId(null)}
                            >
                              Cancel
                            </Button>
                          </div>
                        ) : (
                          <Button
                            variant="ghost"
                            size="icon-xs"
                            className="hover:text-destructive"
                            onClick={() => setConfirmDeleteRasterId(r.id)}
                            aria-label={`Delete raster ${r.name}`}
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </Button>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </SpotlightCard>
            </div>
          )}

          {section === "shortcuts" && (
            <div className="space-y-4">
              <SpotlightCard className="p-5 space-y-4">
                <SectionHeading title="Keyboard Shortcuts" subtitle="Active across the studio outside text inputs." />

                <SettingRow
                  label="Single-Key Map Shortcuts"
                  hint="Enable 1–5, V, M, T, and F shortcuts outside dialogs and text fields"
                >
                  <Switch
                    checked={settings.single_key_shortcuts ?? true}
                    onCheckedChange={(v) => void updateSettings({ single_key_shortcuts: v })}
                  />
                </SettingRow>

                <div className="grid grid-cols-1 gap-1.5 sm:grid-cols-2">
                  {shortcuts.map(([keys, desc]) => (
                    <div
                      key={keys}
                      className="flex items-center justify-between rounded-md border border-border bg-surface-raised px-2.5 py-2 text-xs"
                    >
                      <span className="text-muted-foreground">{desc}</span>
                      <kbd className="rounded border border-border-strong bg-background px-1.5 py-0.5 font-mono text-[0.6875rem] font-semibold text-foreground">
                        {keys}
                      </kbd>
                    </div>
                  ))}
                </div>
              </SpotlightCard>

              <SpotlightCard className="p-5 space-y-3">
                <div className="flex items-center justify-between gap-3">
                  <div className="flex items-center gap-3">
                    <img
                      src="/logo.png"
                      alt="GeoViz"
                      width={40}
                      height={40}
                      className="h-10 w-10 shrink-0 rounded-xl object-contain shadow-sm"
                    />
                    <SectionHeading title="GeoViz Studio · Runtime Diagnostics" subtitle="Engine & transport metadata." />
                  </div>
                  <Badge variant="default" className="font-mono">
                    <Cpu className="h-3 w-3" />
                    {getTransport().mode}
                  </Badge>
                </div>
                <div className="grid grid-cols-2 gap-2 font-mono text-xs">
                  <DiagCell label="App Version" value={systemInfo?.app_version ?? "4.0.0"} />
                  <DiagCell label="Rust Edition" value={systemInfo?.rust_edition ?? "2021"} />
                  <DiagCell label="SQLite Version" value={systemInfo?.sqlite_version ?? "—"} />
                  <DiagCell label="CPU Threads" value={systemInfo ? String(systemInfo.cpu_threads) : "—"} />
                  <DiagCell label="WAL Mode" value={systemInfo?.wal_enabled ? "Enabled" : "Standard"} />
                  <DiagCell label="Active Mode" value={systemInfo?.active_mode ?? getTransport().mode} />
                </div>
              </SpotlightCard>
            </div>
          )}
        </div>
      </div>
    </section>
  );
}

function SectionHeading({ title, subtitle }: { title: string; subtitle: string }) {
  return (
    <div>
      <h3 className="text-sm font-semibold text-foreground">{title}</h3>
      <p className="text-[0.6875rem] text-muted-foreground">{subtitle}</p>
    </div>
  );
}

function SettingRow({
  label,
  hint,
  asGroup = false,
  children,
}: {
  label: string;
  hint?: string;
  asGroup?: boolean;
  children: React.ReactNode | ((id: string) => React.ReactNode);
}) {
  const id = React.useId();
  const control =
    typeof children === "function"
      ? children(id)
      : !asGroup && React.isValidElement<{ id?: string }>(children)
        ? React.cloneElement(children, { id: children.props.id ?? id })
        : children;

  return (
    <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border/60 pt-3 first:border-t-0 first:pt-0">
      <div>
        {asGroup ? (
          <span id={id} className="block text-xs font-medium text-foreground">
            {label}
          </span>
        ) : (
          <label htmlFor={id} className="block text-xs font-medium text-foreground cursor-pointer">
            {label}
          </label>
        )}
        {hint && <div className="text-[0.6875rem] text-muted-foreground">{hint}</div>}
      </div>
      {control}
    </div>
  );
}

function DiagCell({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-md border border-border bg-surface-raised px-2.5 py-2">
      <div className="text-[0.6875rem] uppercase text-muted-foreground">{label}</div>
      <div className="mt-0.5 font-semibold text-foreground">{value}</div>
    </div>
  );
}
