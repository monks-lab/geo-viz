import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { setTransport } from "@/api/transport";
import { DEFAULT_SETTINGS } from "@/api/types";
import { TooltipProvider } from "@/components/ui/primitives";
import { FormatConverterView } from "@/components/converter/FormatConverterView";
import { SettingsPage } from "@/components/settings/SettingsPage";
import { CommandPalette, commandPaletteFilter } from "@/components/layout/CommandPalette";
import { LayerSidebar } from "@/components/map/LayerSidebar";
import { CalculationWorkspace } from "@/components/calculations/CalculationWorkspace";
import { cleanMetricHeader, TelemetryPanel } from "@/components/calculations/TelemetryPanel";
import { AttributeTableDrawer } from "@/components/table/AttributeTableDrawer";
import { DatabaseStudio } from "@/components/database/DatabaseStudio";
import { App } from "@/App";
import { useGeoStore } from "@/store/useGeoStore";

describe("UI Component Integration Suite", () => {
  const invokeMock = vi.fn();

  beforeEach(() => {
    invokeMock.mockReset();
    setTransport({ mode: "http-bridge", invoke: invokeMock });
    useGeoStore.setState({
      initialized: true,
      activeView: "map",
      commandPaletteOpen: false,
      tableOpen: true,
      settings: DEFAULT_SETTINGS,
      stats: {
        dataset_count: 2,
        layer_count: 2,
        raster_count: 1,
        calculation_count: 4,
        db_size_bytes: 65536,
        wal_mode: true,
      },
      datasets: [
        {
          id: "ds-cities",
          name: "World Cities",
          format: "geojson",
          feature_count: 2,
          geom_types: ["Point"],
          properties_schema: [
            { name: "name", field_type: "string" },
            { name: "pop", field_type: "number" },
          ],
          created_at: new Date().toISOString(),
          updated_at: new Date().toISOString(),
        },
      ],
      layers: [
        {
          id: "layer-cities",
          dataset_id: "ds-cities",
          name: "World Cities",
          is_visible: true,
          opacity: 1,
          z_index: 0,
          created_at: new Date().toISOString(),
          style: {
            fill_color: "#0284c7",
            fill_opacity: 0.4,
            stroke_color: "#38bdf8",
            stroke_width: 2,
            stroke_opacity: 0.9,
            point_radius: 6,
            shape_type: "point",
          },
        },
      ],
      rasters: [],
      bookmarks: [],
      activeLayerId: "layer-cities",
      activeFeatureIndex: null,
      systemInfo: {
        app_version: "4.0.0",
        rust_edition: "2021",
        sqlite_version: "3.46.0",
        cpu_threads: 8,
        wal_enabled: true,
        active_mode: "http-bridge",
      },
    });
  });

  it("FormatConverterView converts GeoJSON to CSV via Rust convert_format and displays feature count", async () => {
    invokeMock.mockResolvedValue({
      output: "name,lon,lat\nParis,2.35,48.85",
      feature_count: 1,
      warnings: [],
    });

    render(<FormatConverterView />);

    const sourceInput = screen.getByLabelText("Source content");
    fireEvent.change(sourceInput, {
      target: {
        value: '{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Point","coordinates":[2.35,48.85]},"properties":{"name":"Paris"}}]}',
      },
    });

    fireEvent.click(screen.getByRole("button", { name: /Convert GEOJSON/i }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "convert_format",
        expect.objectContaining({ input_format: "geojson", output_format: "csv" }),
      );
      expect(screen.getByLabelText("Converted output")).toHaveValue("name,lon,lat\nParis,2.35,48.85");
      expect(screen.getByText("1 features")).toBeInTheDocument();
    });
  });

  it("SettingsPage updates settings in SQLite and renders System Diagnostics", async () => {
    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "save_settings") return args?.settings;
      return DEFAULT_SETTINGS;
    });

    render(<SettingsPage />);

    fireEvent.change(screen.getByLabelText("Color Theme"), { target: { value: "light" } });
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "save_settings",
        expect.objectContaining({ settings: expect.objectContaining({ theme: "light" }) }),
      );
    });

    fireEvent.click(screen.getByRole("button", { name: /Shortcuts & System/i }));
    expect(screen.getByText("3.46.0")).toBeInTheDocument();
    expect(screen.getByText("4.0.0")).toBeInTheDocument();
  });

  it("CommandPalette opens on Ctrl+K and navigates to Settings", async () => {
    render(
      <TooltipProvider>
        <CommandPalette />
      </TooltipProvider>,
    );

    expect(screen.queryByRole("dialog", { name: /Command palette/i })).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    expect(screen.getByRole("dialog", { name: /Command palette/i })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("option", { name: /^Settings$/i }));
    expect(useGeoStore.getState().activeView).toBe("settings");
  });

  it("DatabaseStudio displays live stats & stored datasets (fixes v3 empty sidebar) and runs SQL", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_database_stats") {
        return {
          dataset_count: 2,
          layer_count: 2,
          raster_count: 1,
          calculation_count: 4,
          db_size_bytes: 65536,
          wal_mode: true,
        };
      }
      if (cmd === "execute_sql_query") {
        return {
          columns: ["id", "name"],
          rows: [["ds-cities", "World Cities"]],
          row_count: 1,
          truncated: false,
          execution_time_ms: 2,
        };
      }
      return null;
    });

    render(<DatabaseStudio />);

    expect(screen.getByText("64.0 KB")).toBeInTheDocument();
    expect(screen.getByText("World Cities")).toBeInTheDocument();
    expect(screen.getByText("WAL")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Execute/i }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("execute_sql_query", expect.any(Object));
      expect(screen.getByText("2 ms")).toBeInTheDocument();
    });
  });

  it("AttributeTableDrawer queries backend features and computes column stats", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "query_dataset_features") {
        return {
          total_count: 2,
          filtered_count: 2,
          columns: [
            { name: "name", data_type: "string" },
            { name: "pop", data_type: "number" },
          ],
          rows: [
            { index: 0, geom_type: "Point", centroid: [2.35, 48.85], properties: { name: "Paris", pop: 2161000 } },
            { index: 1, geom_type: "Point", centroid: [13.4, 52.52], properties: { name: "Berlin", pop: 3645000 } },
          ],
        };
      }
      if (cmd === "compute_column_stats") {
        return {
          field: "pop",
          count: 2,
          null_count: 0,
          numeric_count: 2,
          distinct_count: 2,
          min: 2161000,
          max: 3645000,
          mean: 2903000,
          median: 2903000,
          std_dev: 742000,
          sum: 5806000,
        };
      }
      return null;
    });

    render(<AttributeTableDrawer />);

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "query_dataset_features",
        expect.objectContaining({ dataset_id: "ds-cities" }),
      );
      expect(screen.getByText("2 / 2 features")).toBeInTheDocument();
    });

    fireEvent.change(screen.getByLabelText("Column statistics field"), { target: { value: "pop" } });
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("compute_column_stats", {
        dataset_id: "ds-cities",
        field: "pop",
      });
      expect(screen.getByText("5806000.00")).toBeInTheDocument();
      expect(screen.getByText("2161000.00")).toBeInTheDocument();
      expect(screen.getByText("3645000.00")).toBeInTheDocument();
    });
  });

  it("commandPaletteFilter rejects loose subsequences while matching prefixes & substrings", () => {
    expect(commandPaletteFilter("Open Settings", "settings")).toBeGreaterThan(0.8);
    expect(
      commandPaletteFilter("Shortest Path Network Analysis Dijkstra / A* routing", "settings"),
    ).toBe(0);
    expect(
      commandPaletteFilter("Spatial Statistics Moran's I Global autocorrelation", "settings"),
    ).toBe(0);
    expect(
      commandPaletteFilter("Contour Lines Raster & Terrain Marching-squares isolines", "contour"),
    ).toBeGreaterThan(0.8);
  });

  it("LayerSidebar renders full-name title tooltip and TelemetryPanel deduplicates KPI headers", () => {
    Object.defineProperty(window, "innerWidth", { writable: true, configurable: true, value: 1280 });
    useGeoStore.setState({
      layers: [
        {
          id: "layer-buf",
          dataset_id: "ds-cities",
          name: "Buffer (50km) World Cities",
          is_visible: true,
          opacity: 1,
          z_index: 0,
          created_at: new Date().toISOString(),
          style: {
            fill_color: "#0284c7",
            fill_opacity: 0.4,
            stroke_color: "#38bdf8",
            stroke_width: 2,
            stroke_opacity: 0.9,
            point_radius: 6,
            shape_type: "polygon",
          },
        },
      ],
    });

    render(
      <TooltipProvider>
        <LayerSidebar />
      </TooltipProvider>,
    );

    const nameEl = screen.getByText("Buffer (50km) World Cities");
    expect(nameEl).toHaveAttribute("title", "Buffer (50km) World Cities");

    expect(cleanMetricHeader("Total Buffered Area Area (km²)", null)).toEqual({
      title: "Total Buffered Area",
      unitBadge: "km²",
    });
    expect(cleanMetricHeader("Total Buffered Area (km²)", "km²")).toEqual({
      title: "Total Buffered Area",
      unitBadge: "km²",
    });
  });

  it("App mounts Sonner Toaster at top-right so toasts never occlude the bottom FloatingDock", () => {
    useGeoStore.setState({ activeView: "settings" });
    const { container } = render(<App />);
    const toasterSection = container.querySelector('section[aria-label^="Notifications"]');
    expect(toasterSection).not.toBeNull();
    expect(container.querySelector('[data-y-position="bottom"]')).toBeNull();
  });

  it("SettingsPage uses accessible label htmlFor, cleaned copy, and 2-step destructive confirmations", async () => {
    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "save_settings") return args?.settings;
      if (cmd === "reset_settings") return DEFAULT_SETTINGS;
      if (cmd === "clear_calculation_history") return 0;
      if (cmd === "delete_raster") return true;
      return null;
    });

    useGeoStore.setState({
      rasters: [
        {
          id: "rast-1",
          name: "Alpine DEM",
          width: 256,
          height: 256,
          cell_size_m: 30,
          bbox: [7, 46, 8, 47],
          created_at: new Date().toISOString(),
        },
      ],
    });

    render(<SettingsPage />);

    // Copy cleanup & accessible <label htmlFor>
    expect(screen.getByText("Saved automatically.")).toBeInTheDocument();
    const themeSelect = screen.getByLabelText("Color Theme");
    expect(themeSelect.tagName).toBe("SELECT");
    expect(screen.getByRole("option", { name: "Onyx Dark" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "Warm Off-White" })).toBeInTheDocument();
    expect(screen.getByLabelText("Interface Animations")).toBeInTheDocument();

    // 2-step confirmation for Reset All Defaults
    fireEvent.click(screen.getByRole("button", { name: /Reset All Defaults/i }));
    expect(invokeMock).not.toHaveBeenCalledWith("reset_settings", expect.anything());
    expect(screen.getByRole("button", { name: "Confirm?" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("button", { name: "Confirm?" })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Reset All Defaults/i }));
    fireEvent.click(screen.getByRole("button", { name: "Confirm?" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("reset_settings", undefined);
    });

    // 2-step confirmation for Clear History & Delete Raster
    fireEvent.click(screen.getByRole("button", { name: /Data & Backup/i }));
    fireEvent.click(screen.getByRole("button", { name: "Clear History" }));
    expect(invokeMock).not.toHaveBeenCalledWith("clear_calculation_history", expect.anything());
    fireEvent.click(screen.getByRole("button", { name: "Confirm?" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("clear_calculation_history", undefined);
    });

    fireEvent.click(screen.getByRole("button", { name: "Delete raster Alpine DEM" }));
    expect(invokeMock).not.toHaveBeenCalledWith("delete_raster", expect.anything());
    fireEvent.click(screen.getByRole("button", { name: "Confirm?" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("delete_raster", { id: "rast-1" });
    });

    // Single-Key Map Shortcuts toggle in Shortcuts section
    fireEvent.click(screen.getByRole("button", { name: /Shortcuts & System/i }));
    const shortcutSwitch = screen.getByLabelText("Single-Key Map Shortcuts");
    expect(shortcutSwitch).toBeInTheDocument();
  });

  it("TelemetryPanel requires 2-step confirmation before clearing history and renders runtime statically", async () => {
    const onClear = vi.fn().mockResolvedValue(undefined);
    render(
      <TelemetryPanel
        output={{
          result: {
            tool_name: "buffer",
            output_geojson: '{"type":"FeatureCollection","features":[]}',
            feature_count: 12,
            execution_time_ms: 42,
            summary_metrics: {},
            layer_name: "Buffer Result",
          },
          inputLabel: "World Cities",
          addedToMap: false,
        }}
        recentRuns={[
          {
            id: "run-1",
            tab_id: "tab-1",
            tool_name: "buffer",
            parameters_json: "{}",
            result_summary_json: "{}",
            execution_time_ms: 42,
            created_at: new Date().toISOString(),
          },
        ]}
        maxPreviewRows={100}
        animationsOff={true}
        onAddToMap={async () => {}}
        onClearHistory={onClear}
      />,
    );

    // Runtime is static (no data-gsap-count attribute)
    const runtimeCard = screen.getAllByText("42 ms").find((el) => el.className.includes("text-base"));
    expect(runtimeCard).toBeDefined();
    expect(runtimeCard).not.toHaveAttribute("data-gsap-count");

    // 2-step confirmation for Clear recent runs
    fireEvent.click(screen.getByRole("button", { name: "Clear recent runs" }));
    expect(onClear).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Confirm?" }));
    await waitFor(() => {
      expect(onClear).toHaveBeenCalledTimes(1);
    });
  });

  it("DatabaseStudio shows empty state before first run and confirms before overwriting custom SQL", () => {
    render(<DatabaseStudio />);

    expect(screen.getByText("Run a query to inspect results")).toBeInTheDocument();

    const editor = screen.getByLabelText("SQL query editor");
    fireEvent.change(editor, { target: { value: "SELECT name FROM datasets WHERE feature_count > 10;" } });

    fireEvent.click(screen.getByRole("button", { name: "Layers" }));
    expect(screen.getByText(/Replace your custom SQL query/i)).toBeInTheDocument();
    expect(editor).toHaveValue("SELECT name FROM datasets WHERE feature_count > 10;");

    fireEvent.click(screen.getByRole("button", { name: "Replace" }));
    expect(editor).toHaveValue(
      "SELECT id, name, is_visible, opacity, z_index FROM layers ORDER BY z_index DESC;",
    );
  });

  it("CalculationWorkspace associates ParamField labels via htmlFor and explains disabled Run state", () => {
    useGeoStore.setState({
      datasets: [],
      tabs: [{ id: "tab-1", title: "Workspace 1", active_tool: "buffer", created_at: "", updated_at: "" }],
      activeTabId: "tab-1",
      tabDrafts: {},
      tabResults: {},
    });

    render(
      <TooltipProvider>
        <CalculationWorkspace />
      </TooltipProvider>,
    );

    const datasetSelect = screen.getByLabelText("Input Vector Dataset");
    expect(datasetSelect.tagName).toBe("SELECT");
    const radiusInput = screen.getByLabelText("Buffer Radius");
    expect(radiusInput.tagName).toBe("INPUT");

    const runBtn = screen.getByRole("button", { name: /Run Buffer/i });
    expect(runBtn).toBeDisabled();
    expect(screen.getByText(/Import or load a vector dataset first to run this tool/i)).toBeInTheDocument();
  });
});
