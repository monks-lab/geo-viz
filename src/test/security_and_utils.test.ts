import { describe, it, expect } from "vitest";
import { resolveClassColor } from "@/components/map/LeafletCanvas";
import {
  buildFeaturePopupHtml,
  escapeHtml,
  formatArea,
  formatBytes,
  formatCoordinates,
  formatDistance,
  normalizeFontScale,
  sanitizeFilename,
} from "@/lib/utils";

describe("XSS Security & Geospatial Formatters", () => {
  it("escapes BOTH malicious property keys and values in Leaflet popup HTML", () => {
    const html = buildFeaturePopupHtml({
      '<img src=x onerror="alert(1)">': "<script>steal()</script>",
      "safe'key": 'quote" & <tag>',
    });

    expect(html).not.toContain("<img");
    expect(html).not.toContain("<script>");
    expect(html).toContain("&lt;img src=x onerror=&quot;alert(1)&quot;&gt;");
    expect(html).toContain("&lt;script&gt;steal()&lt;/script&gt;");
    expect(html).toContain("safe&#39;key");
    expect(html).toContain("quote&quot; &amp; &lt;tag&gt;");
  });

  it("escapeHtml safely handles null, undefined, numbers, and objects", () => {
    expect(escapeHtml(null)).toBe("");
    expect(escapeHtml(undefined)).toBe("");
    expect(escapeHtml(42)).toBe("42");
    expect(escapeHtml({ a: "<b>" })).toBe("{&quot;a&quot;:&quot;&lt;b&gt;&quot;}");
  });

  it("formats coordinates across DD, DMS, and UTM modes (case-insensitive for Rust wire values)", () => {
    expect(formatCoordinates(46.5197, 6.6323, "DD")).toBe("46.51970°, 6.63230°");
    expect(formatCoordinates(46.5197, 6.6323, "DMS")).toContain("46°31'");
    expect(formatCoordinates(46.5197, 6.6323, "dms")).toContain("N");
    expect(formatCoordinates(46.5197, 6.6323, "UTM")).toMatch(/^32N \d+E \d+N$/);
  });

  it("matches categorical ClassBreak.category even when label includes feature count suffix", () => {
    const color = resolveClassColor(
      {
        field: "land_use",
        method: "categorical",
        breaks: [
          { min: 0, max: 0, color: "#34d399", label: "Park (8)", category: "Park" },
          { min: 1, max: 1, color: "#38bdf8", label: "Residential (12)", category: "Residential" },
        ],
      },
      { land_use: "Residential" },
    );
    expect(color).toBe("#38bdf8");
  });

  it("normalizes both Rust multiplier (1.0) and legacy percentage (100) font_scale", () => {
    expect(normalizeFontScale(1.0)).toBe(1.0);
    expect(normalizeFontScale(1.15)).toBe(1.15);
    expect(normalizeFontScale(100)).toBe(1.0);
    expect(normalizeFontScale(115)).toBe(1.15);
    expect(normalizeFontScale(0.2)).toBe(0.85);
  });

  it("formats distances and areas across metric, imperial, and nautical units", () => {
    expect(formatDistance(1500, "metric")).toBe("1.50 km");
    expect(formatDistance(250, "metric")).toBe("250.0 m");
    expect(formatDistance(1609.344, "imperial")).toBe("1.00 mi");
    expect(formatDistance(1852, "nautical")).toBe("1.00 nmi");

    expect(formatArea(2_500_000, "metric")).toBe("2.500 km²");
    expect(formatArea(50_000, "metric")).toBe("5.00 ha");
    expect(formatArea(4046.85642, "imperial")).toBe("1.00 ac");
  });

  it("sanitizes filenames and formats byte sizes cleanly", () => {
    expect(sanitizeFilename('bad/name:with*chars?"<>|')).toBe("bad_name_with_chars_");
    expect(sanitizeFilename("   ")).toBe("geoviz_export");
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(2048)).toBe("2.0 KB");
    expect(formatBytes(5 * 1024 * 1024)).toBe("5.00 MB");
  });
});
