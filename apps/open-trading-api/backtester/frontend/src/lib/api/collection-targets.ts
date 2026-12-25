/** BT-C5: core owns membership and trash; the UI only projects its facts. */
import { sha256Hex } from "@/lib/safe-crypto";
import { searchSymbols } from "./symbols";
import { apiGet, apiMutate } from "./client";
import { opsAuthHeaders, withOpsSession } from "./ops-session";
import { issueOperatorChallenge, type OperatorScope } from "./system-status";
import type { MarketId } from "@/generated/frontend-shared/api/common-types";

export type Market = MarketId;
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
type CapacityDaily = { estimated_seconds: number; pct_of_window: number; fits_budget: boolean; max_symbols_in_budget: number };
type CapacityMinute = {
  min_seconds: number; max_seconds: number; min_pct_of_window: number; max_pct_of_window: number;
  fits_budget_min: boolean; fits_budget_max: boolean;
  max_symbols_in_budget_conservative: number | null; max_symbols_in_budget_optimistic: number | null;
};
type CapacityCalls = { calls_per_symbol?: number; estimated_calls?: number; min_calls_per_symbol?: number; max_calls_per_symbol?: number; min_calls?: number; max_calls?: number };
export type CapacityProjection = {
  non_sla_estimate?: boolean;
  market?: Market;
  provider_label?: string;
  effective_daily_symbols: number;
  effective_minute_symbols: number;
  active_minute_periods: string[];
  budget_seconds?: number;
  daily?: CapacityCalls;
  minute?: CapacityCalls;
  daily_g3204?: CapacityCalls;
  minute_g3203?: CapacityCalls;
  by_key_count: { keys: number; daily?: CapacityDaily; minute?: CapacityMinute; daily_g3204?: CapacityDaily; minute_g3203?: CapacityMinute }[];
};
export type ExcludedSymbol = { code: string; excluded_at?: string };
export type Targets = MinuteSettings & { version: number; mode: "all" | "list"; symbols: { code: string; exchange?: string }[]; excluded_symbols?: ExcludedSymbol[]; updated_at: string };
export type TargetView = MinuteSettings & {
  targets: Targets;
  excluded_symbols?: ExcludedSymbol[];
  effective_symbols?: { code: string }[];
  observed_at?: string;
  effective_minute_count?: number;
  minute_supported_periods?: string[];
  call_budget_scenario?: CallBudgetScenario | null;
  capacity_projection?: CapacityProjection | null;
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
export type Action = { kind: "mode"; mode: "all" | "list" } | { kind: "add" | "remove" | "trash" | "restore" | "exclude" | "include"; codes: string[] } | MinutePolicyAction;
const root = (market: Market) => `/api/collection-targets/${market}`;
export const getTargets = (market: Market) => apiGet<TargetView>(root(market));
export const getTargetProgress = (market: Market) => apiGet<TargetView>(`${root(market)}/progress`);
export const getTrash = (market: Market, offset: number) => apiGet<TrashPage>(`${root(market)}/trash?offset=${offset}&limit=50`);
export const getStoredDataForSymbol = (market: Market, symbol: string): Promise<DataPage> =>
  apiGet<DataPage>(`${root(market)}/data?symbol=${encodeURIComponent(normalizeTargetCode(symbol))}`);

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
  const operation_class = { mode: "collection_targets_mode", add: "collection_targets_add", remove: "collection_targets_remove", trash: "candle_trash_delete", restore: "candle_trash_restore", exclude: "collection_targets_exclude", include: "collection_targets_include", "minute-policy": "collection_targets_minute_policy" }[action.kind];
  let scope: OperatorScope;
  if (action.kind === "remove" || action.kind === "include") scope = { symbol: `${market.toUpperCase()}:${action.codes[0]}` };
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
    const digest = await sha256Hex(`${operation_class}|${market}|${value}`);
    scope = { request_id: `targets1:${digest}` };
  }
  return { operation_class, scope, idempotency_key: key };
}

