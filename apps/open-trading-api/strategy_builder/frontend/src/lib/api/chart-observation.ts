/** UC-2: API observation only, never verified-no-trade or a storage proof. */
export type ChartSessionCompletion = {
  session: "daytime" | "premarket" | "regular" | "after";
  trading_date: string;
  window_start: number; window_end: number; first_trade_ts: number | null;
  reached_start: number | null; reached_end: number | null;
  pagination_complete: boolean; session_start_reached: boolean;
  supply_policy_clear: boolean; parsing_ok: boolean; complete: boolean;
  reason: string; api_authority_before: number; request_generation: number;
  provider_as_of: null; provider_as_of_reason: "provider_asof_unknown";
  completed_at: number | null; observed_one_minute_count: number; verified_no_trade_count: 0;
};
export type ChartObservation = {
  contract: "uc2_api_observation_v1"; request_generation: number;
  api_authority_before: number; provider_as_of: null;
  provider_as_of_reason: "provider_asof_unknown"; completed_at: number;
  sessions: ChartSessionCompletion[];
};
export function decodeChartObservation(raw: unknown): ChartObservation | null {
  if (!raw || typeof raw !== "object") return null;
  const v = raw as ChartObservation;
  if (v.contract !== "uc2_api_observation_v1" || !Number.isSafeInteger(v.request_generation) ||
      !Number.isSafeInteger(v.api_authority_before) || !Number.isSafeInteger(v.completed_at) ||
      v.provider_as_of !== null || v.provider_as_of_reason !== "provider_asof_unknown" || !Array.isArray(v.sessions)) return null;
  if (!v.sessions.every(s => s && ["daytime", "premarket", "regular", "after"].includes(s.session) &&
      typeof s.trading_date === "string" && Number.isSafeInteger(s.window_start) && Number.isSafeInteger(s.window_end) &&
      s.window_end >= s.window_start && typeof s.reason === "string" && s.verified_no_trade_count === 0 &&
      [s.pagination_complete,s.session_start_reached,s.supply_policy_clear,s.parsing_ok,s.complete].every(b => typeof b === "boolean") &&
      (!s.complete || (s.pagination_complete && s.session_start_reached && s.supply_policy_clear && s.parsing_ok)))) return null;
  return v;
}
