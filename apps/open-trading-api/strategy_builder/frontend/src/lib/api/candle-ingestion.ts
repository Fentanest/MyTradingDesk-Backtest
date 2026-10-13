/** N7-§9-O keeps the legacy full status API; polling uses the separate bounded summary. */
import { apiGet, apiPost } from "./client";

export const CANDLE_ASSETS = [
  "equity_kr",
  "equity_us",
  "index_kr",
  "index_us",
  "derivative_kr",
  "derivative_overseas",
  "bond_security",
  "bond_yield_indicator",
] as const;

export type CandleAsset = (typeof CANDLE_ASSETS)[number];

export type CandleIngestionRequest = {
  request_id: string;
  key: {
    asset: CandleAsset | string;
    market: string;
    symbol: string;
    timeframe: string;
  };
  source: string;
  request_source: "seed_manifest" | "consumer_store_miss" | "user_registration" | "contract_roll" | string;
  state: "new" | "queued" | "running" | "pausing" | "paused" | "completed" | "failed" | string;
  progress_percent: number;
  checkpoint: {
    rows_written: number;
    last_timestamp?: number | null;
    resolved_symbol?: string;
  };
  error?: { message: string; error_class: string; resumable: boolean } | null;
};

export type CandleCoverage = {
  rows: number;
  first_timestamp?: number | null;
  last_timestamp?: number | null;
  required_start_ts?: number | null;
  required_end_ts?: number | null;
  span_satisfied: boolean;
  internal_gap_count: number;
  target_satisfied: boolean;
  missing_ranges: { from_ts: number; to_ts: number; seconds: number }[];
};

export type CandleAssetStatus = {
  registrations: number;
  states: Record<string, number>;
  rows_written: number;
  terminal: number;
  processing_rate_percent: number;
  progress_percent: number;
  listing_coverage: {
    registered_symbols: number;
    registered_series: number;
    universe_symbols: number;
    series_denominator: number;
    percent: number | null;
    denominator_source: string;
    dimensions: string[];
    by_market_timeframe: {
      market: string;
      timeframe: string;
      registered_symbols: number;
      universe_symbols: number;
      percent: number | null;
    }[];
  };
};

export type CandleIngestionStatus = {
  ingestion_observability?: unknown;
  schema_version: number;
  asset_classes: Record<string, CandleAssetStatus>;
  coverage: Record<string, CandleCoverage>;
  queue: {
    total: number;
    states: Record<"new" | "queued" | "running" | "pausing" | "paused" | "completed" | "failed", number>;
    terminal: number;
    processing_rate_percent: number;
  };
  consumer_store_miss_cohort: {
    total: number;
    states: Record<"new" | "queued" | "running" | "pausing" | "paused" | "completed" | "failed", number>;
    terminal: number;
    complete: boolean;
  };
  requests: CandleIngestionRequest[];
};

export type CandleRegistration = {
  asset: CandleAsset;
  market: string;
  symbol: string;
  timeframe: string;
};

export type CandleRegistrationResult = {
  request_id: string;
  duplicate: boolean;
  state: "queued";
  request_source: "user_registration";
};

export function getCandleIngestionStatus(signal?: AbortSignal): Promise<CandleIngestionStatus> {
  return apiGet<CandleIngestionStatus>("/api/candles/ingestion/status", { signal });
}

export function registerCandleSeries(body: CandleRegistration): Promise<CandleRegistrationResult> {
  return apiPost<CandleRegistrationResult>("/api/candles/ingestion/registrations", body);
}

export function coverageLabel(coverage?: CandleCoverage): string {
  if (!coverage || coverage.rows <= 0) return "미적재";
  const day = (epoch?: number | null) =>
    epoch ? new Date(epoch * 1000).toISOString().slice(0, 10) : "—";
  const target = coverage.target_satisfied ? "목표 충족" : "목표 미충족";
  const gaps = coverage.internal_gap_count > 0 ? ` · 내부 gap ${coverage.internal_gap_count}` : " · 내부 gap 0";
  return `${coverage.rows.toLocaleString("ko-KR")}행 · ${day(coverage.first_timestamp)} → ${day(coverage.last_timestamp)} · ${target}${gaps}`;
}
