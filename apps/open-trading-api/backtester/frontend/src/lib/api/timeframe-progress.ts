/** BT #70-B3: 시장×거래소×주기별 수집 진행률·깊이와 백필 ETA (국장·미장 공용). */
import { apiGet } from "./client";

export type EtaStatus = "running" | "paused" | "idle" | "calculating";
export type BackfillSummary = {
  running: boolean; done: number; total: number; errors: number; progress_percent: number | null;
  started_at: string; updated_at: string; finished_at: string | null;
  rate_per_hour: number | null; eta_seconds: number | null; eta_status: EtaStatus;
};
export type ProgressRow = {
  market: string; venue: string; timeframe: string; target_count: number | null; stored_count: number;
  remaining_count: number | null; progress_percent: number | null; oldest_date: string | null; newest_date: string | null;
};
export type MarketProgress = { market: "kr" | "us"; target_daily_symbols: number | null; target_minute_symbols: number | null; backfill: BackfillSummary; rows: ProgressRow[] };
export type TimeframeProgress = { schema_version: 1; observed_at: string; cached: boolean; markets: MarketProgress[] };

export const TIMEFRAME_PROGRESS_POLL_MS = 30_000;
const ETA_STATUSES: readonly string[] = ["running", "paused", "idle", "calculating"];
const isNum = (v: unknown) => typeof v === "number" && Number.isFinite(v) && v >= 0;
const isNumOrNull = (v: unknown) => v === null || isNum(v);

export function decodeTimeframeProgress(raw: unknown): TimeframeProgress {
  const body = raw as Partial<TimeframeProgress> | null;
  if (!body || body.schema_version !== 1 || !Array.isArray(body.markets)) throw new Error("수집 진행률 응답 형식이 올바르지 않습니다.");
  for (const m of body.markets) {
    const b = m?.backfill;
    if ((m?.market !== "kr" && m?.market !== "us") || !Array.isArray(m.rows) || !b || !ETA_STATUSES.includes(b.eta_status)
      || !isNum(b.done) || !isNum(b.total) || !isNumOrNull(b.eta_seconds) || !isNumOrNull(b.rate_per_hour)) throw new Error("수집 진행률 응답 형식이 올바르지 않습니다.");
    for (const r of m.rows) if (!isNum(r.stored_count) || !isNumOrNull(r.target_count) || !isNumOrNull(r.progress_percent)) throw new Error("수집 진행률 응답 형식이 올바르지 않습니다.");
  }
  return body as TimeframeProgress;
}

export async function getTimeframeProgress(signal?: AbortSignal): Promise<TimeframeProgress> {
  return decodeTimeframeProgress(await apiGet<unknown>("/api/candles/ingestion/timeframe-progress", { signal }));
}

/** 정지·대기·산출 중에는 숫자 ETA 를 만들지 않는다(거짓 ETA 금지). */
export function formatEta(etaSeconds: number | null, etaStatus: EtaStatus): string {
  if (etaStatus === "paused") return "일시 정지";
  if (etaStatus === "idle") return "대기(정지)";
  if (etaStatus === "calculating" || etaSeconds === null) return "산출 중";
  const minutes = Math.max(1, Math.round(etaSeconds / 60));
  if (minutes < 60) return `약 ${minutes}분`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return rest === 0 ? `약 ${hours}시간` : `약 ${hours}시간 ${rest}분`;
}

export function formatProgressPct(pct: number | null): string {
  return pct === null || !Number.isFinite(pct) ? "-" : `${Math.min(100, Math.max(0, pct)).toFixed(1)}%`;
}

export function formatRate(rate: number | null): string {
  return rate === null ? "-" : `${rate.toLocaleString("ko-KR")}건/시간`;
}
