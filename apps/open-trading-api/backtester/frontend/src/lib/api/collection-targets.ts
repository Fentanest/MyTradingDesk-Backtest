/** BT-C5: core owns membership and trash; the UI only projects its facts. */
import { searchSymbols } from "./symbols";
import { apiGet, apiMutate } from "./client";
import { issueOperatorChallenge, type OperatorScope } from "./system-status";

export type Market = "kr" | "us";
type MinuteSettings = {
  schema_version?: number;
  minute_collection_default?: boolean;
  minute_periods?: string[];
  symbol_minute_overrides?: Record<string, boolean>;
};
type CallBudgetScenario = {
  symbols: number;
  seven_period_calls_per_day_min: number;
  seven_period_calls_per_day_max: number;
  nine_period_additional_calls_per_day: number;
  seconds_per_call: number;
  overhead_factor: number;
};
export type Targets = MinuteSettings & { version: number; mode: "all" | "list"; symbols: { code: string; exchange?: string }[]; updated_at: string };
export type TargetView = MinuteSettings & {
  targets: Targets;
  effective_symbols?: { code: string }[];
  observed_at?: string;
  effective_minute_count?: number;
  minute_supported_periods?: string[];
  call_budget_scenario?: CallBudgetScenario | null;
  progress?: { symbols: { code: string; state: string; requests: { market: string; timeframe: string; state: string; progress_percent: number | null }[] }[] };
};
type CandleCoordinate = { coordinate: string; timeframe?: string | null };
type IdentityProjection = { security_key?: string | null; display_symbol?: string | null; cik?: string | null };
export type StoredSymbol = IdentityProjection & { market: Market; symbol: string; coordinates: (CandleCoordinate & { bytes: number; range: { from_ts: number | null; to_ts: number | null } })[]; collection_target: boolean | null; delete_allowed: boolean; delete_reason: string | null };
export type TrashItem = IdentityProjection & { id: string; symbol: string; coordinates: (string | CandleCoordinate)[]; status: string; state: string; remaining_seconds: number; expires_at: string };

// A `UsSecurityKey` keeps its lower-case `cik-`/`fb__` segments; a legacy
// ticker keeps the existing uppercase normalization.
const securityKeyLike = /^(?:cik-[0-9]|fb__exch-)/;
export function normalizeTargetCode(code: string) {
  const trimmed = code.trim();
  return securityKeyLike.test(trimmed) ? trimmed : trimmed.toUpperCase();
}

// `by-id` rows keep the immutable `UsSecurityKey` in `symbol`; the name lookup
// and the label both use the current ticker when the core projects one.
export function displayTargetSymbol(item: { symbol: string; display_symbol?: string | null }) {
  return item.display_symbol ?? item.symbol;
}

export function coordinateLabels(value: string | CandleCoordinate) {
  const coordinate = typeof value === "string" ? value : value.coordinate;
  const segments = coordinate.split("/");
  const fallback = segments.length === 5 && segments[1] === "us" && segments[2] === "by-id" ? segments[3]
    : segments.length === 4 ? segments[2] : "";
  return {
    coordinate,
    venue: segments[1] ?? "",
    timeframe: (typeof value === "string" ? undefined : value.timeframe) || fallback,
  };
}

export type DataPage = { total: number; items: StoredSymbol[]; data_observed_at: string };
export type TrashPage = { total: number; items: TrashItem[] };
export type BatchResult = { status: "ok" | "partial"; partial: boolean; items?: TrashItem[]; restored?: string[]; failed?: { symbol: string; reason: string; http_status: number; outcome: "not_applied" | "unknown" }; pending?: string[]; reason?: string };
export type MinutePolicyChange =
  | { action: "set_default" | "bulk_all"; enabled: boolean }
  | { action: "bulk_selected"; codes: string[]; enabled: boolean }
  | { action: "set_periods"; periods: string[] };

type MinutePolicyAction = { kind: "minute-policy"; expected_version?: number } & MinutePolicyChange;
export type Action = { kind: "mode"; mode: "all" | "list" } | { kind: "add" | "remove" | "trash" | "restore"; codes: string[] } | MinutePolicyAction;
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
  const response = await searchSymbols(query, 20, undefined, market);
  return response.items.map(({ code, name }) => ({ code, name }));
}

export async function targetBinding(market: Market, action: Action, key: string) {
  const operation_class = { mode: "collection_targets_mode", add: "collection_targets_add", remove: "collection_targets_remove", trash: "candle_trash_delete", restore: "candle_trash_restore", "minute-policy": "collection_targets_minute_policy" }[action.kind];
  let scope: OperatorScope;
  if (action.kind === "remove") scope = { symbol: `${market.toUpperCase()}:${action.codes[0]}` };
  else {
    let value: string;
    if (action.kind === "minute-policy") {
      value = [
        action.action,
        "enabled" in action ? String(action.enabled) : "",
        "codes" in action ? action.codes.join(",") : "",
        "periods" in action ? action.periods.join(",") : "",
        action.expected_version ?? "",
      ].join("|");
    } else {
      value = action.kind === "mode" ? action.mode : action.codes.join(",");
    }
    const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(`${operation_class}|${market}|${value}`));
    scope = { request_id: `targets1:${Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2, "0")).join("")}` };
  }
  return { operation_class, scope, idempotency_key: key };
}

export async function changeTargets(market: Market, token: string, action: Action, key: string): Promise<BatchResult | TargetView> {
  const normalized = "codes" in action ? { ...action, codes: action.codes.map(normalizeTargetCode) } : action;
  const binding = await targetBinding(market, normalized, key);
  const challenge = await issueOperatorChallenge(token, binding);
  const authorization = { Authorization: `Bearer ${token}` };
  const envelope = { ...binding, challenge_id: challenge.challenge_id };
  if (normalized.kind === "minute-policy") {
    const { kind, ...policy } = normalized;
    return apiMutate(`${root(market)}/${kind}`, "POST", { ...envelope, ...policy }, {
      headers: { ...authorization, "Idempotency-Key": key },
    });
  }
  const suffix = normalized.kind === "mode" ? "/mode" : normalized.kind === "add" ? "/symbols"
    : normalized.kind === "remove" ? `/symbols/${encodeURIComponent(normalized.codes[0])}`
    : normalized.kind === "trash" ? "/trash" : "/trash/restore";
  return apiMutate(`${root(market)}${suffix}`, normalized.kind === "mode" ? "PUT" : normalized.kind === "remove" ? "DELETE" : "POST", {
    ...envelope,
    ...(normalized.kind === "mode" ? { mode: normalized.mode } : { codes: normalized.codes }),
  }, { headers: authorization });
}
