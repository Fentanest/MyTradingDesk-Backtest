import { apiGet, getStoredTradeMode, getStoredUserId, getWsBase } from "./client";

function createRealtimeClientId() {
  if (typeof globalThis !== "undefined" && globalThis.crypto && typeof globalThis.crypto.randomUUID === "function") {
    return globalThis.crypto.randomUUID();
  }
  return `rt-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

export interface RealtimeMessage {
  type: string;
  tr_id?: string;
  tr_key?: string;
  [key: string]: unknown;
}

export interface RealtimeCatalogEntry {
  key: string;
  category: string;
  slug: string;
  title: string;
  tr_id_real: string;
  tr_id_paper: string;
  stream_kind: string;
  columns: string[];
}

export interface RealtimeCatalogResponse {
  status: "success" | "error";
  count?: number;
  data?: RealtimeCatalogEntry | RealtimeCatalogEntry[];
  message?: string;
}

export interface RealtimeCatalogQuery {
  category?: string;
  stream_kind?: string;
}

export interface RealtimeSocketHandlers {
  onOpen?: () => void;
  onClose?: (event: CloseEvent) => void;
  onError?: (event: Event) => void;
  onMessage?: (message: RealtimeMessage) => void;
}

export class RealtimeSocket {
  private ws: WebSocket | null = null;
  private readonly clientId = createRealtimeClientId();

  constructor(private readonly handlers: RealtimeSocketHandlers = {}) {}

  connect(mode?: string): WebSocket {
    if (
      this.ws &&
      (this.ws.readyState === WebSocket.OPEN ||
        this.ws.readyState === WebSocket.CONNECTING)
    ) {
      return this.ws;
    }

    const tradeMode = mode || getStoredTradeMode() || "prod";
    const userId = getStoredUserId() || "default";
    const params = new URLSearchParams();
    if (tradeMode) {
      params.set("mode", tradeMode);
    }
    if (userId) {
      params.set("user", userId);
    }
    params.set("client", this.clientId);
    const query = params.toString() ? `?${params.toString()}` : "";
    const ws = new WebSocket(`${getWsBase()}/api/realtime${query}`);

    ws.onopen = () => this.handlers.onOpen?.();
    ws.onclose = (event) => this.handlers.onClose?.(event);
    ws.onerror = (event) => this.handlers.onError?.(event);
    ws.onmessage = (event) => {
      try {
        const message = JSON.parse(event.data) as RealtimeMessage;
        this.handlers.onMessage?.(message);
      } catch {
        this.handlers.onMessage?.({
          type: "raw",
          raw_body: event.data,
        });
      }
    };

    this.ws = ws;
    return ws;
  }

  subscribe(trId: string, trKey: string): void {
    this.sendCommand("subscribe", trId, trKey);
  }

  unsubscribe(trId: string, trKey: string): void {
    this.sendCommand("unsubscribe", trId, trKey);
  }

  ping(): void {
    this.ensureOpen().send(JSON.stringify({ action: "ping" }));
  }

  close(code?: number, reason?: string): void {
    this.ws?.close(code, reason);
    this.ws = null;
  }

  isConnected(): boolean {
    return this.ws?.readyState === WebSocket.OPEN;
  }

  private sendCommand(action: "subscribe" | "unsubscribe", trId: string, trKey: string): void {
    this.ensureOpen().send(
      JSON.stringify({
        action,
        tr_id: trId,
        tr_key: trKey,
      })
    );
  }

  private ensureOpen(): WebSocket {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) {
      throw new Error("RealtimeSocket is not connected");
    }
    return this.ws;
  }
}

function buildCatalogQueryString(params?: RealtimeCatalogQuery): string {
  if (!params) return "";

  const query = new URLSearchParams();
  if (params.category) {
    query.set("category", params.category);
  }
  if (params.stream_kind) {
    query.set("stream_kind", params.stream_kind);
  }

  const raw = query.toString();
  return raw ? `?${raw}` : "";
}

export async function listRealtimeCatalog(
  params?: RealtimeCatalogQuery,
): Promise<RealtimeCatalogResponse> {
  const query = buildCatalogQueryString(params);
  return apiGet<RealtimeCatalogResponse>(`/api/realtime/catalog${query}`);
}

