import { invoke as tauriCoreInvoke } from "@tauri-apps/api/core";

export type TransportMode = "tauri" | "http-bridge";

export interface GeoVizTransport {
  readonly mode: TransportMode;
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: { invoke?: unknown };
    __TAURI__?: { core?: { invoke?: unknown }; invoke?: unknown };
    __GEOVIZ_TOKEN__?: string;
    __GEOVIZ_BRIDGE_URL__?: string;
  }
}

export function isTauriRuntime(): boolean {
  if (typeof window === "undefined") return false;
  return Boolean(
    window.__TAURI_INTERNALS__ ||
      (window.__TAURI__ && (window.__TAURI__.core?.invoke || window.__TAURI__.invoke)),
  );
}

export function resolveBridgeToken(): string | null {
  if (typeof window === "undefined") return null;
  if (window.__GEOVIZ_TOKEN__) return window.__GEOVIZ_TOKEN__;
  try {
    const params = new URLSearchParams(window.location.search);
    const fromQuery = params.get("token");
    if (fromQuery) {
      sessionStorage.setItem("geoviz_token", fromQuery);
      return fromQuery;
    }
    const stored = sessionStorage.getItem("geoviz_token");
    if (stored) return stored;
  } catch {
    // sessionStorage unavailable
  }
  const envToken = import.meta.env?.VITE_BRIDGE_TOKEN as string | undefined;
  return envToken || null;
}

export function resolveBridgeBaseUrl(): string {
  if (typeof window !== "undefined" && window.__GEOVIZ_BRIDGE_URL__) {
    return window.__GEOVIZ_BRIDGE_URL__.replace(/\/+$/, "");
  }
  const envUrl = import.meta.env?.VITE_BRIDGE_URL as string | undefined;
  if (envUrl) return envUrl.replace(/\/+$/, "");
  return "";
}

export class TauriTransport implements GeoVizTransport {
  readonly mode: TransportMode = "tauri";

  async invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    return tauriCoreInvoke<T>(command, args ?? {});
  }
}

export class HttpBridgeTransport implements GeoVizTransport {
  readonly mode: TransportMode = "http-bridge";
  private readonly baseUrl: string;
  private readonly tokenProvider: () => string | null;

  constructor(baseUrl?: string, tokenProvider?: () => string | null) {
    this.baseUrl = (baseUrl ?? resolveBridgeBaseUrl()).replace(/\/+$/, "");
    this.tokenProvider = tokenProvider ?? resolveBridgeToken;
  }

  async invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    const headers: Record<string, string> = {
      "Content-Type": "application/json",
      Accept: "application/json",
    };
    const token = this.tokenProvider();
    if (token) {
      headers["Authorization"] = `Bearer ${token}`;
      headers["X-GeoViz-Token"] = token;
    }

    const url = `${this.baseUrl}/api/invoke/${encodeURIComponent(command)}`;
    const response = await fetch(url, {
      method: "POST",
      headers,
      body: JSON.stringify(args ?? {}),
    });

    const text = await response.text();
    let parsed: unknown = null;
    if (text.length > 0) {
      try {
        parsed = JSON.parse(text);
      } catch {
        if (!response.ok) {
          throw new Error(text || `HTTP ${response.status} invoking ${command}`);
        }
        return text as unknown as T;
      }
    }

    if (!response.ok) {
      const msg =
        parsed && typeof parsed === "object" && "error" in parsed
          ? String((parsed as { error: unknown }).error)
          : `HTTP ${response.status} invoking ${command}`;
      throw new Error(msg);
    }

    // Unwrap optional { ok, data, error } envelope if returned by bridge, else return raw JSON T
    if (
      parsed &&
      typeof parsed === "object" &&
      "ok" in parsed &&
      typeof (parsed as { ok: unknown }).ok === "boolean"
    ) {
      const env = parsed as { ok: boolean; data?: T; error?: string };
      if (!env.ok) throw new Error(env.error || `Command ${command} failed`);
      return env.data as T;
    }

    return parsed as T;
  }
}

let activeTransport: GeoVizTransport | null = null;

export function getTransport(): GeoVizTransport {
  if (!activeTransport) {
    activeTransport = isTauriRuntime() ? new TauriTransport() : new HttpBridgeTransport();
  }
  return activeTransport;
}

export function setTransport(transport: GeoVizTransport | null): void {
  activeTransport = transport;
}

export async function invokeCommand<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  return getTransport().invoke<T>(command, args);
}
