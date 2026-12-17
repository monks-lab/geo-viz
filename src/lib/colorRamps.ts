import type { BasemapKey, ClassificationMethod, ColorRamp } from "@/api/types";

export const BLEND_MODES = [
  "normal",
  "multiply",
  "screen",
  "overlay",
  "darken",
  "lighten",
  "color-dodge",
  "color-burn",
  "hard-light",
  "soft-light",
  "difference",
  "exclusion",
  "hue",
  "saturation",
  "color",
  "luminosity",
] as const;

export type BlendMode = (typeof BLEND_MODES)[number];

export const COLOR_RAMPS: { key: ColorRamp; label: string; stops: string[] }[] = [
  { key: "viridis", label: "Viridis", stops: ["#440154", "#3b528b", "#21918c", "#5ec962", "#fde725"] },
  { key: "plasma", label: "Plasma", stops: ["#0d0887", "#7e03a8", "#cc4778", "#f89540", "#f0f921"] },
  { key: "magma", label: "Magma", stops: ["#000004", "#51127c", "#b73779", "#fc8961", "#fcfdbf"] },
  { key: "cividis", label: "Cividis", stops: ["#002051", "#414d6b", "#7c7b78", "#b9ac70", "#fdea45"] },
  { key: "blues", label: "Blues", stops: ["#eff6ff", "#93c5fd", "#3b82f6", "#1d4ed8", "#1e3a8a"] },
  { key: "teal", label: "Teal", stops: ["#f0fdfa", "#5eead4", "#14b8a6", "#0f766e", "#134e4a"] },
  { key: "ylgnbu", label: "YlGnBu", stops: ["#ffffd9", "#c7e9b4", "#41b6c4", "#225ea8", "#081d58"] },
  { key: "spectral", label: "Spectral", stops: ["#9e0142", "#f46d43", "#ffffbf", "#66c2a5", "#5e4fa2"] },
  { key: "rdylbu", label: "RdYlBu", stops: ["#a50026", "#f46d43", "#ffffbf", "#74add1", "#313695"] },
];

export const CLASSIFICATION_METHODS: { key: ClassificationMethod; label: string; hint: string }[] = [
  { key: "jenks", label: "Jenks Natural Breaks", hint: "Minimizes within-class variance" },
  { key: "quantile", label: "Quantile", hint: "Equal feature count per class" },
  { key: "equal_interval", label: "Equal Interval", hint: "Uniform numeric span per class" },
  { key: "std_dev", label: "Std. Deviation", hint: "Breaks centered around the mean" },
  { key: "categorical", label: "Categorical", hint: "Distinct palette per unique value" },
];

export interface BasemapDescriptor {
  key: BasemapKey;
  label: string;
  offline?: boolean;
  url?: string;
  subdomains?: string;
  maxZoom: number;
  /** Highest zoom the tile server actually provides; Leaflet overzooms beyond it. */
  maxNativeZoom?: number;
  attribution: string;
}

export const BASEMAPS: BasemapDescriptor[] = [
  {
    key: "offline",
    label: "Offline Grid",
    offline: true,
    maxZoom: 19,
    attribution: "Offline Graticule",
  },
  {
    key: "dark",
    label: "Dark",
    // Keyless: Esri Canvas Dark Gray (CARTO now requires an API key).
    url: "https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Dark_Gray_Base/MapServer/tile/{z}/{y}/{x}",
    maxZoom: 19,
    maxNativeZoom: 16,
    attribution: "Esri, HERE, Garmin, © OpenStreetMap contributors",
  },
  {
    key: "light",
    label: "Light",
    // Keyless: Esri Canvas Light Gray.
    url: "https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Light_Gray_Base/MapServer/tile/{z}/{y}/{x}",
    maxZoom: 19,
    maxNativeZoom: 16,
    attribution: "Esri, HERE, Garmin, © OpenStreetMap contributors",
  },
  {
    key: "osm",
    label: "OSM",
    url: "https://tile.openstreetmap.org/{z}/{x}/{y}.png",
    maxZoom: 19,
    attribution: "© OpenStreetMap contributors",
  },
  {
    key: "satellite",
    label: "Satellite",
    url: "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
    maxZoom: 19,
    attribution: "Esri, Maxar, Earthstar Geographics",
  },
  {
    key: "topo",
    label: "Topo",
    url: "https://{s}.tile.opentopomap.org/{z}/{x}/{y}.png",
    maxZoom: 19,
    maxNativeZoom: 17,
    attribution: "© OpenTopoMap (CC-BY-SA), © OpenStreetMap contributors",
  },
];