export async function changeTargets(market: Market, token: string = "", action: Action, key: string): Promise<BatchResult | TargetView> {
  return withOpsSession(async () => {
    const normalized = "codes" in action ? { ...action, codes: action.codes.map(normalizeTargetCode) } : action;
    const binding = await targetBinding(market, normalized, key);
    const challenge = await issueOperatorChallenge(token, binding);
    const authorization = opsAuthHeaders(token);
    const envelope = { ...binding, challenge_id: challenge.challenge_id };
    if (normalized.kind === "minute-policy") {
      const { kind, ...policy } = normalized;
      return apiMutate(`${root(market)}/${kind}`, "POST", { ...envelope, ...policy }, {
        headers: { ...authorization, "Idempotency-Key": key },
      });
    }
    const suffix = normalized.kind === "mode" ? "/mode" : normalized.kind === "add" ? "/symbols"
      : normalized.kind === "remove" ? `/symbols/${encodeURIComponent(normalized.codes[0])}`
      : normalized.kind === "trash" ? "/trash"
      : normalized.kind === "restore" ? "/trash/restore"
      : normalized.kind === "exclude" ? "/exclusions"
      : `/exclusions/${encodeURIComponent(normalized.codes[0])}`;
    const method = normalized.kind === "mode" ? "PUT" : (normalized.kind === "remove" || normalized.kind === "include") ? "DELETE" : "POST";
    return apiMutate(`${root(market)}${suffix}`, method, {
      ...envelope,
      ...(normalized.kind === "mode" ? { mode: normalized.mode } : { codes: normalized.codes }),
    }, { headers: authorization });
  }, token);
}

export type CapacitySeverity = "ok" | "warn" | "over";
export function formatDurationHours(seconds: number) {
  return seconds >= 3600 ? `${(seconds / 3600).toFixed(1)}시간` : `${Math.round(seconds / 60)}분`;
}
/** Canonical `daily`/`minute` first; older US-only responses used `daily_g3204`/`minute_g3203`. */
export function capacityRows(projection: CapacityProjection) {
  return {
    daily: projection.daily ?? projection.daily_g3204,
    minute: projection.minute ?? projection.minute_g3203,
    keys: projection.by_key_count.map(row => ({ keys: row.keys, daily: row.daily ?? row.daily_g3204, minute: row.minute ?? row.minute_g3203 })),
  };
}
export function summarizeCapacityProjection(projection: CapacityProjection | null | undefined) {
  if (!projection) return null;
  const rows = capacityRows(projection).keys;
  const fits = (row?: { daily?: CapacityDaily; minute?: CapacityMinute }) =>
    (row?.daily?.fits_budget ?? true) && (row?.minute?.fits_budget_max ?? true);
  const one = rows.find(row => row.keys === 1);
  const two = rows.find(row => row.keys === 2);
  const severity: CapacitySeverity = fits(one) ? "ok" : fits(two) ? "warn" : "over";
  const best = two ?? one;
  const conservative = best?.minute?.max_symbols_in_budget_conservative ?? null;
  const dailyMax = best?.daily?.max_symbols_in_budget ?? null;
  let advice = "";
  if (severity !== "ok") {
    const limits = [
      conservative !== null && !(best?.minute?.fits_budget_max ?? true) ? `분봉 보수적 최대 ${conservative.toLocaleString()}종목` : "",
      dailyMax !== null && !(best?.daily?.fits_budget ?? true) ? `일봉 최대 ${dailyMax.toLocaleString()}종목` : "",
    ].filter(Boolean).join(" · ");
    advice = `현재 설정으로는 5시간 수집 창(90% 예산) 내 완주가 어렵습니다${limits ? ` (${limits})` : ""}. 지정 목록 전환 또는 분봉 주기 축소를 권장합니다.`;
  }
  return { severity, overBudget: severity !== "ok", advice, conservativeMaxSymbols: conservative };
}
