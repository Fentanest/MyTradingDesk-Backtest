/** SPLIT-P5G: 캔들 관리 화면의 시계열 등재 계약만 이전한다. */
import { apiPost } from "./client";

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

export function registerCandleSeries(body: CandleRegistration): Promise<CandleRegistrationResult> {
  return apiPost<CandleRegistrationResult>("/api/candles/ingestion/registrations", body);
}
