import * as React from "react";
import {
  AlertTriangle,
  Code2,
  FileUp,
  Globe,
  MapPin,
  Mountain,
  Route,
  Sparkles,
  Upload,
} from "lucide-react";
import type { SamplePreset } from "@/api/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input, NativeSelect, Textarea } from "@/components/ui/input";
import { formatBytes, readFileAsBase64 } from "@/lib/utils";
import { useGeoStore } from "@/store/useGeoStore";

type ImportTab = "file" | "paste" | "samples";

const BINARY_EXTS = new Set([".shp", ".zip", ".kmz", ".gpkg", ".tif", ".tiff"]);
const ACCEPTED_EXTS = ".geojson,.json,.shp,.zip,.kml,.kmz,.gpx,.gpkg,.tif,.tiff,.csv,.wkt";

function detectSourceFormat(filename: string): string {
  const dot = filename.lastIndexOf(".");
  const ext = dot >= 0 ? filename.slice(dot).toLowerCase() : "";
  switch (ext) {
    case ".shp":
    case ".zip":
      return "shapefile";
    case ".kml":
      return "kml";
    case ".kmz":
      return "kmz";
    case ".gpx":
      return "gpx";
    case ".gpkg":
      return "gpkg";
    case ".tif":
    case ".tiff":
      return "geotiff";
    case ".csv":
      return "csv";
    case ".wkt":
      return "wkt";
    default:
      return "geojson";
  }
}

function deriveLayerName(filename: string): string {
  const dot = filename.lastIndexOf(".");
  const stem = (dot > 0 ? filename.slice(0, dot) : filename)
    .replace(/[_-]+/g, " ")
    .trim();
  if (!stem) return "Imported Layer";
  return stem.charAt(0).toUpperCase() + stem.slice(1);
}

const SAMPLE_CARDS: {
  preset: SamplePreset;
  title: string;
  meta: string;
  icon: React.ReactNode;
}[] = [
  {
    preset: "world_cities",
    title: "World Cities",
    meta: "Point features · population & elevation",
    icon: <MapPin className="h-4 w-4 text-accent-glow" />,
  },
  {
    preset: "urban_districts",
    title: "Urban Districts",
    meta: "Polygons · density, income & land use",
    icon: <Globe className="h-4 w-4 text-success" />,
  },
  {
    preset: "road_network",
    title: "Road Network",
    meta: "LineStrings · routable street graph",
    icon: <Route className="h-4 w-4 text-warning" />,
  },
  {
    preset: "alpine_dem",
    title: "Alpine DEM Terrain",
    meta: "GeoTIFF raster · 3D elevation & contours",
    icon: <Mountain className="h-4 w-4 text-accent-glow" />,
  },
];

