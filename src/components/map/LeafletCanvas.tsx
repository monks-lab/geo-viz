import * as React from "react";
import L from "leaflet";
import "leaflet/dist/leaflet.css";
import {
  Bookmark,
  Check,
  Columns2,
  Map as MapIcon,
  Maximize2,
  Mountain,
  Pentagon,
  Plus,
  Radar,
  Ruler,
  Table2,
  Trash2,
  X,
} from "lucide-react";
import { toast } from "sonner";
import { api } from "@/api/client";
import type {
  BasemapKey,
  Classification,
  ElevationProfileResult,
  Layer,
  MeasureResult,
  SpatialSearchMatch,
} from "@/api/types";
import { CompareCurtain } from "@/components/aceternity/CompareCurtain";
import { FloatingDock, type DockItem } from "@/components/aceternity/FloatingDock";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, NativeSelect } from "@/components/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/primitives";
import { BASEMAPS } from "@/lib/colorRamps";
import {
  buildFeaturePopupHtml,
  escapeHtml,
  formatArea,
  formatCoordinates,
  formatDistance,
  prefersReducedMotion,
  resolveEffectiveTheme,
} from "@/lib/utils";
import { useGeoStore } from "@/store/useGeoStore";

type InteractionMode = null | "distance" | "area" | "probe" | "profile";

function readCssColor(varName: string, fallback: string): string {
  if (typeof document === "undefined") return fallback;
  const val = getComputedStyle(document.documentElement).getPropertyValue(varName).trim();
  return val || fallback;
}

const WORLD_BOUNDS = L.latLngBounds([-85.05112878, -180], [85.05112878, 180]);

/** Zero-network offline graticule Canvas tile layer. */
function createOfflineGridLayer(isDark: boolean): L.GridLayer {
  const Grid = L.GridLayer.extend({
    createTile: function (coords: L.Coords) {
      const tile = document.createElement("canvas");
      const size = this.getTileSize();
      tile.width = size.x;
      tile.height = size.y;
      const ctx = tile.getContext("2d");
      if (!ctx) return tile;

      ctx.fillStyle = isDark ? "#070708" : "#f2f1ec";
      ctx.fillRect(0, 0, size.x, size.y);

      // Neutral zinc minor grid
      ctx.strokeStyle = isDark ? "rgba(39, 39, 42, 0.7)" : "rgba(213, 210, 200, 0.75)";
      ctx.lineWidth = 1;
      for (let i = 64; i < size.x; i += 64) {
        ctx.beginPath();
        ctx.moveTo(i + 0.5, 0);
        ctx.lineTo(i + 0.5, size.y);
        ctx.stroke();
        ctx.beginPath();
        ctx.moveTo(0, i + 0.5);
        ctx.lineTo(size.x, i + 0.5);
        ctx.stroke();
      }

      // Tile major border
      ctx.strokeStyle = isDark ? "#27272a" : "#d5d2c8";
      ctx.strokeRect(0.5, 0.5, size.x - 1, size.y - 1);

      // Graticule label
      const n = Math.pow(2, coords.z);
      const lng = (coords.x / n) * 360 - 180;
      const latRad = Math.atan(Math.sinh(Math.PI * (1 - (2 * coords.y) / n)));
      const lat = (latRad * 180) / Math.PI;
      ctx.fillStyle = isDark ? "rgba(161, 161, 170, 0.55)" : "rgba(82, 82, 91, 0.65)";
      ctx.font = "11px monospace";
      ctx.fillText(`${lat.toFixed(1)}°, ${lng.toFixed(1)}°`, 8, 16);
      return tile;
    },
  });
  return new (Grid as unknown as new (opts?: L.GridLayerOptions) => L.GridLayer)({
    noWrap: true,
    bounds: WORLD_BOUNDS,
  });
}

export function resolveClassColor(
  classification: Classification | null | undefined,
  props: Record<string, unknown> | null | undefined,
): string | null {
  if (!classification || !props) return null;
  const raw = props[classification.field];
  if (raw === undefined || raw === null) return null;
  if (classification.method === "categorical") {
    const needle = String(raw).trim();
    const match = classification.breaks.find(
      (b) => (b.category ?? b.label).trim() === needle || b.label.trim() === needle,
    );
    return match ? match.color : null;
  }
  const value = typeof raw === "number" ? raw : Number(raw);
  if (!Number.isFinite(value)) return null;
  for (const brk of classification.breaks) {
    if (value >= brk.min && value <= brk.max) return brk.color;
  }
  return null;
}

function layerSignature(layer: Layer, geojsonLen: number, datasetVersion: number): string {
  const s = layer.style;
  const cls = s.classification
    ? `${s.classification.field}:${s.classification.method}:${s.classification.breaks.map((b) => b.color).join(",")}`
    : "";
  return `${datasetVersion}|${geojsonLen}|${layer.is_visible}|${layer.z_index}|${layer.opacity}|${s.fill_color}|${s.stroke_color}|${s.stroke_width}|${s.point_radius}|${s.fill_opacity}|${s.stroke_opacity}|${s.dash_array ?? ""}|${s.label_field ?? ""}|${s.blend_mode ?? ""}|${cls}`;
}

