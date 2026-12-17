import * as React from "react";
import gsap from "gsap";
import { useGSAP } from "@gsap/react";
import {
  Activity,
  Check,
  CheckCircle2,
  Copy,
  Download,
  Layers,
  Map as MapIcon,
  Trash2,
} from "lucide-react";
import { toast } from "sonner";
import type { CalculationRun, StructuredMetric } from "@/api/types";
import { SpotlightCard } from "@/components/aceternity/SpotlightCard";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { TOOL_BY_KEY } from "@/lib/toolCatalog";
import { cn, downloadTextFile, formatRelativeTime, sanitizeFilename } from "@/lib/utils";
import type { TabRunOutput } from "@/store/useGeoStore";

gsap.registerPlugin(useGSAP);

interface TelemetryPanelProps {
  output: TabRunOutput | null;
  recentRuns: CalculationRun[];
  maxPreviewRows: number;
  animationsOff: boolean;
  onAddToMap: () => Promise<void>;
  onClearHistory: () => Promise<void>;
  className?: string;
}

/** Strips duplicate trailing "(unit)" or repeated words from metric headers. */
export function cleanMetricHeader(label: string, unit?: string | null): {
  title: string;
  unitBadge: string | null;
} {
  let title = label.trim();
  let unitBadge = unit?.trim() || null;

  const parenMatch = title.match(/\s*\(([^)]+)\)\s*$/);
  if (parenMatch) {
    if (!unitBadge) unitBadge = parenMatch[1].trim();
    title = title.slice(0, parenMatch.index).trim();
  }

  // Collapse adjacent duplicate words (e.g. "Total Buffered Area Area")
  title = title.replace(/\b(\w+)\s+\1\b/gi, "$1").trim();

  return { title, unitBadge };
}

function buildFallbackMetrics(summary: Record<string, unknown> | undefined): StructuredMetric[] {
  if (!summary || typeof summary !== "object") return [];
  const entries: StructuredMetric[] = [];
  for (const [key, val] of Object.entries(summary)) {
    if (entries.length >= 12) break;
    if (val === null || val === undefined || typeof val === "object") continue;
    const rawNum = typeof val === "number" ? val : null;
    const label = key
      .split("_")
      .map((w) => (w.length > 0 ? w[0].toUpperCase() + w.slice(1) : w))
      .join(" ");
    const formatted =
      rawNum !== null
        ? Math.abs(rawNum) >= 1000
          ? rawNum.toLocaleString(undefined, { maximumFractionDigits: 2 })
          : Number.isInteger(rawNum)
            ? String(rawNum)
            : rawNum.toFixed(4)
        : String(val);
    entries.push({ key, label, formatted_value: formatted, raw_value: rawNum });
  }
  return entries;
}

