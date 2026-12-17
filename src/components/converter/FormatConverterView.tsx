import * as React from "react";
import {
  AlertTriangle,
  ArrowLeftRight,
  Copy,
  Download,
  Eraser,
  FileUp,
  Zap,
} from "lucide-react";
import { toast } from "sonner";
import { api } from "@/api/client";
import type { ConvertFormatResult } from "@/api/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeSelect, Textarea } from "@/components/ui/input";
import { downloadTextFile, formatBytes, sanitizeFilename } from "@/lib/utils";

type SupportedFormat = "geojson" | "wkt" | "csv" | "kml" | "gpx";

const FORMATS: { key: SupportedFormat; label: string; ext: string; mime: string }[] = [
  { key: "geojson", label: "GeoJSON (.geojson)", ext: "geojson", mime: "application/geo+json" },
  { key: "wkt", label: "WKT (Well-Known Text)", ext: "wkt", mime: "text/plain;charset=utf-8" },
  { key: "csv", label: "CSV Table (.csv)", ext: "csv", mime: "text/csv;charset=utf-8" },
  { key: "kml", label: "KML (.kml)", ext: "kml", mime: "application/vnd.google-earth.kml+xml" },
  { key: "gpx", label: "GPX Track (.gpx)", ext: "gpx", mime: "application/gpx+xml" },
];

