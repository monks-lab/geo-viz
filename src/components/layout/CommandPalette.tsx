import * as React from "react";
import * as DialogPrimitive from "@radix-ui/react-dialog";
import { Command } from "cmdk";
import {
  ArrowLeftRight,
  Bookmark,
  Box,
  Database,
  Layers,
  Map as MapIcon,
  Moon,
  Search,
  Settings,
  Sparkles,
  Upload,
  Zap,
} from "lucide-react";
import { ALL_TOOLS } from "@/lib/toolCatalog";
import { BASEMAPS } from "@/lib/colorRamps";
import { useGeoStore } from "@/store/useGeoStore";
import { ToolIcon } from "./ToolIcon";

/**
 * Strict word/prefix-weighted filter for cmdk: rejects loose scattered-character
 * subsequence matches (so "settings" never matches unrelated tools), while
 * still matching contiguous substrings & word-start prefixes (e.g. "contour").
 */
export function commandPaletteFilter(value: string, search: string, keywords?: string[]): number {
  const query = search.trim().toLowerCase();
  if (!query) return 1;

  const haystack = `${value} ${(keywords ?? []).join(" ")}`.toLowerCase();
  const tokens = query.split(/\s+/).filter(Boolean);

  let bestScore = 1;
  for (const token of tokens) {
    const idx = haystack.indexOf(token);
    if (idx === -1) return 0;

    let tokenScore = 0.6;
    if (haystack === token) {
      tokenScore = 1.0;
    } else if (idx === 0) {
      tokenScore = 0.95;
    } else {
      const prev = haystack[idx - 1];
      if (prev === " " || prev === "-" || prev === "_" || prev === "/" || prev === "(" || prev === ":") {
        tokenScore = 0.85;
      }
    }
    bestScore = Math.min(bestScore, tokenScore);
  }

  return bestScore;
}

const GROUP_HEADING_CLASS =
  "[&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:py-1.5 [&_[cmdk-group-heading]]:text-2xs [&_[cmdk-group-heading]]:font-semibold [&_[cmdk-group-heading]]:uppercase [&_[cmdk-group-heading]]:tracking-wider [&_[cmdk-group-heading]]:text-muted-foreground";