export function ImportDialog() {
  const open = useGeoStore((s) => s.importModalOpen);
  const setOpen = useGeoStore((s) => s.setImportModalOpen);
  const importDataset = useGeoStore((s) => s.importDataset);
  const importRaster = useGeoStore((s) => s.importRaster);
  const loadSampleDataset = useGeoStore((s) => s.loadSampleDataset);
  const setActiveView = useGeoStore((s) => s.setActiveView);

  const [tab, setTab] = React.useState<ImportTab>("file");
  const [name, setName] = React.useState("");
  const [selectedFile, setSelectedFile] = React.useState<File | null>(null);
  const [sourceFormat, setSourceFormat] = React.useState("geojson");
  const [pasteFormat, setPasteFormat] = React.useState<"geojson" | "wkt" | "csv">("geojson");
  const [pasteText, setPasteText] = React.useState("");
  const [isDragging, setIsDragging] = React.useState(false);
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);

  const reset = () => {
    setName("");
    setSelectedFile(null);
    setSourceFormat("geojson");
    setPasteText("");
    setError(null);
    setBusy(false);
  };

  const handleOpenChange = (next: boolean) => {
    if (!next) reset();
    setOpen(next);
  };

  const attachFile = (file: File | undefined) => {
    if (!file) return;
    setError(null);
    setSelectedFile(file);
    setSourceFormat(detectSourceFormat(file.name));
    if (!name.trim()) {
      setName(deriveLayerName(file.name));
    }
  };

  const handleSubmit = async () => {
    setError(null);
    setBusy(true);
    try {
      const layerName = name.trim() || null;
      if (tab === "file") {
        if (!selectedFile) {
          setError("Select a file to import.");
          setBusy(false);
          return;
        }
        const dot = selectedFile.name.lastIndexOf(".");
        const ext = dot >= 0 ? selectedFile.name.slice(dot).toLowerCase() : "";
        const isBinary = BINARY_EXTS.has(ext);
        const payload = isBinary
          ? await readFileAsBase64(selectedFile)
          : await selectedFile.text();

        if (sourceFormat === "geotiff") {
          await importRaster(layerName, payload);
        } else {
          await importDataset(layerName, payload, sourceFormat);
        }
      } else if (tab === "paste") {
        if (!pasteText.trim()) {
          setError("Paste spatial content before importing.");
          setBusy(false);
          return;
        }
        await importDataset(layerName || "Pasted Layer", pasteText, pasteFormat);
      }
      setActiveView("map");
      handleOpenChange(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  };

  const handleSample = async (preset: SamplePreset) => {
    setError(null);
    setBusy(true);
    try {
      await loadSampleDataset(preset);
      setActiveView("map");
      handleOpenChange(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Upload className="h-4 w-4 text-accent-text" />
            <span>Import Spatial Data</span>
          </DialogTitle>
        </DialogHeader>

        {/* Mode Switcher */}
        <div className="flex items-center gap-1 rounded-lg border border-border bg-background p-1">
          {(
            [
              ["file", "File Upload", <FileUp key="f" className="h-3.5 w-3.5" />],
              ["paste", "Paste Text", <Code2 key="p" className="h-3.5 w-3.5" />],
              ["samples", "Sample Datasets", <Sparkles key="s" className="h-3.5 w-3.5" />],
            ] as const
          ).map(([id, label, icon]) => (
            <button
              key={id}
              type="button"
              aria-pressed={tab === id}
              onClick={() => {
                setTab(id);
                setError(null);
              }}
              className={`flex flex-1 items-center justify-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs font-medium transition-colors cursor-pointer ${
                tab === id
                  ? "bg-surface-raised text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground"
              }`}
            >
              {icon}
              <span>{label}</span>
            </button>
          ))}
        </div>

        {tab === "file" && (
          <div className="space-y-3">
            <label
              onDragOver={(e) => {
                e.preventDefault();
                setIsDragging(true);
              }}
              onDragLeave={() => setIsDragging(false)}
              onDrop={(e) => {
                e.preventDefault();
                setIsDragging(false);
                attachFile(e.dataTransfer.files?.[0]);
              }}
              className={`flex cursor-pointer flex-col items-center justify-center rounded-lg border-2 border-dashed px-4 py-7 text-center transition-colors focus-within:ring-2 focus-within:ring-ring ${
                isDragging
                  ? "border-accent-glow bg-accent"
                  : "border-border-strong bg-background/60 hover:border-accent-glow/70 hover:bg-surface-raised/60"
              }`}
            >
              <input
                type="file"
                accept={ACCEPTED_EXTS}
                className="sr-only"
                onChange={(e) => attachFile(e.target.files?.[0])}
                aria-label="Choose spatial file"
              />
              <FileUp className="mb-2 h-7 w-7 text-accent-text" />
              {selectedFile ? (
                <div className="flex flex-col items-center gap-1.5">
                  <div className="flex items-center gap-2">
                    <span className="text-xs font-semibold text-success">{selectedFile.name}</span>
                    <Badge variant="default">{sourceFormat.toUpperCase()}</Badge>
                  </div>
                  <span className="font-mono text-[0.6875rem] text-muted-foreground">
                    {formatBytes(selectedFile.size)} · Click or drop to replace
                  </span>
                </div>
              ) : (
                <>
                  <span className="text-xs font-semibold text-foreground">
                    Drop a spatial file or click to browse
                  </span>
                  <span className="mt-1 text-[0.6875rem] text-muted-foreground">
                    GeoJSON · Shapefile (.shp/.zip) · KML/KMZ · GPX · GeoPackage · CSV · WKT · GeoTIFF
                  </span>
                </>
              )}
            </label>

            <div className="space-y-1">
              <label htmlFor="import-layer-name" className="text-[0.6875rem] font-medium text-muted-foreground">
                Layer Name
              </label>
              <Input
                id="import-layer-name"
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="Auto-derived from filename"
              />
            </div>
          </div>
        )}

        {tab === "paste" && (
          <div className="space-y-3">
            <div className="grid grid-cols-2 gap-2.5">
              <div className="space-y-1">
                <label htmlFor="paste-layer-name" className="text-[0.6875rem] font-medium text-muted-foreground">
                  Layer Name
                </label>
                <Input
                  id="paste-layer-name"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  placeholder="Custom Layer"
                />
              </div>
              <div className="space-y-1">
                <label htmlFor="paste-format-select" className="text-[0.6875rem] font-medium text-muted-foreground">
                  Format
                </label>
                <NativeSelect
                  id="paste-format-select"
                  value={pasteFormat}
                  onChange={(e) => setPasteFormat(e.target.value as "geojson" | "wkt" | "csv")}
                >
                  <option value="geojson">GeoJSON</option>
                  <option value="wkt">WKT</option>
                  <option value="csv">CSV (lon/lat)</option>
                </NativeSelect>
              </div>
            </div>
            <Textarea
              value={pasteText}
              onChange={(e) => setPasteText(e.target.value)}
              rows={7}
              className="font-mono text-[0.6875rem]"
              placeholder='{"type":"FeatureCollection","features":[...]}'
              aria-label="Paste spatial content"
            />
          </div>
        )}

        {tab === "samples" && (
          <div className="grid grid-cols-2 gap-2.5 py-1">
            {SAMPLE_CARDS.map((card) => (
              <button
                key={card.preset}
                type="button"
                disabled={busy}
                onClick={() => void handleSample(card.preset)}
                className="flex flex-col items-start gap-1.5 rounded-lg border border-border bg-surface-raised p-3 text-left transition-colors hover:border-accent-glow hover:bg-surface-hover cursor-pointer disabled:opacity-50"
              >
                <div className="flex items-center gap-2">
                  {card.icon}
                  <span className="text-xs font-semibold text-foreground">{card.title}</span>
                </div>
                <span className="text-[0.6875rem] text-muted-foreground">{card.meta}</span>
              </button>
            ))}
          </div>
        )}

        {error && (
          <div
            role="alert"
            className="flex items-center gap-2 rounded-md border border-destructive/40 bg-destructive-bg px-3 py-2 text-xs text-destructive"
          >
            <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
            <span className="break-words">{error}</span>
          </div>
        )}

        {tab !== "samples" && (
          <DialogFooter>
            <Button variant="secondary" onClick={() => handleOpenChange(false)}>
              Cancel
            </Button>
            <Button
              disabled={busy || (tab === "file" ? !selectedFile : !pasteText.trim())}
              onClick={() => void handleSubmit()}
            >
              <Upload className="h-3.5 w-3.5" />
              {busy ? "Importing..." : `Import ${tab === "file" ? sourceFormat.toUpperCase() : pasteFormat.toUpperCase()}`}
            </Button>
          </DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  );
}
