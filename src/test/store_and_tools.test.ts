import { describe, it, expect, vi, beforeEach } from "vitest";
import { setTransport } from "@/api/transport";
import { DEFAULT_SETTINGS } from "@/api/types";
import {
  buildToolCommandArgs,
  bufferMetersToLogSlider,
  logSliderToBufferMeters,
} from "@/components/calculations/CalculationWorkspace";
import { createDefaultToolDraft } from "@/lib/toolCatalog";
import { mergeSettings, useGeoStore } from "@/store/useGeoStore";

describe("Zustand Store & Tool Parameter Isolation", () => {
  const invokeMock = vi.fn();

  beforeEach(() => {
    invokeMock.mockReset();
    localStorage.clear();
    setTransport({ mode: "http-bridge", invoke: invokeMock });
    useGeoStore.setState({
      initialized: false,
      layers: [],
      datasets: [],
      rasters: [],
      bookmarks: [],
      tabs: [],
      recentRuns: [],
      tabDrafts: {},
      tabResults: {},
      settings: DEFAULT_SETTINGS,
      activeTabId: null,
      activeLayerId: null,
      error: null,
    });
  });

  it("isolates Topology rule defaults from Overlay operation (prevents v3 intersection crash)", () => {
    const draft = createDefaultToolDraft("ds-1", 24);
    const overlayPayload = buildToolCommandArgs("overlay", draft, "tab-1");
    const topologyPayload = buildToolCommandArgs("topology_check", draft, "tab-1");

    expect(overlayPayload.command).toBe("run_overlay_tool");
    expect(overlayPayload.args.operation).toBe("intersection");

    expect(topologyPayload.command).toBe("run_topology_tool");
    expect(topologyPayload.args.operation).toBe("must_not_overlap");
  });

  it("serializes all previously hidden v3 tool parameters cleanly", () => {
    const draft = {
      ...createDefaultToolDraft("ds-src", 32),
      perFeature: true,
      restrictToPolygons: true,
      spatialRelation: "within" as const,
      distanceTargetId: "ds-tgt",
      bufferDistance: 12000,
    };

    expect(buildToolCommandArgs("buffer", draft, "t1").args).toMatchObject({
      distance_meters: 12000,
      steps: 32,
    });
    expect(buildToolCommandArgs("convex_hull", draft, "t1").args.per_feature).toBe(true);
    expect(buildToolCommandArgs("bbox", draft, "t1").args.per_feature).toBe(true);
    expect(buildToolCommandArgs("random_points", draft, "t1").args.restrict_to_polygons).toBe(true);
    expect(buildToolCommandArgs("spatial_query", draft, "t1").args.spatial_relation).toBe("within");
    expect(buildToolCommandArgs("distance_matrix", draft, "t1").args).toMatchObject({
      source_dataset_id: "ds-src",
      target_dataset_id: "ds-tgt",
    });
  });

  it("maintains strictly isolated drafts and results per calculation tab", async () => {
    invokeMock.mockResolvedValue(undefined);
    useGeoStore.setState({
      tabs: [
        { id: "tab-a", title: "Workspace 1", active_tool: "buffer", created_at: "", updated_at: "" },
        { id: "tab-b", title: "Workspace 2", active_tool: "overlay", created_at: "", updated_at: "" },
      ],
      activeTabId: "tab-a",
      tabDrafts: {
        "tab-a": createDefaultToolDraft("ds-a", 16),
        "tab-b": createDefaultToolDraft("ds-b", 24),
      },
    });

    useGeoStore.getState().updateTabDraft("tab-a", { bufferDistance: 99000 });
    useGeoStore.getState().setTabOutput("tab-a", {
      result: {
        tool_name: "buffer",
        output_geojson: '{"type":"FeatureCollection","features":[]}',
        feature_count: 5,
        execution_time_ms: 12,
        summary_metrics: {},
        layer_name: "Buffer A",
      },
      inputLabel: "Layer A",
      addedToMap: false,
    });

    expect(useGeoStore.getState().tabDrafts["tab-a"].bufferDistance).toBe(99000);
    expect(useGeoStore.getState().tabDrafts["tab-b"].bufferDistance).toBe(25000);
    expect(useGeoStore.getState().tabResults["tab-a"]?.result.feature_count).toBe(5);
    expect(useGeoStore.getState().tabResults["tab-b"]).toBeUndefined();
  });

  it("persists settings to Rust and updates DOM theme & accent attributes", async () => {
    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "save_settings") return args?.settings;
      if (cmd === "reset_settings") return DEFAULT_SETTINGS;
      return null;
    });

    await useGeoStore.getState().updateSettings({ theme: "light", accent: "emerald" });
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
    expect(document.documentElement.getAttribute("data-accent")).toBe("emerald");
    expect(invokeMock).toHaveBeenCalledWith(
      "save_settings",
      expect.objectContaining({
        settings: expect.objectContaining({ theme: "light", accent: "emerald" }),
      }),
    );

    await useGeoStore.getState().resetSettings();
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    expect(document.documentElement.getAttribute("data-accent")).toBe("ocean");
  });

  it("normalizes Rust AppSettings defaults (font_scale=1.0, coord_format='DD') and bumps datasetVersions on cache invalidation", () => {
    const merged = mergeSettings({
      font_scale: 1.0,
      coord_format: "DD" as unknown as "dd",
    });
    expect(merged.font_scale).toBe(1.0);
    expect(merged.coord_format).toBe("dd");

    expect(useGeoStore.getState().datasetVersions["ds-1"]).toBeUndefined();
    useGeoStore.getState().invalidateDatasetCache("ds-1");
    expect(useGeoStore.getState().datasetVersions["ds-1"]).toBe(1);
    useGeoStore.getState().invalidateDatasetCache("ds-1");
    expect(useGeoStore.getState().datasetVersions["ds-1"]).toBe(2);
  });

  it("maps Buffer distance logarithmically between 100 m and 250,000 m with fine sub-km precision", () => {
    expect(bufferMetersToLogSlider(100)).toBe(0);
    expect(bufferMetersToLogSlider(250000)).toBe(1000);
    expect(logSliderToBufferMeters(0)).toBe(100);
    expect(logSliderToBufferMeters(1000)).toBe(250000);

    // Sub-kilometer range [100..1000 m] gets ~29% of slider travel for smooth fine control
    const pos1km = bufferMetersToLogSlider(1000);
    expect(pos1km).toBeGreaterThanOrEqual(280);
    expect(pos1km).toBeLessThanOrEqual(310);
    expect(logSliderToBufferMeters(pos1km)).toBe(1000);

    // Round-trip accuracy across orders of magnitude
    for (const meters of [250, 500, 1000, 5000, 25000, 100000]) {
      const roundTripped = logSliderToBufferMeters(bufferMetersToLogSlider(meters));
      expect(Math.abs(roundTripped - meters) / meters).toBeLessThan(0.05);
    }
  });
});