export function CommandPalette() {
  const open = useGeoStore((s) => s.commandPaletteOpen);
  const setOpen = useGeoStore((s) => s.setCommandPaletteOpen);
  const viewportMode = useGeoStore((s) => s.viewportMode);
  const layers = useGeoStore((s) => s.layers);
  const bookmarks = useGeoStore((s) => s.bookmarks);
  const activeTabId = useGeoStore((s) => s.activeTabId);
  const setActiveView = useGeoStore((s) => s.setActiveView);
  const setViewportMode = useGeoStore((s) => s.setViewportMode);
  const setCurrentBasemap = useGeoStore((s) => s.setCurrentBasemap);
  const setImportModalOpen = useGeoStore((s) => s.setImportModalOpen);
  const toggleThemeQuick = useGeoStore((s) => s.toggleThemeQuick);
  const setTabTool = useGeoStore((s) => s.setTabTool);
  const selectLayer = useGeoStore((s) => s.selectLayer);
  const requestZoom = useGeoStore((s) => s.requestZoom);
  const loadSampleDataset = useGeoStore((s) => s.loadSampleDataset);

  React.useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setOpen(!useGeoStore.getState().commandPaletteOpen);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [setOpen]);

  const runAndClose = (fn: () => void) => {
    setOpen(false);
    fn();
  };

  return (
    <DialogPrimitive.Root open={open} onOpenChange={setOpen}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="fixed inset-0 z-50 bg-black/60 backdrop-blur-xs data-[state=open]:animate-in data-[state=closed]:animate-out data-[state=closed]:fade-out-0 data-[state=open]:fade-in-0" />
        <DialogPrimitive.Content
          aria-describedby="command-palette-description"
          className="fixed left-1/2 top-[12vh] z-50 w-full max-w-lg -translate-x-1/2 overflow-hidden rounded-xl border border-border-strong bg-card shadow-2xl outline-none data-[state=open]:animate-in data-[state=closed]:animate-out data-[state=closed]:fade-out-0 data-[state=open]:fade-in-0 data-[state=closed]:zoom-out-95 data-[state=open]:zoom-in-95"
        >
          <DialogPrimitive.Title className="sr-only">Command Palette</DialogPrimitive.Title>
          <DialogPrimitive.Description id="command-palette-description" className="sr-only">
            Search and jump to spatial tools, layers, bookmarks, basemaps, or workspace actions.
          </DialogPrimitive.Description>

          <Command
            label="GeoViz Command Palette"
            filter={commandPaletteFilter}
            className="flex flex-col"
          >
            <div className="flex items-center gap-2 border-b border-border px-3 py-2.5">
              <Search className="h-4 w-4 text-accent-text" />
              <Command.Input
                autoFocus
                placeholder="Jump to tool, layer, bookmark, basemap, or action..."
                className="w-full bg-transparent text-xs text-foreground placeholder:text-muted-foreground outline-none"
              />
              <kbd className="rounded border border-border bg-surface-raised px-1.5 py-0.5 font-mono text-2xs text-muted-foreground">
                ESC
              </kbd>
            </div>

            <Command.List className="max-h-[380px] overflow-y-auto p-1.5">
              <Command.Empty className="py-8 text-center text-xs text-muted-foreground">
                No matching commands or spatial tools.
              </Command.Empty>

              <Command.Group heading="Quick Actions" className={GROUP_HEADING_CLASS}>
                <PaletteItem
                  keywords={["upload", "geojson", "shapefile", "csv", "geotiff", "raster"]}
                  onSelect={() => runAndClose(() => setImportModalOpen(true))}
                >
                  <Upload className="h-3.5 w-3.5 text-accent-text" />
                  <span>Import Dataset</span>
                </PaletteItem>
                <PaletteItem
                  keywords={["3d", "2d", "terrain", "extrusion", "map", "viewport"]}
                  onSelect={() =>
                    runAndClose(() => {
                      setActiveView("map");
                      setViewportMode(viewportMode === "3d" ? "2d" : "3d");
                    })
                  }
                >
                  {viewportMode === "3d" ? (
                    <MapIcon className="h-3.5 w-3.5 text-accent-text" />
                  ) : (
                    <Box className="h-3.5 w-3.5 text-accent-text" />
                  )}
                  <span>Toggle 3D Viewport</span>
                  <span className="ml-auto font-mono text-2xs text-muted-foreground">
                    {viewportMode === "3d" ? "2D" : "3D"}
                  </span>
                </PaletteItem>
                <PaletteItem
                  keywords={["dark", "light", "appearance", "color"]}
                  onSelect={() => runAndClose(() => void toggleThemeQuick())}
                >
                  <Moon className="h-3.5 w-3.5 text-accent-text" />
                  <span>Toggle Theme</span>
                </PaletteItem>
                <PaletteItem
                  keywords={["database", "sqlite", "query", "tables"]}
                  onSelect={() => runAndClose(() => setActiveView("database"))}
                >
                  <Database className="h-3.5 w-3.5 text-accent-text" />
                  <span>SQL &amp; Data</span>
                </PaletteItem>
                <PaletteItem
                  keywords={["convert", "export", "wkt", "kml", "gpx", "csv"]}
                  onSelect={() => runAndClose(() => setActiveView("converter"))}
                >
                  <ArrowLeftRight className="h-3.5 w-3.5 text-accent-text" />
                  <span>Format Converter</span>
                </PaletteItem>
                <PaletteItem
                  keywords={["preferences", "theme", "density", "shortcuts"]}
                  onSelect={() => runAndClose(() => setActiveView("settings"))}
                >
                  <Settings className="h-3.5 w-3.5 text-accent-text" />
                  <span>Settings</span>
                </PaletteItem>
              </Command.Group>

              <Command.Group heading="Sample Datasets" className={GROUP_HEADING_CLASS}>
                {(
                  [
                    ["world_cities", "World Cities (Points)"],
                    ["urban_districts", "Urban Districts (Polygons)"],
                    ["road_network", "Road Network (Lines)"],
                    ["alpine_dem", "Alpine DEM (3D Terrain)"],
                  ] as const
                ).map(([preset, label]) => (
                  <PaletteItem
                    key={preset}
                    keywords={["sample", "demo", preset]}
                    onSelect={() =>
                      runAndClose(() => {
                        setActiveView("map");
                        void loadSampleDataset(preset);
                      })
                    }
                  >
                    <Sparkles className="h-3.5 w-3.5 text-success" />
                    <span>Load Sample: {label}</span>
                  </PaletteItem>
                ))}
              </Command.Group>

              {layers.length > 0 && (
                <Command.Group heading="Layers" className={GROUP_HEADING_CLASS}>
                  {layers.map((layer) => (
                    <PaletteItem
                      key={layer.id}
                      keywords={["layer", "zoom"]}
                      onSelect={() =>
                        runAndClose(() => {
                          setActiveView("map");
                          void selectLayer(layer.id);
                          requestZoom({ type: "layer", layerId: layer.id });
                        })
                      }
                    >
                      <Layers className="h-3.5 w-3.5" style={{ color: layer.style.fill_color }} />
                      <span>Zoom to {layer.name}</span>
                    </PaletteItem>
                  ))}
                </Command.Group>
              )}

              {bookmarks.length > 0 && (
                <Command.Group heading="Spatial Bookmarks" className={GROUP_HEADING_CLASS}>
                  {bookmarks.map((bm) => (
                    <PaletteItem
                      key={bm.id}
                      keywords={["bookmark", "location"]}
                      onSelect={() =>
                        runAndClose(() => {
                          setActiveView("map");
                          requestZoom({
                            type: "point",
                            lat: bm.center_lat,
                            lng: bm.center_lng,
                            zoom: bm.zoom,
                          });
                        })
                      }
                    >
                      <Bookmark className="h-3.5 w-3.5 text-warning" />
                      <span>{bm.name}</span>
                      <span className="ml-auto font-mono text-2xs text-muted-foreground">
                        {bm.center_lat.toFixed(2)}, {bm.center_lng.toFixed(2)}
                      </span>
                    </PaletteItem>
                  ))}
                </Command.Group>
              )}

              <Command.Group heading="Basemaps" className={GROUP_HEADING_CLASS}>
                {BASEMAPS.map((bm) => (
                  <PaletteItem
                    key={bm.key}
                    keywords={["basemap", "tiles", bm.key]}
                    onSelect={() =>
                      runAndClose(() => {
                        setActiveView("map");
                        setCurrentBasemap(bm.key);
                      })
                    }
                  >
                    <MapIcon className="h-3.5 w-3.5 text-muted-foreground" />
                    <span>Basemap: {bm.label}</span>
                  </PaletteItem>
                ))}
              </Command.Group>

              <Command.Group heading="Spatial Analysis Tools" className={GROUP_HEADING_CLASS}>
                {ALL_TOOLS.map((tool) => (
                  <PaletteItem
                    key={tool.key}
                    value={`${tool.name} ${tool.category} ${tool.shortHint}`}
                    onSelect={() =>
                      runAndClose(() => {
                        if (activeTabId) void setTabTool(activeTabId, tool.key);
                        setActiveView("tools");
                      })
                    }
                  >
                    <ToolIcon name={tool.icon} className="h-3.5 w-3.5 text-accent-text" />
                    <span className="font-medium">{tool.name}</span>
                    <span className="ml-auto text-2xs text-muted-foreground">{tool.category}</span>
                  </PaletteItem>
                ))}
              </Command.Group>
            </Command.List>

            <div className="flex items-center justify-between border-t border-border bg-background/60 px-3 py-1.5 text-2xs text-muted-foreground">
              <span className="flex items-center gap-1">
                <Zap className="h-3 w-3 text-accent-text" />
                {ALL_TOOLS.length} spatial tools indexed
              </span>
              <span>↑↓ navigate · ↵ select</span>
            </div>
          </Command>
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}

function PaletteItem({
  children,
  onSelect,
  value,
  keywords,
}: {
  children: React.ReactNode;
  onSelect: () => void;
  value?: string;
  keywords?: string[];
}) {
  return (
    <Command.Item
      value={value}
      keywords={keywords}
      onSelect={onSelect}
      className="flex cursor-pointer items-center gap-2 rounded-md px-2.5 py-2 text-xs text-foreground aria-selected:bg-surface-raised aria-selected:text-foreground"
    >
      {children}
    </Command.Item>
  );
}