export function FormatConverterView() {
  const [sourceFormat, setSourceFormat] = React.useState<SupportedFormat>("geojson");
  const [targetFormat, setTargetFormat] = React.useState<SupportedFormat>("csv");
  const [sourceText, setSourceText] = React.useState("");
  const [uploadedName, setUploadedName] = React.useState<string | null>(null);
  const [uploadedSize, setUploadedSize] = React.useState<number | null>(null);
  const [result, setResult] = React.useState<ConvertFormatResult | null>(null);
  const [converting, setConverting] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);
  const fileInputId = React.useId();

  const handleFile = async (file: File | undefined) => {
    if (!file) return;
    setError(null);
    const text = await file.text();
    setSourceText(text);
    setUploadedName(file.name);
    setUploadedSize(file.size);
    setResult(null);

    const ext = file.name.split(".").pop()?.toLowerCase();
    if (ext === "csv") {
      setSourceFormat("csv");
      if (targetFormat === "csv") setTargetFormat("geojson");
    } else if (ext === "wkt") {
      setSourceFormat("wkt");
      if (targetFormat === "wkt") setTargetFormat("geojson");
    } else if (ext === "kml") {
      setSourceFormat("kml");
      if (targetFormat === "kml") setTargetFormat("geojson");
    } else if (ext === "gpx") {
      setSourceFormat("gpx");
      if (targetFormat === "gpx") setTargetFormat("geojson");
    } else {
      setSourceFormat("geojson");
      if (targetFormat === "geojson") setTargetFormat("csv");
    }
  };

  const handleSwap = () => {
    const prevSource = sourceFormat;
    const prevTarget = targetFormat;
    setSourceFormat(prevTarget);
    setTargetFormat(prevSource);
    if (result?.output) {
      setSourceText(result.output);
      setResult(null);
      setUploadedName(null);
      setUploadedSize(null);
    }
    setError(null);
  };

  const handleConvert = async () => {
    if (!sourceText.trim() || sourceFormat === targetFormat) return;
    setConverting(true);
    setError(null);
    try {
      const res = await api.convertFormat(sourceFormat, targetFormat, sourceText);
      setResult(res);
      toast.success(
        `Converted ${res.feature_count} feature(s) (${sourceFormat.toUpperCase()} → ${targetFormat.toUpperCase()})`,
      );
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setError(msg);
      setResult(null);
    } finally {
      setConverting(false);
    }
  };

  const handleCopy = async () => {
    if (!result?.output) return;
    try {
      await navigator.clipboard.writeText(result.output);
      toast.success("Converted output copied");
    } catch {
      toast.error("Clipboard unavailable");
    }
  };

  const handleDownload = () => {
    if (!result?.output) return;
    const fmt = FORMATS.find((f) => f.key === targetFormat) ?? FORMATS[0];
    const stem = uploadedName ? uploadedName.replace(/\.[^.]+$/, "") : "converted";
    downloadTextFile(`${sanitizeFilename(stem)}.${fmt.ext}`, result.output, fmt.mime);
    toast.success(`Downloaded ${stem}.${fmt.ext}`);
  };

  return (
    <section
      aria-label="Format Converter"
      className="bg-dot-grid flex h-full w-full flex-1 flex-col overflow-y-auto p-5"
    >
      <div className="mx-auto flex w-full max-w-5xl flex-col gap-4">
        <header className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-base font-semibold tracking-tight text-foreground">
              Format Converter
            </h2>
            <p className="text-xs text-muted-foreground">
              Bidirectional conversion across GeoJSON, WKT, CSV, KML, and GPX.
            </p>
          </div>
          <Button variant="secondary" size="sm" onClick={handleSwap}>
            <ArrowLeftRight className="h-3.5 w-3.5" />
            Swap Direction
          </Button>
        </header>

        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          {/* Source Card */}
          <div className="flex flex-col gap-3 rounded-xl border border-border bg-card p-4 shadow-sm">
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs font-semibold text-foreground">Source</span>
              <NativeSelect
                aria-label="Source format"
                className="w-48"
                value={sourceFormat}
                onChange={(e) => {
                  const next = e.target.value as SupportedFormat;
                  setSourceFormat(next);
                  if (next === targetFormat) {
                    setTargetFormat(next === "geojson" ? "csv" : "geojson");
                  }
                  setResult(null);
                }}
              >
                {FORMATS.map((f) => (
                  <option key={f.key} value={f.key}>
                    {f.label}
                  </option>
                ))}
              </NativeSelect>
            </div>

            <label
              htmlFor={fileInputId}
              onDragOver={(e) => e.preventDefault()}
              onDrop={(e) => {
                e.preventDefault();
                void handleFile(e.dataTransfer.files?.[0]);
              }}
              className="flex cursor-pointer items-center justify-center gap-2 rounded-lg border border-dashed border-border-strong bg-background/60 px-3 py-3 text-xs text-muted-foreground transition-colors hover:border-accent-glow hover:text-foreground focus-within:ring-2 focus-within:ring-ring focus-within:border-accent-glow"
            >
              <input
                id={fileInputId}
                type="file"
                accept=".geojson,.json,.wkt,.csv,.kml,.gpx,.txt"
                className="sr-only"
                onChange={(e) => void handleFile(e.target.files?.[0])}
                aria-label="Upload source file"
              />
              <FileUp className="h-4 w-4 text-accent-text" />
              {uploadedName ? (
                <span className="font-medium text-success">
                  {uploadedName} ({formatBytes(uploadedSize ?? 0)})
                </span>
              ) : (
                <span>Drop or click to load .geojson, .wkt, .csv, .kml, or .gpx</span>
              )}
            </label>

            <Textarea
              value={sourceText}
              onChange={(e) => {
                setSourceText(e.target.value);
                setError(null);
              }}
              rows={11}
              className="font-mono text-xs"
              placeholder="Paste source spatial content here..."
              aria-label="Source content"
            />

            <div className="flex items-center justify-between">
              <Button
                variant="ghost"
                size="xs"
                onClick={() => {
                  setSourceText("");
                  setUploadedName(null);
                  setUploadedSize(null);
                  setResult(null);
                  setError(null);
                }}
              >
                <Eraser className="h-3.5 w-3.5" />
                Clear
              </Button>
              <span className="font-mono text-[0.6875rem] text-muted-foreground">
                {sourceText.length.toLocaleString()} chars
              </span>
            </div>
          </div>

          {/* Target Card */}
          <div className="flex flex-col gap-3 rounded-xl border border-border bg-card p-4 shadow-sm">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <span className="text-xs font-semibold text-foreground">Target</span>
                {result && (
                  <Badge variant="success">
                    {result.feature_count.toLocaleString()} features
                  </Badge>
                )}
              </div>
              <NativeSelect
                aria-label="Target format"
                className="w-48"
                value={targetFormat}
                onChange={(e) => {
                  const next = e.target.value as SupportedFormat;
                  setTargetFormat(next);
                  if (next === sourceFormat) {
                    setSourceFormat(next === "geojson" ? "csv" : "geojson");
                  }
                  setResult(null);
                }}
              >
                {FORMATS.map((f) => (
                  <option key={f.key} value={f.key}>
                    {f.label}
                  </option>
                ))}
              </NativeSelect>
            </div>

            {result && result.warnings.length > 0 && (
              <div className="rounded-md border border-warning/40 bg-warning-bg px-2.5 py-1.5 text-[0.6875rem] text-warning">
                {result.warnings.join(" · ")}
              </div>
            )}

            <Textarea
              readOnly
              value={result?.output ?? ""}
              rows={13}
              className="flex-1 font-mono text-xs"
              placeholder="Converted output will appear here..."
              aria-label="Converted output"
            />

            {error && (
              <div
                role="alert"
                className="flex items-center gap-2 rounded-lg border border-destructive/40 bg-destructive-bg px-3 py-2 font-mono text-xs text-destructive"
              >
                <AlertTriangle className="h-4 w-4 shrink-0" />
                <span>{error}</span>
              </div>
            )}

            <div className="flex items-center gap-2">
              <Button
                className="flex-1"
                disabled={converting || !sourceText.trim() || sourceFormat === targetFormat}
                onClick={() => void handleConvert()}
              >
                <Zap className="h-3.5 w-3.5" />
                {converting
                  ? "Converting..."
                  : `Convert ${sourceFormat.toUpperCase()} → ${targetFormat.toUpperCase()}`}
              </Button>
              <Button
                variant="secondary"
                size="default"
                disabled={!result?.output}
                onClick={() => void handleCopy()}
              >
                <Copy className="h-3.5 w-3.5" />
                Copy
              </Button>
              <Button
                variant="secondary"
                size="default"
                disabled={!result?.output}
                onClick={handleDownload}
              >
                <Download className="h-3.5 w-3.5" />
                Download
              </Button>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
