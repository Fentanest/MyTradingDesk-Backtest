/** BT-C5: core owns membership and trash; the UI only projects its facts. */
import { apiGet, apiMutate } from "./client";
import { issueOperatorChallenge, type OperatorScope } from "./system-status";

export type Market = "kr" | "us";
export type Targets = { version: number; mode: "all" | "list"; symbols: { code: string; exchange?: string }[]; updated_at: string };
export type TargetView = { targets: Targets; effective_symbols?: { code: string }[]; observed_at?: string; progress?: { symbols: { code: string; state: string; requests: { market: string; timeframe: string; state: string; progress_percent: number | null }[] }[] } };
export type StoredSymbol = { market: Market; symbol: string; coordinates: { coordinate: string; timeframe: string; bytes: number; range: { from_ts: number | null; to_ts: number | null } }[]; collection_target: boolean | null; delete_allowed: boolean; delete_reason: string | null };
export type TrashItem = { id: string; symbol: string; coordinates: string[]; status: string; state: string; remaining_seconds: number; expires_at: string };
export type DataPage = { total: number; items: StoredSymbol[]; data_observed_at: string };
export type TrashPage = { total: number; items: TrashItem[] };
export type BatchResult = { status: "ok" | "partial"; partial: boolean; items?: TrashItem[]; restored?: string[]; failed?: { symbol: string; reason: string; http_status: number; outcome: "not_applied" | "unknown" }; pending?: string[]; reason?: string };
export type Action = { kind: "mode"; mode: "all" | "list" } | { kind: "add" | "remove" | "trash" | "restore"; codes: string[] };
const root = (market: Market) => `/api/collection-targets/${market}`;
export const getTargets = (market: Market) => apiGet<TargetView>(root(market));
export const getTargetProgress = (market: Market) => apiGet<TargetView>(`${root(market)}/progress`);
export const getTrash = (market: Market, offset: number) => apiGet<TrashPage>(`${root(market)}/trash?offset=${offset}&limit=50`);

// A cold scan can take tens of seconds. Keep one request even across remounts.
const dataRequests = new Map<string, Promise<DataPage>>();
export function getStoredData(market: Market, offset: number): Promise<DataPage> {
  const path = `${root(market)}/data?offset=${offset}&limit=50`;
  const active = dataRequests.get(path);
  if (active) return active;
  const request = apiGet<DataPage>(path).finally(() => dataRequests.delete(path));
  dataRequests.set(path, request);
  return request;
}

export async function searchTargetSymbols(market: Market, query: string) {
  const path = market === "kr" ? "/api/symbols/search" : "/api/symbols/overseas/search";
  const raw = await apiGet<{ items: { code?: string; symbol?: string; name: string }[] }>(`${path}?${new URLSearchParams({ q: query, limit: "20", ...(market === "us" ? { exchange: "all" } : {}) })}`);
  return raw.items.map(item => ({ code: item.code ?? item.symbol ?? "", name: item.name })).filter(item => item.code);
}

export async function targetBinding(market: Market, action: Action, key: string) {
  const operation_class = { mode: "collection_targets_mode", add: "collection_targets_add", remove: "collection_targets_remove", trash: "candle_trash_delete", restore: "candle_trash_restore" }[action.kind];
  let scope: OperatorScope;
  if (action.kind === "remove") scope = { symbol: `${market.toUpperCase()}:${action.codes[0]}` };
  else {
    const value = action.kind === "mode" ? action.mode : action.codes.join(",");
    const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(`${operation_class}|${market}|${value}`));
    scope = { request_id: `targets1:${Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2, "0")).join("")}` };
  }
  return { operation_class, scope, idempotency_key: key };
}

export async function changeTargets(market: Market, token: string, action: Action, key: string): Promise<BatchResult | TargetView> {
  const normalized = action.kind === "mode" ? action : { ...action, codes: action.codes.map(code => code.trim().toUpperCase()) };
  const binding = await targetBinding(market, normalized, key);
  const challenge = await issueOperatorChallenge(token, binding);
  const suffix = action.kind === "mode" ? "/mode" : action.kind === "add" ? "/symbols" : action.kind === "remove" ? `/symbols/${encodeURIComponent(normalized.kind !== "mode" ? normalized.codes[0] : "")}` : action.kind === "trash" ? "/trash" : "/trash/restore";
  return apiMutate(`${root(market)}${suffix}`, action.kind === "mode" ? "PUT" : action.kind === "remove" ? "DELETE" : "POST", {
    ...binding, challenge_id: challenge.challenge_id,
    ...(normalized.kind === "mode" ? { mode: normalized.mode } : { codes: normalized.codes }),
  }, { headers: { Authorization: `Bearer ${token}` } });
}
