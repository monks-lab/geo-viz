import * as React from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronDown,
  Download,
  Loader2,
  Pencil,
  Search,
  Table2,
  X,
} from "lucide-react";
import { toast } from "sonner";
import { api } from "@/api/client";
import type { ColumnStats, FeatureQueryResult, FeatureRow } from "@/api/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, NativeSelect } from "@/components/ui/input";
import { downloadTextFile, sanitizeFilename } from "@/lib/utils";
import { useGeoStore } from "@/store/useGeoStore";

export function AttributeTableDrawer() {
  const tableOpen = useGeoStore((s) => s.tableOpen);
  const setTableOpen = useGeoStore((s) => s.setTableOpen);
  const layers = useGeoStore((s) => s.layers);
  const activeLayerId = useGeoStore((s) => s.activeLayerId);
  const activeFeatureIndex = useGeoStore((s) => s.activeFeatureIndex);
  const setActiveFeature = useGeoStore((s) => s.setActiveFeature);
  const requestZoom = useGeoStore((s) => s.requestZoom);
  const invalidateDatasetCache = useGeoStore((s) => s.invalidateDatasetCache);

  const activeLayer = layers.find((l) => l.id === activeLayerId) ?? null;

  const [height, setHeight] = React.useState(300);
  const [search, setSearch] = React.useState("");
  const [debouncedSearch, setDebouncedSearch] = React.useState("");
  const [sortBy, setSortBy] = React.useState<string | null>(null);
  const [sortDir, setSortDir] = React.useState<"asc" | "desc">("asc");
  const [data, setData] = React.useState<FeatureQueryResult | null>(null);
  const [loading, setLoading] = React.useState(false);

  const [statField, setStatField] = React.useState("");
  const [stats, setStats] = React.useState<ColumnStats | null>(null);

  const [editingCell, setEditingCell] = React.useState<{
    rowIndex: number;
    column: string;
    value: string;
    rowProps: Record<string, unknown>;
  } | null>(null);

  const scrollContainerRef = React.useRef<HTMLDivElement>(null);

  // Debounce search query
  React.useEffect(() => {
    const t = setTimeout(() => setDebouncedSearch(search.trim()), 180);
    return () => clearTimeout(t);
  }, [search]);

  // Fetch features from Rust backend
  const fetchRows = React.useCallback(async () => {
    if (!tableOpen || !activeLayer) {
      setData(null);
      return;
    }
    setLoading(true);
    try {
      const res = await api.queryDatasetFeatures({
        dataset_id: activeLayer.dataset_id,
        search: debouncedSearch || null,
        sort_by: sortBy,
        sort_dir: sortBy ? sortDir : null,
        offset: 0,
        limit: 5000,
      });
      setData(res);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [tableOpen, activeLayer, debouncedSearch, sortBy, sortDir]);

  React.useEffect(() => {
    void fetchRows();
  }, [fetchRows]);

  // Reset column stats when layer changes
  React.useEffect(() => {
    setStatField("");
    setStats(null);
    setSortBy(null);
  }, [activeLayer?.dataset_id]);

  // Fetch column stats from Rust backend
  React.useEffect(() => {
    if (!activeLayer || !statField) {
      setStats(null);
      return;
    }
    void api
      .computeColumnStats(activeLayer.dataset_id, statField)
      .then(setStats)
      .catch(() => setStats(null));
  }, [activeLayer, statField]);

  const rows = React.useMemo(() => data?.rows ?? [], [data]);
  const columns = React.useMemo(() => data?.columns ?? [], [data]);
  const numericColumns = columns.filter(
    (c) => c.data_type === "number" || c.data_type === "integer",
  );

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollContainerRef.current,
    estimateSize: () => 30,
    overscan: 12,
  });

  // Scroll to row when a feature is selected on the map
  React.useEffect(() => {
    if (!tableOpen || activeFeatureIndex === null || rows.length === 0) return;
    const pos = rows.findIndex((r) => r.index === activeFeatureIndex);
    if (pos >= 0) {
      virtualizer.scrollToIndex(pos, { align: "center" });
    }
  }, [activeFeatureIndex, rows, tableOpen, virtualizer]);

  // Resize handle drag
  const startResize = (e: React.PointerEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startH = height;
    const onMove = (ev: PointerEvent) => {
      const next = Math.min(window.innerHeight * 0.72, Math.max(180, startH + (startY - ev.clientY)));
      setHeight(next);
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const handleSort = (colName: string) => {
    if (sortBy === colName) {
      setSortDir((prev) => (prev === "asc" ? "desc" : "asc"));
    } else {
      setSortBy(colName);
      setSortDir("asc");
    }
  };

  const handleRowClick = (row: FeatureRow) => {
    setActiveFeature(row.index);
    if (row.centroid) {
      requestZoom({ type: "point", lng: row.centroid[0], lat: row.centroid[1], zoom: 11 });
    }
  };

  const handleSaveEdit = async () => {
    if (!editingCell || !activeLayer) return;
    const raw = editingCell.value.trim();
    const numeric = raw !== "" && !Number.isNaN(Number(raw)) ? Number(raw) : raw;
    const nextProps = { ...editingCell.rowProps, [editingCell.column]: numeric };
    try {
      await api.editFeatureProperties(activeLayer.dataset_id, editingCell.rowIndex, nextProps);
      invalidateDatasetCache(activeLayer.dataset_id);
      setEditingCell(null);
      toast.success(`Updated "${editingCell.column}" on feature #${editingCell.rowIndex + 1}`);
      void fetchRows();
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    }
  };

  const handleExport = async (format: "csv" | "geojson" | "wkt") => {
    if (!activeLayer) return;
    try {
      const res = await api.exportDataset(activeLayer.dataset_id, format);
      const ext = format === "geojson" ? "geojson" : format;
      const mime =
        format === "csv"
          ? "text/csv;charset=utf-8"
          : format === "geojson"
            ? "application/geo+json"
            : "text/plain;charset=utf-8";
      downloadTextFile(`${sanitizeFilename(activeLayer.name)}.${ext}`, res.output, mime);
      toast.success(`Exported ${res.feature_count} features as ${format.toUpperCase()}`);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    }
  };

  if (!tableOpen) return null;

  return (
    <section
      aria-label="Attribute table drawer"
      style={{ height }}
      className="relative z-[470] flex shrink-0 flex-col border-t border-border-strong bg-card shadow-2xl"
    >
      {/* Top Resize Handle (pointer + keyboard ArrowUp/ArrowDown) */}
      <div
        role="separator"
        aria-orientation="horizontal"
        aria-label="Resize attribute table"
        aria-valuemin={180}
        aria-valuemax={Math.round((typeof window !== "undefined" ? window.innerHeight : 800) * 0.72)}
        aria-valuenow={Math.round(height)}
        tabIndex={0}
        onPointerDown={startResize}
        onKeyDown={(e) => {
          if (e.key === "ArrowUp") {
            e.preventDefault();
            setHeight((h) => Math.min(window.innerHeight * 0.72, h + 24));
          } else if (e.key === "ArrowDown") {
            e.preventDefault();
            setHeight((h) => Math.max(180, h - 24));
          }
        }}
        title="Drag or use Up/Down arrows to resize attribute table"
        className="h-1.5 w-full cursor-ns-resize bg-transparent transition-colors hover:bg-accent-glow/40 focus-visible:bg-accent-glow/60"
      />

      {/* Drawer Header */}
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border bg-surface-raised px-3 py-1.5">
        <div className="flex items-center gap-2">
          <Table2 className="h-3.5 w-3.5 text-accent-text" />
          <span className="text-xs font-semibold text-foreground">Attribute Table</span>
          {activeLayer && <Badge variant="default">{activeLayer.name}</Badge>}
          {data && (
            <span className="font-mono text-[0.6875rem] text-muted-foreground">
              {data.filtered_count.toLocaleString()} / {data.total_count.toLocaleString()} features
            </span>
          )}
          {loading && data && (
            <Loader2 className="h-3.5 w-3.5 animate-spin text-accent-text" aria-label="Refreshing attributes" />
          )}
        </div>

        <div className="flex items-center gap-1.5">
          <div className="relative">
            <Search className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Filter rows..."
              className="h-7 w-44 pl-7 text-[0.6875rem]"
              aria-label="Search attribute rows"
            />
          </div>

          {numericColumns.length > 0 && (
            <NativeSelect
              value={statField}
              onChange={(e) => setStatField(e.target.value)}
              className="h-7 w-36 text-[0.6875rem]"
              aria-label="Column statistics field"
            >
              <option value="">Column Stats...</option>
              {numericColumns.map((c) => (
                <option key={c.name} value={c.name}>
                  {c.name}
                </option>
              ))}
            </NativeSelect>
          )}

          <Button
            variant="secondary"
            size="xs"
            disabled={!activeLayer}
            onClick={() => void handleExport("csv")}
          >
            <Download className="h-3 w-3" />
            CSV
          </Button>
          <Button
            variant="secondary"
            size="xs"
            disabled={!activeLayer}
            onClick={() => void handleExport("geojson")}
          >
            GeoJSON
          </Button>
          <Button
            variant="ghost"
            size="icon-xs"
            onClick={() => setTableOpen(false)}
            aria-label="Close attribute table"
          >
            <ChevronDown className="h-4 w-4" />
          </Button>
        </div>
      </header>

      {/* Column Stats Bar */}
      {stats && (
        <div className="flex flex-wrap items-center gap-4 border-b border-border bg-background/70 px-3 py-1 font-mono text-[0.6875rem] text-muted-foreground">
          <span>
            Field <strong className="text-accent-text">{stats.field}</strong>
          </span>
          <span>
            Count <strong className="text-foreground">{stats.count}</strong>
          </span>
          <span>
            Distinct <strong className="text-foreground">{stats.distinct_count}</strong>
          </span>
          {stats.min !== null && stats.min !== undefined && (
            <span>
              Min <strong className="text-foreground">{stats.min.toFixed(2)}</strong>
            </span>
          )}
          {stats.max !== null && stats.max !== undefined && (
            <span>
              Max <strong className="text-foreground">{stats.max.toFixed(2)}</strong>
            </span>
          )}
          {stats.mean !== null && stats.mean !== undefined && (
            <span>
              Mean <strong className="text-foreground">{stats.mean.toFixed(2)}</strong>
            </span>
          )}
          {stats.median !== null && stats.median !== undefined && (
            <span>
              Median <strong className="text-foreground">{stats.median.toFixed(2)}</strong>
            </span>
          )}
          {stats.sum !== null && stats.sum !== undefined && (
            <span>
              Sum <strong className="text-foreground">{stats.sum.toFixed(2)}</strong>
            </span>
          )}
        </div>
      )}

      {/* Virtualized Data Table */}
      <div ref={scrollContainerRef} className="flex-1 overflow-auto">
        {!activeLayer ? (
          <div className="flex h-full items-center justify-center text-xs text-muted-foreground">
            Select a vector layer to inspect its attribute table.
          </div>
        ) : loading && !data ? (
          <div className="flex h-full items-center justify-center gap-2 text-xs text-muted-foreground">
            <Loader2 className="h-3.5 w-3.5 animate-spin text-accent-text" />
            <span>Loading attributes...</span>
          </div>
        ) : rows.length === 0 ? (
          <div className="flex h-full items-center justify-center text-xs text-muted-foreground">
            No matching feature attributes.
          </div>
        ) : (
          <div style={{ minWidth: `${Math.max(540, columns.length * 145 + 120)}px` }} role="grid">
            {/* Sticky Header */}
            <div
              role="row"
              className="sticky top-0 z-10 flex border-b border-border-strong bg-background text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground"
            >
              <div role="columnheader" className="w-12 shrink-0 border-r border-border px-2.5 py-2">#</div>
              <div role="columnheader" className="w-24 shrink-0 border-r border-border px-2.5 py-2">Geometry</div>
              {columns.map((col) => {
                const ariaSort =
                  sortBy === col.name
                    ? sortDir === "asc"
                      ? "ascending"
                      : "descending"
                    : "none";
                return (
                  <div
                    key={col.name}
                    role="columnheader"
                    aria-sort={ariaSort}
                    className="flex min-w-[140px] flex-1 border-r border-border"
                  >
                    <button
                      type="button"
                      onClick={() => handleSort(col.name)}
                      className="flex w-full items-center gap-1 px-2.5 py-2 text-left hover:bg-surface-raised hover:text-foreground cursor-pointer"
                    >
                      <span className="truncate">{col.name}</span>
                      {sortBy === col.name &&
                        (sortDir === "asc" ? (
                          <ArrowUp className="h-3 w-3 shrink-0 text-accent-text" />
                        ) : (
                          <ArrowDown className="h-3 w-3 shrink-0 text-accent-text" />
                        ))}
                    </button>
                  </div>
                );
              })}
            </div>

            {/* Virtualized Rows */}
            <div style={{ height: `${virtualizer.getTotalSize()}px`, position: "relative" }}>
              {virtualizer.getVirtualItems().map((vRow) => {
                const row = rows[vRow.index];
                const isSelected = activeFeatureIndex === row.index;
                return (
                  <div
                    key={row.index}
                    role="row"
                    tabIndex={0}
                    data-row-index={row.index}
                    onClick={() => handleRowClick(row)}
                    onKeyDown={(e) => {
                      if (e.target !== e.currentTarget) return;
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        handleRowClick(row);
                      }
                    }}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      height: `${vRow.size}px`,
                      transform: `translateY(${vRow.start}px)`,
                    }}
                    className={`flex items-center border-b border-border/60 text-xs transition-colors cursor-pointer ${
                      isSelected ? "bg-accent text-foreground" : "hover:bg-surface-hover/60"
                    }`}
                  >
                    <div role="gridcell" className="w-12 shrink-0 border-r border-border/50 px-2.5 font-mono text-[0.6875rem] text-muted-foreground">
                      {row.index + 1}
                    </div>
                    <div role="gridcell" className="w-24 shrink-0 truncate border-r border-border/50 px-2.5 font-mono text-[0.6875rem] text-muted-foreground">
                      {row.geom_type}
                    </div>
                    {columns.map((col) => {
                      const val = row.properties[col.name];
                      const display = val === null || val === undefined ? "—" : String(val);
                      const isEditing =
                        editingCell?.rowIndex === row.index && editingCell.column === col.name;

                      const beginEdit = (e: React.SyntheticEvent) => {
                        e.stopPropagation();
                        setEditingCell({
                          rowIndex: row.index,
                          column: col.name,
                          value: val === null || val === undefined ? "" : String(val),
                          rowProps: row.properties,
                        });
                      };

                      return (
                        <div
                          key={col.name}
                          role="gridcell"
                          onDoubleClick={beginEdit}
                          className="group flex min-w-[140px] flex-1 items-center justify-between gap-1 truncate border-r border-border/50 px-2.5"
                          title="Double-click or press Edit to modify"
                        >
                          {isEditing ? (
                            <div
                              className="flex w-full items-center gap-1"
                              onClick={(e) => e.stopPropagation()}
                            >
                              <input
                                autoFocus
                                value={editingCell.value}
                                onChange={(e) =>
                                  setEditingCell({ ...editingCell, value: e.target.value })
                                }
                                onKeyDown={(e) => {
                                  if (e.key === "Enter") void handleSaveEdit();
                                  if (e.key === "Escape") setEditingCell(null);
                                }}
                                aria-label={`Value for ${col.name}`}
                                className="h-6 w-full rounded border border-accent-glow bg-background px-1.5 text-xs outline-none"
                              />
                              <button
                                type="button"
                                onClick={() => void handleSaveEdit()}
                                aria-label="Save cell"
                                className="text-success cursor-pointer"
                              >
                                <Check className="h-3.5 w-3.5" />
                              </button>
                              <button
                                type="button"
                                onClick={() => setEditingCell(null)}
                                aria-label="Cancel edit"
                                className="text-muted-foreground cursor-pointer"
                              >
                                <X className="h-3.5 w-3.5" />
                              </button>
                            </div>
                          ) : (
                            <>
                              <span className="truncate font-mono text-[0.6875rem]">{display}</span>
                              <button
                                type="button"
                                onClick={beginEdit}
                                aria-label={`Edit ${col.name} on row ${row.index + 1}`}
                                className="rounded p-0.5 text-muted-foreground opacity-0 transition-opacity hover:bg-surface-raised hover:text-foreground focus-visible:opacity-100 group-hover:opacity-80 cursor-pointer"
                              >
                                <Pencil className="h-3 w-3 shrink-0" />
                              </button>
                            </>
                          )}
                        </div>
                      );
                    })}
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </section>
  );
}
