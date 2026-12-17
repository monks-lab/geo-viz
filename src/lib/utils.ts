import { type ClassValue, clsx } from "clsx";
import { twMerge } from "tailwind-merge";
import type { AnimationLevel, CoordFormat, ThemeMode, UnitSystem } from "@/api/types";

export function cn(...inputs: ClassValue[]): string {
  return twMerge(clsx(inputs));
}

export function resolveEffectiveTheme(theme: ThemeMode): "dark" | "light" {
  if (theme === "system") {
    const prefersDark =
      typeof window !== "undefined" &&
      window.matchMedia?.("(prefers-color-scheme: dark)").matches;
    return prefersDark ? "dark" : "light";
  }
  return theme === "light" ? "light" : "dark";
}

export function prefersReducedMotion(animations: AnimationLevel): boolean {
  if (animations !== "full") return true;
  if (typeof window !== "undefined") {
    return Boolean(window.matchMedia?.("(prefers-reduced-motion: reduce)").matches);
  }
  return false;
}

/** Normalizes both Rust multiplier (0.85..1.20) and legacy percentage (85..120) to multiplier. */
export function normalizeFontScale(raw: number | undefined | null): number {
  if (typeof raw !== "number" || !Number.isFinite(raw) || raw <= 0) return 1.0;
  const multiplier = raw > 3 ? raw / 100 : raw;
  return Math.min(1.2, Math.max(0.85, Number(multiplier.toFixed(2))));
}

/**
 * Escapes HTML special characters for safe interpolation inside Leaflet
 * popups and permanent tooltips (prevents XSS from untrusted GIS attributes).
 */
