import * as React from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Database,
  Download,
  History,
  Layers,
  Mountain,
  Play,
  RefreshCw,
  Table2,
} from "lucide-react";
import { toast } from "sonner";
import { api } from "@/api/client";
import type { SqlQueryResult } from "@/api/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/input";
import { downloadTextFile, formatBytes } from "@/lib/utils";
import { useGeoStore } from "@/store/useGeoStore";

const SQL_TEMPLATES = [
  {
    label: "Datasets",
    sql: "SELECT id, name, format, feature_count, created_at FROM datasets ORDER BY created_at DESC;",
  },
  {
    label: "Layers",
    sql: "SELECT id, name, is_visible, opacity, z_index FROM layers ORDER BY z_index DESC;",
  },
  {
    label: "Calculations",
    sql: "SELECT id, tool_name, execution_time_ms, created_at FROM calculations ORDER BY created_at DESC LIMIT 25;",
  },
  {
    label: "Rasters",
    sql: "SELECT id, name, width, height, cell_size_m, created_at FROM rasters ORDER BY created_at DESC;",
  },
  {
    label: "Schema",
    sql: "SELECT name, type FROM sqlite_master WHERE type = 'table' ORDER BY name;",
  },
];

const SCHEMA_TABLES = [
  { name: "datasets", cols: ["id", "name", "format", "feature_count", "geom_types", "created_at"] },
  { name: "layers", cols: ["id", "dataset_id", "name", "is_visible", "opacity", "z_index"] },
  { name: "rasters", cols: ["id", "name", "width", "height", "cell_size_m", "nodata"] },
  { name: "calculations", cols: ["id", "tab_id", "tool_name", "execution_time_ms", "created_at"] },
  { name: "bookmarks", cols: ["id", "name", "center_lat", "center_lng", "zoom"] },
  { name: "settings", cols: ["key", "value_json", "updated_at"] },
];

