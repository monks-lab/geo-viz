import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import {
  HttpBridgeTransport,
  isTauriRuntime,
  resolveBridgeToken,
  setTransport,
  invokeCommand,
  type GeoVizTransport,
} from "@/api/transport";

describe("Dual-Mode Transport Layer", () => {
  const originalFetch = globalThis.fetch;

  beforeEach(() => {
    setTransport(null);
    sessionStorage.clear();
    delete window.__TAURI_INTERNALS__;
    delete window.__TAURI__;
    delete window.__GEOVIZ_TOKEN__;
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
    setTransport(null);
  });

  it("detects non-Tauri browser environment by default", () => {
    expect(isTauriRuntime()).toBe(false);
    window.__TAURI_INTERNALS__ = { invoke: () => {} };
    expect(isTauriRuntime()).toBe(true);
  });

  it("HttpBridgeTransport posts snake_case payload with Bearer and X-GeoViz-Token headers and decodes raw JSON", async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ dataset_count: 3, layer_count: 2 }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      }),
    );
    globalThis.fetch = fetchMock;

    const transport = new HttpBridgeTransport("http://127.0.0.1:4123/", () => "secret-tok");
    expect(transport.mode).toBe("http-bridge");

    const res = await transport.invoke<{ dataset_count: number }>("get_database_stats", {
      limit: 10,
    });

    expect(res.dataset_count).toBe(3);
    expect(fetchMock).toHaveBeenCalledWith(
      "http://127.0.0.1:4123/api/invoke/get_database_stats",
      expect.objectContaining({
        method: "POST",
        headers: expect.objectContaining({
          Authorization: "Bearer secret-tok",
          "X-GeoViz-Token": "secret-tok",
          "Content-Type": "application/json",
        }),
        body: JSON.stringify({ limit: 10 }),
      }),
    );
  });

  it("HttpBridgeTransport surfaces structured { error } messages on non-2xx responses", async () => {
    globalThis.fetch = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ error: "PRAGMA statements are disallowed" }), { status: 400 }),
    );
    const transport = new HttpBridgeTransport("http://127.0.0.1:4123", () => null);
    await expect(transport.invoke("execute_sql_query", { sql: "PRAGMA x" })).rejects.toThrow(
      "PRAGMA statements are disallowed",
    );
  });

  it("HttpBridgeTransport unwraps optional { ok, data } envelopes cleanly", async () => {
    globalThis.fetch = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ ok: true, data: { feature_count: 42 } }), { status: 200 }),
    );
    const transport = new HttpBridgeTransport("http://127.0.0.1:4123", () => null);
    const res = await transport.invoke<{ feature_count: number }>("convert_format", {});
    expect(res.feature_count).toBe(42);
  });

  it("resolves bridge token from window global or sessionStorage", () => {
    sessionStorage.setItem("geoviz_token", "stored-token");
    expect(resolveBridgeToken()).toBe("stored-token");
    window.__GEOVIZ_TOKEN__ = "injected-token";
    expect(resolveBridgeToken()).toBe("injected-token");
  });

  it("routes invokeCommand through custom injected transport", async () => {
    const mockTransport: GeoVizTransport = {
      mode: "tauri",
      invoke: vi.fn().mockResolvedValue({ ok: 1 }),
    };
    setTransport(mockTransport);
    const out = await invokeCommand<{ ok: number }>("list_layers", { a: 1 });
    expect(out.ok).toBe(1);
    expect(mockTransport.invoke).toHaveBeenCalledWith("list_layers", { a: 1 });
  });
});