export function TelemetryPanel({
  output,
  recentRuns,
  maxPreviewRows,
  animationsOff,
  onAddToMap,
  onClearHistory,
  className,
}: TelemetryPanelProps) {
  const containerRef = React.useRef<HTMLDivElement>(null);
  const lastAnimatedKeyRef = React.useRef<string | null>(null);
  const [adding, setAdding] = React.useState(false);
  const [confirmingClear, setConfirmingClear] = React.useState(false);

  React.useEffect(() => {
    if (!confirmingClear) return;
    const timer = window.setTimeout(() => setConfirmingClear(false), 5000);
    return () => window.clearTimeout(timer);
  }, [confirmingClear]);

  const result = output?.result ?? null;
  const resultAnimKey = result
    ? `${result.run_id ?? ""}:${result.layer_name}:${result.feature_count}:${result.execution_time_ms}`
    : null;
  const metrics: StructuredMetric[] = React.useMemo(() => {
    if (!result) return [];
    if (result.structured_metrics && result.structured_metrics.length > 0) {
      return result.structured_metrics;
    }
    return buildFallbackMetrics(result.summary_metrics);
  }, [result]);

  // GSAP KPI counter roll-up on new analysis result (runs in layout effect to prevent flash)
  useGSAP(
    () => {
      if (!result || animationsOff || !resultAnimKey) return;
      if (lastAnimatedKeyRef.current === resultAnimKey) return;
      lastAnimatedKeyRef.current = resultAnimKey;

      const counters = containerRef.current?.querySelectorAll<HTMLElement>("[data-gsap-count]");
      counters?.forEach((el) => {
        const target = Number(el.dataset.gsapCount);
        if (!Number.isFinite(target) || target <= 0) return;
        const decimals = el.dataset.gsapDecimals ? Number(el.dataset.gsapDecimals) : 0;
        const suffix = el.dataset.gsapSuffix ?? "";
        const obj = { val: 0 };
        el.textContent = (decimals > 0 ? (0).toFixed(decimals) : "0") + suffix;
        gsap.to(obj, {
          val: target,
          duration: 0.45,
          ease: "power2.out",
          onUpdate: () => {
            el.textContent =
              (decimals > 0
                ? obj.val.toFixed(decimals)
                : Math.round(obj.val).toLocaleString()) + suffix;
          },
          onComplete: () => {
            el.textContent =
              (decimals > 0 ? target.toFixed(decimals) : target.toLocaleString()) + suffix;
          },
        });
      });
    },
    { scope: containerRef, dependencies: [resultAnimKey, animationsOff] },
  );

  // Compact preview rows parsed safely (bounded by maxPreviewRows)
  const preview = React.useMemo(() => {
    if (!result?.output_geojson) return { columns: [] as string[], rows: [] as Record<string, unknown>[] };
    try {
      const parsed = JSON.parse(result.output_geojson) as {
        features?: { properties?: Record<string, unknown> | null }[];
      };
      const feats = parsed.features ?? [];
      const cap = Math.min(maxPreviewRows, feats.length);
      const colSet = new Set<string>();
      const rows: Record<string, unknown>[] = [];
      for (let i = 0; i < cap; i++) {
        const props = feats[i]?.properties ?? {};
        Object.keys(props).forEach((k) => colSet.add(k));
        rows.push(props);
      }
      return { columns: Array.from(colSet).slice(0, 12), rows };
    } catch {
      return { columns: [] as string[], rows: [] as Record<string, unknown>[] };
    }
  }, [result, maxPreviewRows]);

  const handleAdd = async () => {
    setAdding(true);
    try {
      await onAddToMap();
    } finally {
      setAdding(false);
    }
  };

  const handleCopy = async () => {
    if (!result?.output_geojson) return;
    try {
      await navigator.clipboard.writeText(result.output_geojson);
      toast.success("GeoJSON copied to clipboard");
    } catch {
      toast.error("Clipboard unavailable");
    }
  };

  const handleDownload = () => {
    if (!result?.output_geojson) return;
    downloadTextFile(
      `${sanitizeFilename(result.layer_name || result.tool_name)}.geojson`,
      result.output_geojson,
      "application/geo+json",
    );
    toast.success("Downloaded GeoJSON result");
  };

  return (
    <aside
      ref={containerRef}
      aria-label="Analysis telemetry and output"
      className={cn(
        "flex w-[320px] shrink-0 flex-col border-l border-border bg-card overflow-y-auto p-3.5 space-y-3",
        className,
      )}
    >
      <div className="flex items-center justify-between border-b border-border pb-2">
        <span className="text-xs font-semibold text-foreground">Telemetry &amp; Output</span>
        {result && <Badge variant="default">{result.execution_time_ms} ms</Badge>}
      </div>

      {result ? (
        <>
          <div className="flex items-center gap-1.5 rounded-md border border-border bg-surface-raised px-2.5 py-1.5 text-[0.6875rem] text-muted-foreground">
            <Layers className="h-3.5 w-3.5 shrink-0 text-accent-text" />
            <span className="truncate">
              <strong className="text-foreground">{result.layer_name || result.tool_name}</strong> ·{" "}
              {output?.inputLabel}
            </span>
          </div>

          {/* Primary KPI Cards */}
          <div className="grid grid-cols-2 gap-2">
            <SpotlightCard className="p-2.5">
              <div className="text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground">
                Features
              </div>
              <div
                data-gsap-count={result.feature_count}
                className="mt-0.5 font-mono text-base font-bold text-accent-text"
              >
                {result.feature_count.toLocaleString()}
              </div>
            </SpotlightCard>
            <SpotlightCard className="p-2.5">
              <div className="text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground">
                Runtime
              </div>
              <div className="mt-0.5 font-mono text-base font-bold text-foreground">
                {result.execution_time_ms} ms
              </div>
            </SpotlightCard>
          </div>

          {/* Structured Backend Metrics */}
          {metrics.length > 0 && (
            <div className="grid grid-cols-2 gap-1.5">
              {metrics.map((m) => {
                const { title, unitBadge } = cleanMetricHeader(m.label, m.unit);
                return (
                  <div
                    key={m.key}
                    className="rounded-md border border-border bg-surface-raised px-2 py-1.5"
                  >
                    <div
                      title={m.label}
                      className="line-clamp-2 text-[0.6875rem] font-medium uppercase leading-tight tracking-wide text-muted-foreground"
                    >
                      {title}
                    </div>
                    <div className="mt-0.5 flex flex-wrap items-baseline gap-1 font-mono text-xs font-semibold text-foreground">
                      <span className="break-all">{m.formatted_value}</span>
                      {unitBadge && (
                        <span className="rounded bg-background px-1 py-0.2 text-[0.6875rem] font-medium text-muted-foreground">
                          {unitBadge}
                        </span>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {/* Actions */}
          <div className="space-y-1.5">
            {result.output_geojson && (
              <Button
                className="w-full"
                size="sm"
                disabled={adding || output?.addedToMap}
                onClick={() => void handleAdd()}
              >
                {output?.addedToMap ? (
                  <>
                    <Check className="h-3.5 w-3.5" />
                    Added to Map Studio
                  </>
                ) : (
                  <>
                    <MapIcon className="h-3.5 w-3.5" />
                    {adding ? "Adding Layer..." : "Add to Map & Focus"}
                  </>
                )}
              </Button>
            )}
            <div className="grid grid-cols-2 gap-1.5">
              <Button
                variant="secondary"
                size="xs"
                disabled={!result.output_geojson}
                onClick={handleDownload}
              >
                <Download className="h-3 w-3" />
                .geojson
              </Button>
              <Button
                variant="secondary"
                size="xs"
                disabled={!result.output_geojson}
                onClick={() => void handleCopy()}
              >
                <Copy className="h-3 w-3" />
                Copy
              </Button>
            </div>
          </div>

          {/* Result Attribute Preview */}
          {preview.columns.length > 0 && (
            <div className="space-y-1">
              <div className="flex justify-between font-mono text-[0.6875rem] text-muted-foreground">
                <span>Preview ({preview.rows.length} rows)</span>
                <span>{preview.columns.length} fields</span>
              </div>
              <div className="max-h-48 overflow-auto rounded-md border border-border bg-background">
                <table className="w-full border-collapse text-[0.6875rem]">
                  <thead className="sticky top-0 bg-surface-raised text-left text-[0.6875rem] uppercase text-muted-foreground">
                    <tr>
                      <th className="border-b border-border px-2 py-1">#</th>
                      {preview.columns.map((c) => (
                        <th key={c} className="border-b border-border px-2 py-1 whitespace-nowrap">
                          {c}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody className="font-mono">
                    {preview.rows.map((row, idx) => (
                      <tr key={idx} className="border-b border-border/50">
                        <td className="px-2 py-1 text-muted-foreground">{idx + 1}</td>
                        {preview.columns.map((c) => (
                          <td key={c} className="max-w-[120px] truncate px-2 py-1 text-foreground">
                            {row[c] === null || row[c] === undefined ? "—" : String(row[c])}
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}
        </>
      ) : (
        <div className="flex flex-col items-center justify-center rounded-lg border border-dashed border-border py-10 text-center">
          <Activity className="mb-2 h-6 w-6 text-muted-foreground" />
          <span className="text-xs font-medium text-foreground">Ready to Execute</span>
          <span className="mt-1 max-w-[210px] text-[0.6875rem] text-muted-foreground">
            Configure parameters and run the tool to inspect metrics and preview output.
          </span>
        </div>
      )}

      {/* Recent Runs History */}
      {recentRuns.length > 0 && (
        <div className="border-t border-border pt-3">
          <div className="mb-1.5 flex items-center justify-between gap-2">
            <span className="text-[0.6875rem] font-semibold uppercase tracking-wider text-muted-foreground">
              Recent Runs
            </span>
            {confirmingClear ? (
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => {
                    setConfirmingClear(false);
                    void onClearHistory();
                  }}
                  className="rounded border border-destructive/50 bg-destructive-bg px-1.5 py-0.5 text-[0.6875rem] font-semibold text-destructive hover:bg-destructive hover:text-destructive-foreground cursor-pointer"
                >
                  Confirm?
                </button>
                <button
                  type="button"
                  onClick={() => setConfirmingClear(false)}
                  className="rounded px-1.5 py-0.5 text-[0.6875rem] text-muted-foreground hover:text-foreground cursor-pointer"
                >
                  Cancel
                </button>
              </div>
            ) : (
              <button
                type="button"
                onClick={() => setConfirmingClear(true)}
                className="inline-flex items-center gap-1 text-[0.6875rem] text-muted-foreground hover:text-destructive cursor-pointer"
                aria-label="Clear recent runs"
              >
                <Trash2 className="h-3 w-3" />
                Clear
              </button>
            )}
          </div>
          <ul className="space-y-1">
            {recentRuns.slice(0, 8).map((run) => (
              <li
                key={run.id}
                className="flex items-center gap-1.5 rounded-md border border-border/70 bg-surface-raised px-2 py-1 text-[0.6875rem]"
              >
                <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-success" />
                <span className="truncate font-medium text-foreground">
                  {TOOL_BY_KEY[run.tool_name]?.name ?? run.tool_name.replace(/_/g, " ")}
                </span>
                <span className="ml-auto shrink-0 font-mono text-[0.6875rem] text-muted-foreground">
                  {formatRelativeTime(run.created_at)} · {run.execution_time_ms}ms
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </aside>
  );
}