export function DatabaseStudio() {
  const stats = useGeoStore((s) => s.stats);
  const datasets = useGeoStore((s) => s.datasets);
  const rasters = useGeoStore((s) => s.rasters);
  const refreshStats = useGeoStore((s) => s.refreshStats);

  const [sql, setSql] = React.useState(SQL_TEMPLATES[0].sql);
  const [result, setResult] = React.useState<SqlQueryResult | null>(null);
  const [history, setHistory] = React.useState<string[]>([]);
  const [running, setRunning] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);
  const [sidebarOpen, setSidebarOpen] = React.useState(false);
  const [pendingTemplate, setPendingTemplate] = React.useState<{ label: string; sql: string } | null>(null);

  const scrollRef = React.useRef<HTMLDivElement>(null);

  const isCustomSql = React.useMemo(() => {
    const trimmed = sql.trim();
    if (!trimmed) return false;
    return !SQL_TEMPLATES.some((t) => t.sql.trim() === trimmed);
  }, [sql]);

  const applyTemplate = (label: string, nextSql: string) => {
    if (sql.trim() === nextSql.trim()) return;
    if (isCustomSql) {
      setPendingTemplate({ label, sql: nextSql });
      return;
    }
    setPendingTemplate(null);
    setSql(nextSql);
    setError(null);
  };

  React.useEffect(() => {
    void refreshStats();
  }, [refreshStats]);

  const execute = async (overrideSql?: string) => {
    const query = (overrideSql ?? sql).trim();
    if (!query || running) return;
    setRunning(true);
    setError(null);
    try {
      const res = await api.executeSqlQuery(query);
      setResult(res);
      setHistory((prev) => [query, ...prev.filter((q) => q !== query)].slice(0, 10));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setResult(null);
    } finally {
      setRunning(false);
    }
  };

  const rows = result?.rows ?? [];
  const columns = result?.columns ?? [];

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 28,
    overscan: 12,
  });

  const exportCsv = () => {
    if (!result || columns.length === 0) return;
    const esc = (v: unknown) => `"${String(v ?? "").replace(/"/g, '""')}"`;
    const csv = [
      columns.map(esc).join(","),
      ...rows.map((r) => columns.map((_, i) => esc(r[i])).join(",")),
    ].join("\n");
    downloadTextFile("geoviz_query.csv", csv, "text/csv;charset=utf-8");
    toast.success(`Exported ${rows.length} SQL rows to CSV`);
  };

  const exportJson = () => {
    if (!result) return;
    const objects = rows.map((r) =>
      Object.fromEntries(columns.map((c, i) => [c, r[i] ?? null])),
    );
    downloadTextFile("geoviz_query.json", JSON.stringify(objects, null, 2), "application/json");
    toast.success(`Exported ${rows.length} SQL rows to JSON`);
  };

  return (
    <section
      aria-label="SQL and Database Studio"
      className="flex h-full w-full flex-1 flex-col lg:flex-row overflow-hidden bg-background"
    >
      {/* Below 1024px: collapsible bar for Storage & Schema sidebar */}
      <div className="flex shrink-0 items-center justify-between border-b border-border bg-card px-3 py-2 lg:hidden">
        <button
          type="button"
          onClick={() => setSidebarOpen((prev) => !prev)}
          aria-expanded={sidebarOpen}
          aria-controls="db-schema-sidebar"
          className="flex items-center gap-1.5 text-xs font-semibold text-foreground cursor-pointer"
        >
          {sidebarOpen ? (
            <ChevronDown className="h-3.5 w-3.5 text-muted-foreground" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5 text-muted-foreground" />
          )}
          <Database className="h-3.5 w-3.5 text-accent-text" />
          <span>Storage &amp; Schema</span>
          <span className="font-mono text-[0.6875rem] font-normal text-muted-foreground">
            ({stats ? formatBytes(stats.db_size_bytes) : "—"} · {datasets.length} datasets)
          </span>
        </button>
        <Button
          variant="ghost"
          size="icon-xs"
          onClick={() => void refreshStats()}
          title="Refresh stats"
          aria-label="Refresh database stats"
        >
          <RefreshCw className="h-3 w-3" />
        </Button>
      </div>

      {/* Left: Live SQLite Catalog & Schema Browser */}
      <aside
        id="db-schema-sidebar"
        className={`${
          sidebarOpen ? "flex max-h-[45vh] border-b lg:max-h-none lg:border-b-0" : "hidden lg:flex"
        } w-full lg:w-[290px] shrink-0 flex-col lg:border-r border-border bg-card overflow-y-auto p-3 space-y-3`}
      >
        <div className="hidden lg:flex items-center justify-between">
          <div className="flex items-center gap-1.5 text-xs font-semibold text-foreground">
            <Database className="h-3.5 w-3.5 text-accent-text" />
            <span>SQLite Storage</span>
          </div>
          <Button
            variant="ghost"
            size="icon-xs"
            onClick={() => void refreshStats()}
            title="Refresh stats"
            aria-label="Refresh database stats"
          >
            <RefreshCw className="h-3 w-3" />
          </Button>
        </div>

        {/* Live Metrics Card */}
        <div className="rounded-lg border border-border bg-surface-raised p-2.5 space-y-1.5 text-[0.6875rem]">
          <StatRow label="Database Size" value={stats ? formatBytes(stats.db_size_bytes) : "—"} accent />
          <StatRow label="Datasets" value={stats ? String(stats.dataset_count) : String(datasets.length)} />
          <StatRow label="Layers" value={stats ? String(stats.layer_count) : "—"} />
          <StatRow label="Rasters" value={stats?.raster_count !== undefined ? String(stats.raster_count) : String(rasters.length)} />
          <StatRow label="Logged Runs" value={stats ? String(stats.calculation_count) : "—"} />
          <div className="flex items-center justify-between pt-0.5">
            <span className="text-muted-foreground">Journal Mode</span>
            <Badge variant={stats?.wal_mode === false ? "warning" : "success"}>
              {stats?.wal_mode === false ? "DELETE" : "WAL"}
            </Badge>
          </div>
        </div>

        {/* Schema Tables */}
        <div className="space-y-1.5">
          <span className="text-[0.6875rem] font-semibold uppercase tracking-wider text-muted-foreground">
            Tables &amp; Columns
          </span>
          {SCHEMA_TABLES.map((tbl) => (
            <div
              key={tbl.name}
              className="rounded-md border border-border bg-surface-raised/60 p-2"
            >
              <button
                type="button"
                onClick={() => applyTemplate(tbl.name, `SELECT * FROM ${tbl.name} LIMIT 100;`)}
                className="flex w-full items-center gap-1.5 text-left font-mono text-[0.6875rem] font-semibold text-foreground hover:text-accent-text cursor-pointer"
              >
                <Table2 className="h-3 w-3 text-accent-text" />
                {tbl.name}
              </button>
              <div className="mt-1 flex flex-wrap gap-1">
                {tbl.cols.map((col) => (
                  <button
                    key={col}
                    type="button"
                    onClick={() => {
                      setPendingTemplate(null);
                      setSql((prev) => `${prev}${prev.endsWith(" ") ? "" : " "}${col}`);
                    }}
                    className="rounded bg-background px-1.5 py-0.5 font-mono text-[0.6875rem] text-muted-foreground hover:text-foreground cursor-pointer"
                  >
                    {col}
                  </button>
                ))}
              </div>
            </div>
          ))}
        </div>

        {/* Stored Datasets Quick Inspect */}
        <div className="space-y-1.5">
          <span className="flex items-center gap-1 text-[0.6875rem] font-semibold uppercase tracking-wider text-muted-foreground">
            <Layers className="h-3 w-3" />
            Stored Datasets ({datasets.length})
          </span>
          {datasets.length === 0 ? (
            <p className="text-[0.6875rem] text-muted-foreground">No datasets stored.</p>
          ) : (
            datasets.map((ds) => (
              <div
                key={ds.id}
                className="flex items-center justify-between gap-2 rounded-md border border-border bg-surface-raised px-2 py-1.5"
              >
                <div className="min-w-0">
                  <div className="truncate text-[0.6875rem] font-medium text-foreground">{ds.name}</div>
                  <div className="font-mono text-[0.6875rem] text-muted-foreground">
                    {ds.feature_count.toLocaleString()} features · {ds.format}
                  </div>
                </div>
                <Button
                  variant="ghost"
                  size="xs"
                  onClick={() => {
                    const safeId = ds.id.replace(/'/g, "");
                    const q = `SELECT id, name, format, feature_count, geom_types, created_at FROM datasets WHERE id = '${safeId}';`;
                    setPendingTemplate(null);
                    setSql(q);
                    void execute(q);
                  }}
                >
                  Inspect
                </Button>
              </div>
            ))
          )}
        </div>

        {rasters.length > 0 && (
          <div className="space-y-1">
            <span className="flex items-center gap-1 text-[0.6875rem] font-semibold uppercase tracking-wider text-muted-foreground">
              <Mountain className="h-3 w-3" />
              Stored Rasters ({rasters.length})
            </span>
            {rasters.map((r) => (
              <div
                key={r.id}
                className="rounded-md border border-border bg-surface-raised px-2 py-1.5 text-[0.6875rem]"
              >
                <div className="truncate font-medium text-foreground">{r.name}</div>
                <div className="font-mono text-[0.6875rem] text-muted-foreground">
                  {r.width}×{r.height} · {r.cell_size_m.toFixed(0)} m
                </div>
              </div>
            ))}
          </div>
        )}
      </aside>

      {/* Right: Read-Only SQL Console & Virtualized Results */}
      <div className="flex min-w-0 flex-1 flex-col overflow-hidden p-4 gap-3">
        <header className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <h2 className="text-sm font-semibold text-foreground">SQL Read-Only Console</h2>
            <Badge variant="secondary">SELECT / EXPLAIN · 5,000 row cap</Badge>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            {SQL_TEMPLATES.map((tpl) => (
              <Button
                key={tpl.label}
                variant="secondary"
                size="xs"
                onClick={() => applyTemplate(tpl.label, tpl.sql)}
              >
                {tpl.label}
              </Button>
            ))}
            <Button size="sm" disabled={running || !sql.trim()} onClick={() => void execute()}>
              <Play className="h-3.5 w-3.5" />
              {running ? "Running..." : "Execute"}
            </Button>
          </div>
        </header>

        {pendingTemplate && (
          <div
            role="alert"
            className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-warning/40 bg-warning-bg px-3 py-2 text-xs text-warning"
          >
            <span>
              Replace your custom SQL query with the <strong>{pendingTemplate.label}</strong> template?
            </span>
            <div className="flex items-center gap-1.5">
              <Button
                size="xs"
                variant="destructive"
                onClick={() => {
                  setSql(pendingTemplate.sql);
                  setPendingTemplate(null);
                  setError(null);
                }}
              >
                Replace
              </Button>
              <Button
                size="xs"
                variant="secondary"
                onClick={() => setPendingTemplate(null)}
              >
                Cancel
              </Button>
            </div>
          </div>
        )}

        <Textarea
          value={sql}
          onChange={(e) => {
            setSql(e.target.value);
            if (pendingTemplate) setPendingTemplate(null);
          }}
          onKeyDown={(e) => {
            if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
              e.preventDefault();
              void execute();
            }
          }}
          rows={4}
          className="font-mono text-xs text-foreground"
          placeholder="SELECT * FROM datasets LIMIT 50;  (Ctrl+Enter to run)"
          aria-label="SQL query editor"
        />

        {history.length > 1 && (
          <div className="flex items-center gap-1.5 overflow-x-auto text-[0.6875rem]">
            <History className="h-3 w-3 shrink-0 text-muted-foreground" />
            {history.slice(0, 5).map((q, idx) => (
              <button
                key={idx}
                type="button"
                onClick={() => {
                  setPendingTemplate(null);
                  setSql(q);
                }}
                className="max-w-[220px] truncate rounded border border-border bg-card px-2 py-0.5 font-mono text-muted-foreground hover:text-foreground cursor-pointer"
              >
                {q}
              </button>
            ))}
          </div>
        )}

        {error && (
          <div
            role="alert"
            className="flex items-center gap-2 rounded-md border border-destructive/40 bg-destructive-bg px-3 py-2 font-mono text-[0.6875rem] text-destructive"
          >
            <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
            <span>{error}</span>
          </div>
        )}

        {!result && !error && (
          <div className="flex flex-1 flex-col items-center justify-center rounded-lg border border-dashed border-border bg-card/40 p-8 text-center">
            <Table2 className="mb-2.5 h-7 w-7 text-muted-foreground" />
            <p className="text-sm font-medium text-foreground">Run a query to inspect results</p>
            <p className="mt-1 max-w-md text-xs text-muted-foreground">
              Click <strong>Execute</strong> or press <kbd className="rounded border border-border bg-surface-raised px-1 py-0.5 font-mono text-[0.6875rem] text-foreground">Ctrl+Enter</kbd> to run the query above, or pick a template or table from the schema browser.
            </p>
          </div>
        )}

        {result && (
          <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-hidden">
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
              <div className="flex items-center gap-2 font-mono text-[0.6875rem] text-muted-foreground">
                <span>
                  <strong className="text-foreground">{result.row_count.toLocaleString()}</strong> rows
                </span>
                <span>·</span>
                <span>
                  <strong className="text-accent-text">{result.execution_time_ms} ms</strong>
                </span>
                {result.truncated && <Badge variant="warning">Truncated at row cap</Badge>}
              </div>

              <div className="flex items-center gap-1.5">
                <Button variant="secondary" size="xs" onClick={exportCsv}>
                  <Download className="h-3 w-3" />
                  CSV
                </Button>
                <Button variant="secondary" size="xs" onClick={exportJson}>
                  <Download className="h-3 w-3" />
                  JSON
                </Button>
              </div>
            </div>

            <div
              ref={scrollRef}
              className="flex-1 overflow-auto rounded-lg border border-border bg-card"
            >
              <div style={{ minWidth: `${Math.max(480, columns.length * 150)}px` }}>
                <div className="sticky top-0 z-10 flex border-b border-border-strong bg-surface-raised text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground">
                  {columns.map((c) => (
                    <div
                      key={c}
                      className="min-w-[140px] flex-1 truncate border-r border-border px-2.5 py-2"
                    >
                      {c}
                    </div>
                  ))}
                </div>

                <div style={{ height: `${virtualizer.getTotalSize()}px`, position: "relative" }}>
                  {virtualizer.getVirtualItems().map((vRow) => {
                    const row = rows[vRow.index];
                    return (
                      <div
                        key={vRow.index}
                        style={{
                          position: "absolute",
                          top: 0,
                          left: 0,
                          width: "100%",
                          height: `${vRow.size}px`,
                          transform: `translateY(${vRow.start}px)`,
                        }}
                        className="flex items-center border-b border-border/50 font-mono text-[0.6875rem] hover:bg-surface-hover/50"
                      >
                        {columns.map((_, colIdx) => {
                          const cell = row[colIdx];
                          const text =
                            cell === null || cell === undefined
                              ? "NULL"
                              : typeof cell === "object"
                                ? JSON.stringify(cell)
                                : String(cell);
                          return (
                            <div
                              key={colIdx}
                              className={`min-w-[140px] flex-1 truncate border-r border-border/40 px-2.5 ${
                                cell === null || cell === undefined
                                  ? "italic text-muted-foreground"
                                  : "text-foreground"
                              }`}
                              title={text}
                            >
                              {text}
                            </div>
                          );
                        })}
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          </div>
        )}
      </div>
    </section>
  );
}

function StatRow({ label, value, accent }: { label: string; value: string; accent?: boolean }) {
  return (
    <div className="flex items-center justify-between">
      <span className="text-muted-foreground">{label}</span>
      <span className={`font-mono font-semibold ${accent ? "text-accent-text" : "text-foreground"}`}>
        {value}
      </span>
    </div>
  );
}