export function LeafletCanvas() {
  const layers = useGeoStore((s) => s.layers);
  const datasetVersions = useGeoStore((s) => s.datasetVersions);
  const rasters = useGeoStore((s) => s.rasters);
  const bookmarks = useGeoStore((s) => s.bookmarks);
  const settings = useGeoStore((s) => s.settings);
  const currentBasemap = useGeoStore((s) => s.currentBasemap);
  const tableOpen = useGeoStore((s) => s.tableOpen);
  const compareMode = useGeoStore((s) => s.compareMode);
  const zoomTarget = useGeoStore((s) => s.zoomTarget);

  const setCurrentBasemap = useGeoStore((s) => s.setCurrentBasemap);
  const setViewportMode = useGeoStore((s) => s.setViewportMode);
  const setTableOpen = useGeoStore((s) => s.setTableOpen);
  const setCompareMode = useGeoStore((s) => s.setCompareMode);
  const selectLayer = useGeoStore((s) => s.selectLayer);
  const setActiveFeature = useGeoStore((s) => s.setActiveFeature);
  const addBookmark = useGeoStore((s) => s.addBookmark);
  const deleteBookmark = useGeoStore((s) => s.deleteBookmark);

  const containerRef = React.useRef<HTMLDivElement>(null);
  const mapRef = React.useRef<L.Map | null>(null);
  const baseLayerRef = React.useRef<L.Layer | null>(null);
  const scaleControlRef = React.useRef<L.Control.Scale | null>(null);
  const vectorLayersRef = React.useRef<Record<string, L.GeoJSON>>({});
  const layerRenderersRef = React.useRef<Record<string, L.Canvas>>({});
  const signaturesRef = React.useRef<Record<string, string>>({});
  const overlayGroupRef = React.useRef<L.LayerGroup | null>(null);
  const measurePtsRef = React.useRef<[number, number][]>([]);

  const [cursor, setCursor] = React.useState<{ lat: number; lng: number; zoom: number }>({
    lat: 20,
    lng: 0,
    zoom: 2,
  });
  const [mode, setMode] = React.useState<InteractionMode>(null);
  const [measureResult, setMeasureResult] = React.useState<MeasureResult | null>(null);
  const [probeRadiusM, setProbeRadiusM] = React.useState(250000);
  const [probeMatches, setProbeMatches] = React.useState<SpatialSearchMatch[] | null>(null);
  const [profileResult, setProfileResult] = React.useState<ElevationProfileResult | null>(null);
  const [profileRasterId, setProfileRasterId] = React.useState<string>("");
  const [bookmarkOpen, setBookmarkOpen] = React.useState(false);
  const [basemapOpen, setBasemapOpen] = React.useState(false);
  const [bookmarkName, setBookmarkName] = React.useState("");
  const [swipePos, setSwipePos] = React.useState(50);

  const modeRef = React.useRef<InteractionMode>(null);
  modeRef.current = mode;

  const probeRadiusRef = React.useRef(probeRadiusM);
  probeRadiusRef.current = probeRadiusM;

  const profileRasterRef = React.useRef(profileRasterId);
  profileRasterRef.current = profileRasterId;

  React.useEffect(() => {
    if (!profileRasterId && rasters.length > 0) {
      setProfileRasterId(rasters[0].id);
    }
  }, [rasters, profileRasterId]);

  // Clear overlays helper
  const clearInteractionOverlay = React.useCallback(() => {
    measurePtsRef.current = [];
    overlayGroupRef.current?.clearLayers();
    setMeasureResult(null);
    setProbeMatches(null);
    setProfileResult(null);
  }, []);

  const toggleMode = React.useCallback(
    (next: InteractionMode) => {
      clearInteractionOverlay();
      setMode((prev) => (prev === next ? null : next));
    },
    [clearInteractionOverlay],
  );

  // Initialize Leaflet Map once
  React.useEffect(() => {
    const el = containerRef.current;
    if (!el || mapRef.current) return;

    const map = L.map(el, {
      center: [20, 0],
      zoom: 2,
      minZoom: 2,
      maxBounds: WORLD_BOUNDS,
      maxBoundsViscosity: 1.0,
      zoomControl: false,
      attributionControl: false,
      preferCanvas: true,
    });

    L.control.zoom({ position: "topright" }).addTo(map);
    overlayGroupRef.current = L.layerGroup().addTo(map);

    let lastMove = 0;
    map.on("mousemove", (e: L.LeafletMouseEvent) => {
      const now = Date.now();
      if (now - lastMove < 80) return;
      lastMove = now;
      setCursor({ lat: e.latlng.lat, lng: e.latlng.lng, zoom: map.getZoom() });
    });

    map.on("zoomend", () => {
      const c = map.getCenter();
      setCursor({ lat: c.lat, lng: c.lng, zoom: map.getZoom() });
    });

    map.on("click", (e: L.LeafletMouseEvent) => {
      const active = modeRef.current;
      if (!active) return;

      const group = overlayGroupRef.current;
      if (!group) return;

      if (active === "distance" || active === "area") {
        const pts = [...measurePtsRef.current, [e.latlng.lng, e.latlng.lat] as [number, number]];
        measurePtsRef.current = pts;

        group.clearLayers();
        const latLngs: [number, number][] = pts.map(([lng, lat]) => [lat, lng]);
        const accentColor = readCssColor("--accent-glow", "#38bdf8");
        const primaryColor = readCssColor("--primary", "#0369a1");
        if (active === "distance" && latLngs.length >= 2) {
          L.polyline(latLngs, { color: accentColor, weight: 2.5, dashArray: "6, 4" }).addTo(group);
        } else if (active === "area" && latLngs.length >= 3) {
          L.polygon(latLngs, {
            color: accentColor,
            fillColor: accentColor,
            fillOpacity: 0.2,
            weight: 2,
          }).addTo(group);
        }
        for (const ll of latLngs) {
          L.circleMarker(ll, {
            radius: 4.5,
            color: primaryColor,
            fillColor: "#ffffff",
            fillOpacity: 1,
            weight: 2,
          }).addTo(group);
        }

        if ((active === "distance" && pts.length >= 2) || (active === "area" && pts.length >= 3)) {
          void api
            .measureGeometry(active, pts)
            .then((res) => setMeasureResult(res))
            .catch((err) => toast.error(err instanceof Error ? err.message : String(err)));
        }
      } else if (active === "probe") {
        const state = useGeoStore.getState();
        const layer = state.layers.find((l) => l.id === state.activeLayerId) ?? state.layers[0];
        if (!layer) {
          toast.info("Select or import a vector layer to run Spatial Probe.");
          return;
        }
        group.clearLayers();
        const accentColor = readCssColor("--accent-glow", "#38bdf8");
        const successColor = readCssColor("--success", "#34d399");
        L.circle([e.latlng.lat, e.latlng.lng], {
          radius: probeRadiusRef.current,
          color: accentColor,
          fillColor: accentColor,
          fillOpacity: 0.1,
          weight: 1.5,
          dashArray: "4, 4",
        }).addTo(group);

        void api
          .queryWithinRadius(layer.dataset_id, e.latlng.lng, e.latlng.lat, probeRadiusRef.current)
          .then((res) => {
            setProbeMatches(res.matches);
            for (const m of res.matches.slice(0, 50)) {
              if (m.centroid) {
                L.circleMarker([m.centroid[1], m.centroid[0]], {
                  radius: 6,
                  color: successColor,
                  fillColor: successColor,
                  fillOpacity: 0.55,
                  weight: 2,
                }).addTo(group);
              }
            }
          })
          .catch((err) => toast.error(err instanceof Error ? err.message : String(err)));
      } else if (active === "profile") {
        const rasterId = profileRasterRef.current || useGeoStore.getState().rasters[0]?.id;
        if (!rasterId) {
          toast.info("Import a DEM raster (or load Alpine DEM sample) for Elevation Profile.");
          return;
        }
        const pts = [...measurePtsRef.current, [e.latlng.lng, e.latlng.lat] as [number, number]];
        measurePtsRef.current = pts;
        group.clearLayers();
        const latLngs: [number, number][] = pts.map(([lng, lat]) => [lat, lng]);
        if (latLngs.length >= 2) {
          L.polyline(latLngs, { color: "#fbbf24", weight: 3 }).addTo(group);
        }
        for (const ll of latLngs) {
          L.circleMarker(ll, {
            radius: 4.5,
            color: "#b45309",
            fillColor: "#fef3c7",
            fillOpacity: 1,
            weight: 2,
          }).addTo(group);
        }
        if (pts.length >= 2) {
          void api
            .extractElevationProfile(rasterId, pts, 64)
            .then((res) => setProfileResult(res))
            .catch((err) => toast.error(err instanceof Error ? err.message : String(err)));
        }
      }
    });

    mapRef.current = map;

    const resizeObserver = new ResizeObserver(() => {
      map.invalidateSize();
    });
    resizeObserver.observe(el);

    return () => {
      resizeObserver.disconnect();
      map.remove();
      mapRef.current = null;
      baseLayerRef.current = null;
      scaleControlRef.current = null;
      vectorLayersRef.current = {};
      layerRenderersRef.current = {};
      signaturesRef.current = {};
      overlayGroupRef.current = null;
    };
  }, []);

  // Cursor feedback when an interactive tool is active
  React.useEffect(() => {
    const map = mapRef.current;
    if (!map) return;
    map.getContainer().style.cursor = mode ? "crosshair" : "";
  }, [mode]);

  // Scale bar visibility synced with settings
  React.useEffect(() => {
    const map = mapRef.current;
    if (!map) return;
    if (settings.show_scale_bar && !scaleControlRef.current) {
      scaleControlRef.current = L.control
        .scale({
          position: "bottomright",
          imperial: settings.unit_system === "imperial",
          metric: settings.unit_system !== "imperial",
        })
        .addTo(map);
    } else if (!settings.show_scale_bar && scaleControlRef.current) {
      scaleControlRef.current.remove();
      scaleControlRef.current = null;
    } else if (scaleControlRef.current) {
      scaleControlRef.current.remove();
      scaleControlRef.current = L.control
        .scale({
          position: "bottomright",
          imperial: settings.unit_system === "imperial",
          metric: settings.unit_system !== "imperial",
        })
        .addTo(map);
    }
  }, [settings.show_scale_bar, settings.unit_system]);

  // Keyboard shortcuts: M toggles geodesic distance measurement; Esc clears active tool
  React.useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const inEditable =
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);
      if (inEditable || e.metaKey || e.ctrlKey || e.altKey) return;
      if (e.key === "Escape" && modeRef.current) {
        clearInteractionOverlay();
        setMode(null);
        return;
      }
      if (document.querySelector('[role="dialog"], [role="alertdialog"], [role="menu"]')) return;
      if (e.key.toLowerCase() === "m") {
        toggleMode("distance");
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [toggleMode, clearInteractionOverlay]);

  // Basemap switcher
  React.useEffect(() => {
    const map = mapRef.current;
    if (!map) return;
    if (baseLayerRef.current) {
      map.removeLayer(baseLayerRef.current);
      baseLayerRef.current = null;
    }

    const desc = BASEMAPS.find((b) => b.key === currentBasemap) ?? BASEMAPS[1];
    const isDark = resolveEffectiveTheme(settings.theme) === "dark";
    const nextLayer = desc.offline
      ? createOfflineGridLayer(isDark)
      : L.tileLayer(desc.url!, {
          maxZoom: desc.maxZoom,
          maxNativeZoom: desc.maxNativeZoom ?? desc.maxZoom,
          subdomains: desc.subdomains ?? "abc",
          attribution: desc.attribution,
          noWrap: true,
          bounds: WORLD_BOUNDS,
        });

    nextLayer.addTo(map);
    baseLayerRef.current = nextLayer;
  }, [currentBasemap, settings.theme]);

  // Sync Vector Layers with exact z-index panes, blend modes & smart auto-focus
  React.useEffect(() => {
    const map = mapRef.current;
    if (!map) return;
    let cancelled = false;

    const sync = async () => {
      const store = useGeoStore.getState();
      const autoFocusId = store.consumeAutoFocus();

      for (const layer of layers) {
        if (cancelled) return;
        const detail = await store.resolveDataset(layer.dataset_id);
        if (cancelled || !detail?.geojson) continue;

        const dsVersion = datasetVersions[layer.dataset_id] ?? 0;
        const sig = layerSignature(layer, detail.geojson.length, dsVersion);
        const existing = vectorLayersRef.current[layer.id];

        if (signaturesRef.current[layer.id] === sig && existing) {
          continue;
        }

        // Clean up previous layer instance & per-layer canvas renderer
        if (existing) {
          map.removeLayer(existing);
          delete vectorLayersRef.current[layer.id];
        }
        if (layerRenderersRef.current[layer.id]) {
          map.removeLayer(layerRenderersRef.current[layer.id]);
          delete layerRenderersRef.current[layer.id];
        }

        // Dedicated pane + dedicated Canvas renderer per layer so z_index,
        // 16 CSS blend modes, and per-layer Swipe Compare clip-path all work independently!
        const paneName = `geoviz-layer-${layer.id}`;
        let pane = map.getPane(paneName);
        if (!pane || !pane.isConnected) {
          const internalPanes = (map as unknown as { _panes?: Record<string, HTMLElement> })._panes;
          if (internalPanes) delete internalPanes[paneName];
          pane = map.createPane(paneName);
        }
        pane.style.zIndex = String(400 + Math.max(0, layer.z_index));
        pane.style.mixBlendMode = layer.style.blend_mode || "normal";

        if (!layer.is_visible) {
          signaturesRef.current[layer.id] = sig;
          continue;
        }

        let geoJson: GeoJSON.GeoJsonObject;
        try {
          geoJson = JSON.parse(detail.geojson) as GeoJSON.GeoJsonObject;
        } catch {
          continue;
        }

        const st = layer.style;
        const layerOpacity = layer.opacity;
        const features =
          geoJson.type === "FeatureCollection"
            ? (geoJson as GeoJSON.FeatureCollection).features
            : [];

        const layerRenderer = L.canvas({ padding: 0.5, pane: paneName });
        layerRenderersRef.current[layer.id] = layerRenderer;

        const geoLayer = L.geoJSON(geoJson, {
          pane: paneName,
          style: (feature) => {
            const props = (feature?.properties ?? {}) as Record<string, unknown>;
            const classColor = resolveClassColor(st.classification, props);
            const isLine =
              feature?.geometry?.type === "LineString" ||
              feature?.geometry?.type === "MultiLineString";
            return {
              pane: paneName,
              renderer: layerRenderer,
              fillColor: classColor || st.fill_color,
              fillOpacity: isLine ? 0 : st.fill_opacity * layerOpacity,
              color: st.stroke_color,
              weight: st.stroke_width,
              opacity: st.stroke_opacity * layerOpacity,
              dashArray: st.dash_array || undefined,
              fill: !isLine,
            };
          },
          pointToLayer: (feature, latlng) => {
            const props = (feature?.properties ?? {}) as Record<string, unknown>;
            const classColor = resolveClassColor(st.classification, props);
            return L.circleMarker(latlng, {
              pane: paneName,
              renderer: layerRenderer,
              radius: st.point_radius,
              fillColor: classColor || st.fill_color,
              fillOpacity: Math.min(1, Math.max(0.2, st.fill_opacity + 0.35)) * layerOpacity,
              color: st.stroke_color,
              weight: st.stroke_width,
              opacity: st.stroke_opacity * layerOpacity,
            });
          },
          onEachFeature: (feature, leafletLayer) => {
            const props = (feature.properties ?? {}) as Record<string, unknown>;
            // XSS-safe attribute labels
            if (st.label_field && props[st.label_field] !== undefined && props[st.label_field] !== null) {
              const safeLabel = escapeHtml(props[st.label_field]);
              if (safeLabel.length > 0) {
                leafletLayer.bindTooltip(safeLabel, {
                  permanent: true,
                  direction: "center",
                  className: "geoviz-feature-label",
                });
              }
            }

            // XSS-safe interactive popup
            const popupHtml = buildFeaturePopupHtml(props);
            if (popupHtml) {
              leafletLayer.bindPopup(popupHtml, { maxWidth: 320, className: "geoviz-popup" });
            }

            leafletLayer.on("mouseover", function (this: L.Path) {
              if (!modeRef.current && typeof this.setStyle === "function") {
                this.setStyle({ weight: st.stroke_width + 2 });
              }
            });
            leafletLayer.on("mouseout", function (this: L.Path) {
              if (!modeRef.current && typeof this.setStyle === "function") {
                this.setStyle({ weight: st.stroke_width });
              }
            });
            leafletLayer.on("click", () => {
              if (modeRef.current) return;
              const idx = features.indexOf(feature);
              if (useGeoStore.getState().activeLayerId !== layer.id) {
                void selectLayer(layer.id);
              }
              if (idx >= 0) setActiveFeature(idx);
            });
          },
        });

        geoLayer.addTo(map);
        vectorLayersRef.current[layer.id] = geoLayer;
        signaturesRef.current[layer.id] = sig;

        // Smart auto-focus on fresh import
        if (autoFocusId === layer.id) {
          try {
            const bounds = geoLayer.getBounds();
            if (bounds.isValid()) {
              map.fitBounds(bounds, { padding: [56, 56], maxZoom: 16 });
            }
          } catch {
            // ignore degenerate bounds
          }
        }
      }

      // Remove deleted layers AND clean up their custom panes (zero DOM leak!)
      const activeIds = new Set(layers.map((l) => l.id));
      for (const staleId of Object.keys(signaturesRef.current)) {
        if (!activeIds.has(staleId)) {
          const existing = vectorLayersRef.current[staleId];
          if (existing) {
            map.removeLayer(existing);
            delete vectorLayersRef.current[staleId];
          }
          if (layerRenderersRef.current[staleId]) {
            map.removeLayer(layerRenderersRef.current[staleId]);
            delete layerRenderersRef.current[staleId];
          }
          delete signaturesRef.current[staleId];
          const paneName = `geoviz-layer-${staleId}`;
          const pane = map.getPane(paneName);
          if (pane && pane.parentElement) {
            pane.parentElement.removeChild(pane);
          }
          const internalPanes = (map as unknown as { _panes?: Record<string, HTMLElement> })._panes;
          if (internalPanes) delete internalPanes[paneName];
        }
      }
    };

    void sync();
    return () => {
      cancelled = true;
    };
  }, [layers, datasetVersions, selectLayer, setActiveFeature]);

  // Swipe Compare clipping: clips left layer to left of divider and right layer to right
  // using exact pixel polygon() coordinates in Leaflet's layer-pane space (recomputed on
  // drag, move, zoom, and resize; fully cleared on exit).
  const visibleLayers = React.useMemo(() => layers.filter((l) => l.is_visible), [layers]);
  const topVisibleLayer = visibleLayers[visibleLayers.length - 1] ?? null;
  const secondVisibleLayer = visibleLayers[visibleLayers.length - 2] ?? null;

  React.useEffect(() => {
    const map = mapRef.current;
    if (!map) return;

    const applyCompareClip = () => {
      const size = map.getSize();
      const nw = map.containerPointToLayerPoint([0, 0]);
      const se = map.containerPointToLayerPoint([size.x, size.y]);
      const splitX = nw.x + (size.x * swipePos) / 100;

      for (const l of layers) {
        const pane = map.getPane(`geoviz-layer-${l.id}`);
        if (!pane) continue;
        if (compareMode && topVisibleLayer && l.id === topVisibleLayer.id) {
          pane.style.clipPath = `polygon(${nw.x}px ${nw.y}px, ${splitX}px ${nw.y}px, ${splitX}px ${se.y}px, ${nw.x}px ${se.y}px)`;
        } else if (compareMode && secondVisibleLayer && l.id === secondVisibleLayer.id) {
          pane.style.clipPath = `polygon(${splitX}px ${nw.y}px, ${se.x}px ${nw.y}px, ${se.x}px ${se.y}px, ${splitX}px ${se.y}px)`;
        } else {
          pane.style.clipPath = "";
        }
      }
    };

    applyCompareClip();

    if (!compareMode) return;

    map.on("move", applyCompareClip);
    map.on("zoom", applyCompareClip);
    map.on("zoomend", applyCompareClip);
    map.on("moveend", applyCompareClip);
    map.on("resize", applyCompareClip);

    return () => {
      map.off("move", applyCompareClip);
      map.off("zoom", applyCompareClip);
      map.off("zoomend", applyCompareClip);
      map.off("moveend", applyCompareClip);
      map.off("resize", applyCompareClip);
      for (const l of layers) {
        const pane = map.getPane(`geoviz-layer-${l.id}`);
        if (pane) pane.style.clipPath = "";
      }
    };
  }, [compareMode, swipePos, topVisibleLayer, secondVisibleLayer, layers]);

  // Execute queued zoom requests (fixes v3 AddToMap unmount race!)
  React.useEffect(() => {
    const map = mapRef.current;
    if (!map || !zoomTarget) return;

    const executeZoom = () => {
      const allowAnimate = !prefersReducedMotion(useGeoStore.getState().settings.animations);
      if (zoomTarget.type === "layer" && zoomTarget.layerId) {
        const layerObj = vectorLayersRef.current[zoomTarget.layerId];
        if (layerObj) {
          const b = layerObj.getBounds();
          if (b.isValid()) map.fitBounds(b, { padding: [56, 56], maxZoom: 16, animate: allowAnimate });
        }
      } else if (zoomTarget.type === "point" && zoomTarget.lat !== undefined && zoomTarget.lng !== undefined) {
        map.setView([zoomTarget.lat, zoomTarget.lng], zoomTarget.zoom ?? 12, { animate: allowAnimate });
        const pulse = L.circleMarker([zoomTarget.lat, zoomTarget.lng], {
          radius: 13,
          color: readCssColor("--accent-glow", "#38bdf8"),
          fillColor: readCssColor("--primary", "#0369a1"),
          fillOpacity: 0.45,
          weight: 2.5,
        }).addTo(map);
        setTimeout(() => map.removeLayer(pulse), 2000);
      } else if (zoomTarget.type === "fitAll") {
        const visibleObjs = visibleLayers
          .map((l) => vectorLayersRef.current[l.id])
          .filter(Boolean);
        if (visibleObjs.length > 0) {
          const fg = L.featureGroup(visibleObjs);
          const b = fg.getBounds();
          if (b.isValid()) map.fitBounds(b, { padding: [56, 56], maxZoom: 16, animate: allowAnimate });
        } else {
          map.setView([20, 0], 2, { animate: allowAnimate });
        }
      }
    };

    // Delay slightly if layer is still finishing sync after view switch
    const timer = setTimeout(executeZoom, 120);
    return () => clearTimeout(timer);
  }, [zoomTarget, visibleLayers]);

  const handleFitAll = () => {
    const map = mapRef.current;
    if (!map) return;
    const allowAnimate = !prefersReducedMotion(settings.animations);
    const visibleObjs = visibleLayers
      .map((l) => vectorLayersRef.current[l.id])
      .filter(Boolean);
    if (visibleObjs.length > 0) {
      const b = L.featureGroup(visibleObjs).getBounds();
      if (b.isValid()) {
        map.fitBounds(b, { padding: [56, 56], maxZoom: 16, animate: allowAnimate });
        return;
      }
    }
    map.setView([20, 0], 2, { animate: allowAnimate });
  };

  const handleSaveBookmark = async () => {
    const map = mapRef.current;
    if (!map || !bookmarkName.trim()) return;
    const c = map.getCenter();
    await addBookmark(bookmarkName, c.lat, c.lng, map.getZoom());
    setBookmarkName("");
  };

  const reducedMotion = prefersReducedMotion(settings.animations);
  const activeBasemapMeta = BASEMAPS.find((b) => b.key === currentBasemap) ?? BASEMAPS[1];

  const dockItems: DockItem[] = [
    {
      id: "extent",
      label: "Fit All Visible Layers",
      shortcut: "F",
      icon: <Maximize2 className="h-4 w-4" />,
      onClick: handleFitAll,
    },
    {
      id: "distance",
      label: "Measure Geodesic Distance",
      shortcut: "M",
      separator: true,
      icon: <Ruler className="h-4 w-4" />,
      active: mode === "distance",
      onClick: () => toggleMode("distance"),
    },
    {
      id: "area",
      label: "Measure Geodesic Area",
      icon: <Pentagon className="h-4 w-4" />,
      active: mode === "area",
      onClick: () => toggleMode("area"),
    },
    {
      id: "profile",
      label: "DEM Elevation Profile",
      icon: <Mountain className="h-4 w-4" />,
      active: mode === "profile",
      onClick: () => toggleMode("profile"),
    },
    {
      id: "probe",
      label: "Radius Spatial Probe",
      icon: <Radar className="h-4 w-4" />,
      active: mode === "probe",
      onClick: () => toggleMode("probe"),
    },
    {
      id: "compare",
      label: "Layer Swipe Compare",
      separator: true,
      icon: <Columns2 className="h-4 w-4" />,
      active: compareMode,
      disabled: visibleLayers.length === 0,
      onClick: () => setCompareMode(!compareMode),
    },
    {
      id: "table",
      label: "Attribute Table",
      shortcut: "T",
      separator: true,
      icon: <Table2 className="h-4 w-4" />,
      active: tableOpen,
      onClick: () => setTableOpen(!tableOpen),
    },
  ];

  return (
    <div className="relative h-full w-full flex-1 overflow-hidden bg-background">
      {/* Discrete screen-reader announcements for mode changes only */}
      <div className="sr-only" aria-live="polite">
        {mode ? `${mode} tool active. Press Escape to exit.` : ""}
      </div>

      {/* Leaflet Mount */}
      <div
        ref={containerRef}
        className="absolute inset-0 z-0"
        role="region"
        aria-label="Interactive 2D GIS map"
      />

      {/* Top-Left 2D / 3D Switcher + Bookmarks */}
      <div className="pointer-events-auto absolute left-3 top-3 z-[460] flex items-center gap-2">
        <div
          role="group"
          aria-label="Viewport mode"
          className="inline-flex items-center rounded-lg border border-border-strong bg-card/90 p-0.5 shadow-lg backdrop-blur-md"
        >
          <button
            type="button"
            aria-pressed={true}
            className="rounded-md bg-primary px-2.5 py-1 text-[0.6875rem] font-semibold text-primary-foreground cursor-pointer"
          >
            2D Map
          </button>
          <button
            type="button"
            aria-pressed={false}
            onClick={() => setViewportMode("3d")}
            className="rounded-md px-2.5 py-1 text-[0.6875rem] font-medium text-muted-foreground hover:text-foreground cursor-pointer"
          >
            3D Scene
          </button>
        </div>

        <Popover open={bookmarkOpen} onOpenChange={setBookmarkOpen}>
          <PopoverTrigger asChild>
            <Button
              variant={bookmarkOpen ? "accent" : "secondary"}
              size="sm"
              className="bg-card/90 shadow-lg backdrop-blur-md"
              aria-label="Spatial bookmarks"
            >
              <Bookmark className="h-3.5 w-3.5" />
              <span>Bookmarks</span>
              {bookmarks.length > 0 && <Badge variant="secondary">{bookmarks.length}</Badge>}
            </Button>
          </PopoverTrigger>
          <PopoverContent align="start" className="w-72">
            <div className="mb-2 flex items-center gap-1.5">
              <Input
                value={bookmarkName}
                onChange={(e) => setBookmarkName(e.target.value)}
                placeholder="Save current view..."
                onKeyDown={(e) => {
                  if (e.key === "Enter") void handleSaveBookmark();
                }}
              />
              <Button
                size="icon"
                disabled={!bookmarkName.trim()}
                onClick={() => void handleSaveBookmark()}
                aria-label="Save bookmark"
              >
                <Plus className="h-3.5 w-3.5" />
              </Button>
            </div>
            {bookmarks.length === 0 ? (
              <p className="py-3 text-center text-[0.6875rem] text-muted-foreground">
                No bookmarks saved yet.
              </p>
            ) : (
              <ul className="max-h-52 space-y-1 overflow-y-auto">
                {bookmarks.map((bm) => (
                  <li
                    key={bm.id}
                    className="flex items-center gap-1 rounded-md border border-border bg-surface-raised px-2 py-1.5"
                  >
                    <button
                      type="button"
                      onClick={() => {
                        mapRef.current?.setView([bm.center_lat, bm.center_lng], bm.zoom, {
                          animate: !reducedMotion,
                        });
                        setBookmarkOpen(false);
                      }}
                      className="min-w-0 flex-1 text-left cursor-pointer"
                    >
                      <div className="truncate text-xs font-medium text-foreground">{bm.name}</div>
                      <div className="font-mono text-[0.6875rem] text-muted-foreground">
                        {bm.center_lat.toFixed(2)}°, {bm.center_lng.toFixed(2)}° · z{bm.zoom.toFixed(0)}
                      </div>
                    </button>
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      className="h-6 w-6 hover:text-destructive"
                      onClick={() => void deleteBookmark(bm.id)}
                      aria-label={`Delete ${bm.name}`}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </PopoverContent>
        </Popover>
      </div>

      {/* Top-Right Compact Basemap Popover (zero overlap at narrow viewports) */}
      <div className="pointer-events-auto absolute right-3 top-3 z-[460]">
        <Popover open={basemapOpen} onOpenChange={setBasemapOpen}>
          <PopoverTrigger asChild>
            <Button
              variant={basemapOpen ? "accent" : "secondary"}
              size="sm"
              className="bg-card/90 shadow-lg backdrop-blur-md"
              aria-label={`Basemap: ${activeBasemapMeta.label}`}
            >
              <MapIcon className="h-3.5 w-3.5 text-accent-text" />
              <span>{activeBasemapMeta.label}</span>
            </Button>
          </PopoverTrigger>
          <PopoverContent align="end" className="w-48 p-1.5">
            <div role="radiogroup" aria-label="Basemap switcher" className="space-y-0.5">
              {BASEMAPS.map((bm) => {
                const active = currentBasemap === bm.key;
                return (
                  <button
                    key={bm.key}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    onClick={() => {
                      setCurrentBasemap(bm.key as BasemapKey);
                      setBasemapOpen(false);
                    }}
                    className={`flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-xs font-medium transition-colors cursor-pointer ${
                      active
                        ? "bg-primary text-primary-foreground"
                        : "text-foreground hover:bg-surface-raised"
                    }`}
                  >
                    <span>{bm.label}</span>
                    {active && <Check className="h-3.5 w-3.5" />}
                  </button>
                );
              })}
            </div>
          </PopoverContent>
        </Popover>
      </div>

      {/* Active Tool HUD Card (Measure / Probe / Elevation Profile) */}
      {(measureResult || mode === "probe" || mode === "profile") && (
        <div className="pointer-events-auto absolute left-3 top-14 z-[460] w-72 rounded-xl border border-border-strong bg-card/95 p-3 shadow-2xl backdrop-blur-md">
          <div className="mb-2 flex items-center justify-between">
            <span className="text-xs font-semibold text-foreground">
              {mode === "distance" && "Geodesic Distance"}
              {mode === "area" && "Geodesic Area"}
              {mode === "probe" && "Spatial Radius Probe"}
              {mode === "profile" && "DEM Elevation Profile"}
            </span>
            <button
              type="button"
              onClick={() => {
                clearInteractionOverlay();
                setMode(null);
              }}
              aria-label="Close tool panel"
              className="flex h-6 w-6 items-center justify-center rounded text-muted-foreground hover:text-foreground cursor-pointer"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>

          {measureResult && (mode === "distance" || mode === "area") && (
            <div className="grid grid-cols-2 gap-2 font-mono text-xs">
              {mode === "distance" ? (
                <>
                  <div className="rounded-md bg-surface-raised p-2">
                    <div className="text-[0.6875rem] text-muted-foreground">LENGTH</div>
                    <div className="font-bold text-accent-text">
                      {formatDistance(measureResult.length_meters, settings.unit_system)}
                    </div>
                  </div>
                  <div className="rounded-md bg-surface-raised p-2">
                    <div className="text-[0.6875rem] text-muted-foreground">BEARING</div>
                    <div className="font-bold text-foreground">
                      {measureResult.bearing_deg !== null && measureResult.bearing_deg !== undefined
                        ? `${measureResult.bearing_deg.toFixed(1)}°`
                        : "—"}
                    </div>
                  </div>
                </>
              ) : (
                <>
                  <div className="rounded-md bg-surface-raised p-2">
                    <div className="text-[0.6875rem] text-muted-foreground">AREA</div>
                    <div className="font-bold text-accent-text">
                      {formatArea(measureResult.area_sq_meters, settings.unit_system)}
                    </div>
                  </div>
                  <div className="rounded-md bg-surface-raised p-2">
                    <div className="text-[0.6875rem] text-muted-foreground">PERIMETER</div>
                    <div className="font-bold text-foreground">
                      {formatDistance(measureResult.perimeter_meters, settings.unit_system)}
                    </div>
                  </div>
                </>
              )}
            </div>
          )}

          {mode === "probe" && (
            <div className="space-y-2 text-xs">
              <div className="flex items-center gap-2">
                <label htmlFor="probe-radius-km" className="text-[0.6875rem] text-muted-foreground">
                  Radius (km):
                </label>
                <Input
                  id="probe-radius-km"
                  type="number"
                  min={1}
                  max={5000}
                  value={Math.round(probeRadiusM / 1000)}
                  onChange={(e) => setProbeRadiusM(Math.max(1000, (Number(e.target.value) || 50) * 1000))}
                  className="h-7 w-24 font-mono"
                />
              </div>
              <p className="text-[0.6875rem] text-muted-foreground">
                Click anywhere on the map to query features on the active layer.
              </p>
              {probeMatches && (
                <div className="max-h-40 space-y-1 overflow-y-auto border-t border-border pt-2">
                  <div className="font-mono text-[0.6875rem] text-success">
                    {probeMatches.length} feature(s) within radius
                  </div>
                  {probeMatches.slice(0, 12).map((m) => (
                    <div
                      key={m.feature_index}
                      className="flex items-center justify-between rounded bg-surface-raised px-2 py-1 text-[0.6875rem]"
                    >
                      <span className="truncate font-medium">
                        {String(
                          m.properties.name ?? m.properties.NAME ?? `Feature #${m.feature_index + 1}`,
                        )}
                      </span>
                      <span className="font-mono text-[0.6875rem] text-muted-foreground">
                        {formatDistance(m.distance_meters, settings.unit_system)}
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {mode === "profile" && (
            <div className="space-y-2 text-xs">
              {rasters.length > 0 ? (
                <NativeSelect
                  className="h-7 text-[0.6875rem]"
                  aria-label="Elevation profile raster"
                  value={profileRasterId}
                  onChange={(e) => setProfileRasterId(e.target.value)}
                >
                  {rasters.map((r) => (
                    <option key={r.id} value={r.id}>
                      {r.name}
                    </option>
                  ))}
                </NativeSelect>
              ) : (
                <p className="text-[0.6875rem] text-warning">Load Alpine DEM or import a GeoTIFF first.</p>
              )}
              <p className="text-[0.6875rem] text-muted-foreground">
                Click 2+ points across the terrain to sample an elevation transect.
              </p>
              {profileResult && <ElevationProfileSvg profile={profileResult} unitSystem={settings.unit_system} />}
            </div>
          )}
        </div>
      )}

      {/* Aceternity Swipe Compare Curtain */}
      {compareMode && topVisibleLayer && (
        <CompareCurtain
          position={swipePos}
          onPositionChange={setSwipePos}
          leftLabel={topVisibleLayer.name}
          rightLabel={secondVisibleLayer ? secondVisibleLayer.name : "Basemap"}
          onClose={() => setCompareMode(false)}
        />
      )}

      {/* Aceternity Floating Dock (Bottom-Center, above status bar) */}
      <div className="pointer-events-none absolute bottom-10 left-1/2 z-[460] -translate-x-1/2">
        <div className="pointer-events-auto">
          <FloatingDock items={dockItems} reducedMotion={reducedMotion} />
        </div>
      </div>

      {/* Bottom Status Bar (no role="status" / aria-live to avoid 80ms screen-reader flooding) */}
      <footer className="absolute inset-x-0 bottom-0 z-[460] flex h-7 items-center justify-between border-t border-border bg-card/95 px-3 font-mono text-[0.6875rem] text-muted-foreground backdrop-blur-md select-none">
        <div className="flex items-center gap-3">
          <span>
            <strong className="text-accent-text">Web Mercator (EPSG:3857)</strong> · WGS84
          </span>
          {mode && (
            <Badge variant="default" className="text-[0.6875rem] uppercase">
              {mode} mode
            </Badge>
          )}
        </div>
        <div className="flex items-center gap-4">
          <span className="text-foreground">
            {formatCoordinates(cursor.lat, cursor.lng, settings.coord_format)}
          </span>
          <span>
            Z<strong className="text-foreground">{cursor.zoom}</strong>
          </span>
        </div>
        <div className="flex items-center gap-2">
          <span>
            Layers <strong className="text-accent-text">{visibleLayers.length}</strong>/{layers.length}
          </span>
        </div>
      </footer>
    </div>
  );
}

function ElevationProfileSvg({
  profile,
  unitSystem,
}: {
  profile: ElevationProfileResult;
  unitSystem: "metric" | "imperial" | "nautical";
}) {
  const valid = profile.points.filter((p) => p.elevation !== null && p.elevation !== undefined);
  if (valid.length < 2) {
    return <p className="text-[0.6875rem] text-muted-foreground">Transect falls outside raster bounds.</p>;
  }
  const w = 240;
  const h = 84;
  const minE = profile.min_elevation;
  const spanE = Math.max(1, profile.max_elevation - minE);
  const maxD = Math.max(1, profile.total_distance_m);

  const pts = valid
    .map((p) => {
      const x = (p.distance_m / maxD) * w;
      const y = h - 6 - (((p.elevation ?? minE) - minE) / spanE) * (h - 14);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");

  const areaPath = `M 0,${h} L ${pts} L ${w},${h} Z`;

  return (
    <div className="space-y-1.5 border-t border-border pt-2">
      <svg viewBox={`0 0 ${w} ${h}`} className="h-20 w-full rounded border border-border bg-background">
        <path d={areaPath} fill="var(--accent-subtle)" />
        <polyline fill="none" stroke="var(--accent-glow)" strokeWidth="2" points={pts} />
      </svg>
      <div className="grid grid-cols-3 gap-1 font-mono text-[0.6875rem]">
        <div>
          <span className="text-muted-foreground">MIN </span>
          <strong className="text-foreground">{minE.toFixed(0)}m</strong>
        </div>
        <div>
          <span className="text-muted-foreground">MAX </span>
          <strong className="text-accent-text">{profile.max_elevation.toFixed(0)}m</strong>
        </div>
        <div>
          <span className="text-muted-foreground">DIST </span>
          <strong className="text-foreground">{formatDistance(profile.total_distance_m, unitSystem)}</strong>
        </div>
      </div>
    </div>
  );
}