export function escapeHtml(raw: unknown): string {
  const s =
    raw === null || raw === undefined
      ? ""
      : typeof raw === "object"
        ? JSON.stringify(raw)
        : String(raw);
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/**
 * Builds an XSS-safe HTML table for a GeoJSON feature's properties.
 * Both keys and values are strictly escaped.
 */
export function buildFeaturePopupHtml(properties: Record<string, unknown>): string {
  const entries = Object.entries(properties);
  if (entries.length === 0) return "";
  const rows = entries
    .map(
      ([k, v]) =>
        `<tr><td style="font-weight:600;color:var(--muted-foreground);white-space:nowrap">${escapeHtml(k)}</td><td style="font-family:var(--font-mono)">${escapeHtml(v)}</td></tr>`,
    )
    .join("");
  return `<div class="geoviz-popup-table"><table><thead><tr><th>Field</th><th>Value</th></tr></thead><tbody>${rows}</tbody></table></div>`;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatDistance(meters: number, unitSystem: UnitSystem = "metric"): string {
  if (!Number.isFinite(meters)) return "—";
  if (unitSystem === "imperial") {
    const feet = meters * 3.28084;
    if (feet >= 5280) return `${(feet / 5280).toFixed(2)} mi`;
    return `${feet.toFixed(1)} ft`;
  }
  if (unitSystem === "nautical") {
    const nm = meters / 1852;
    return nm >= 0.1 ? `${nm.toFixed(2)} nmi` : `${meters.toFixed(0)} m`;
  }
  return meters >= 1000 ? `${(meters / 1000).toFixed(2)} km` : `${meters.toFixed(1)} m`;
}

export function formatArea(sqMeters: number, unitSystem: UnitSystem = "metric"): string {
  if (!Number.isFinite(sqMeters)) return "—";
  if (unitSystem === "imperial") {
    const sqMiles = sqMeters / 2_589_988.11;
    if (sqMiles >= 0.5) return `${sqMiles.toFixed(3)} mi²`;
    const acres = sqMeters / 4046.85642;
    if (acres >= 1) return `${acres.toFixed(2)} ac`;
    return `${(sqMeters * 10.76391).toFixed(1)} ft²`;
  }
  if (unitSystem === "nautical") {
    const sqNm = sqMeters / (1852 * 1852);
    return `${sqNm.toFixed(3)} nmi²`;
  }
  if (sqMeters >= 1_000_000) return `${(sqMeters / 1_000_000).toFixed(3)} km²`;
  if (sqMeters >= 10_000) return `${(sqMeters / 10_000).toFixed(2)} ha`;
  return `${sqMeters.toFixed(1)} m²`;
}

function toDms(deg: number, isLat: boolean): string {
  const dir = isLat ? (deg >= 0 ? "N" : "S") : deg >= 0 ? "E" : "W";
  const abs = Math.abs(deg);
  const d = Math.floor(abs);
  const mFloat = (abs - d) * 60;
  const m = Math.floor(mFloat);
  const s = (mFloat - m) * 60;
  return `${d}°${String(m).padStart(2, "0")}'${s.toFixed(1).padStart(4, "0")}"${dir}`;
}

function toApproxUtm(lat: number, lng: number): string {
  if (lat < -80 || lat > 84) return `POLAR ${lat.toFixed(3)}°, ${lng.toFixed(3)}°`;
  const zone = Math.floor((lng + 180) / 6) + 1;
  const band = lat >= 0 ? "N" : "S";
  const a = 6378137.0;
  const f = 1 / 298.257223563;
  const k0 = 0.9996;
  const e2 = 2 * f - f * f;
  const ep2 = e2 / (1 - e2);
  const phi = (lat * Math.PI) / 180;
  const lam = (lng * Math.PI) / 180;
  const lam0 = (((zone - 1) * 6 - 180 + 3) * Math.PI) / 180;
  const N = a / Math.sqrt(1 - e2 * Math.sin(phi) ** 2);
  const T = Math.tan(phi) ** 2;
  const C = ep2 * Math.cos(phi) ** 2;
  const A = Math.cos(phi) * (lam - lam0);
  const M =
    a *
    ((1 - e2 / 4 - (3 * e2 ** 2) / 64 - (5 * e2 ** 3) / 256) * phi -
      ((3 * e2) / 8 + (3 * e2 ** 2) / 32 + (45 * e2 ** 3) / 1024) * Math.sin(2 * phi) +
      ((15 * e2 ** 2) / 256 + (45 * e2 ** 3) / 1024) * Math.sin(4 * phi) -
      ((35 * e2 ** 3) / 3072) * Math.sin(6 * phi));
  const easting =
    k0 *
      N *
      (A + ((1 - T + C) * A ** 3) / 6 + ((5 - 18 * T + T ** 2 + 72 * C - 58 * ep2) * A ** 5) / 120) +
    500000;
  let northing =
    k0 *
    (M +
      N *
        Math.tan(phi) *
        (A ** 2 / 2 +
          ((5 - T + 9 * C + 4 * C ** 2) * A ** 4) / 24 +
          ((61 - 58 * T + T ** 2 + 600 * C - 330 * ep2) * A ** 6) / 720));
  if (lat < 0) northing += 10_000_000;
  return `${zone}${band} ${Math.round(easting)}E ${Math.round(northing)}N`;
}

export function formatCoordinates(
  lat: number,
  lng: number,
  format: CoordFormat | string = "dd",
): string {
  if (!Number.isFinite(lat) || !Number.isFinite(lng)) return "—";
  const norm = String(format).toLowerCase();
  if (norm === "dms") return `${toDms(lat, true)}  ${toDms(lng, false)}`;
  if (norm === "utm") return toApproxUtm(lat, lng);
  return `${lat.toFixed(5)}°, ${lng.toFixed(5)}°`;
}

export function formatRelativeTime(iso: string): string {
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return "—";
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 60) return `${Math.max(1, diffSec)}s ago`;
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin}m ago`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `${diffHr}h ago`;
  return `${Math.floor(diffHr / 24)}d ago`;
}

export function sanitizeFilename(name: string): string {
  const withoutControl = Array.from(name)
    .filter((ch) => ch.charCodeAt(0) >= 32)
    .join("");
  const cleaned = withoutControl.replace(/[<>:"/\\|?*]+/g, "_").trim();
  return cleaned.length > 0 ? cleaned : "geoviz_export";
}

export function downloadTextFile(filename: string, content: string, mime = "text/plain;charset=utf-8"): void {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  setTimeout(() => {
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
  }, 100);
}

export async function readFileAsBase64(file: File): Promise<string> {
  const buffer = await file.arrayBuffer();
  const bytes = new Uint8Array(buffer);
  const chunk = 0x8000;
  let binary = "";
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}
