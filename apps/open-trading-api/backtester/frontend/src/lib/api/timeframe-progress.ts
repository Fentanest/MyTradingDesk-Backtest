/** BT #70-B3: 시장×거래소×주기별 수집 진행률·깊이와 백필 ETA (국장·미장 공용). */
import { apiGet } from "./client";

export type EtaStatus = "running" | "paused" | "idle" | "calculating" | "yielded";
export type BackfillSummary = {
  running: boolean; done: number; total: number; errors: number; progress_percent: number | null;
  started_at: string; updated_at: string; finished_at: string | null;
  rate_per_hour: number | null; eta_seconds: number | null; eta_status: EtaStatus;
};
export type ProgressRow = {
  market: string; venue: string; timeframe: string; target_count: number | null; stored_count: number;
  remaining_count: number | null; progress_percent: number | null; oldest_date: string | null; newest_date: string | null;
};
export type MarketProgress = { market: "kr" | "us"; target_daily_symbols: number | null; target_minute_symbols: number | null; backfill: BackfillSummary; rows: ProgressRow[]; update?: { running?: boolean } | null };
export type TimeframeProgress = { schema_version: 1; observed_at: string; cached: boolean; markets: MarketProgress[] };

export const TIMEFRAME_PROGRESS_POLL_MS = 30_000;
export const BACKFILL_STALE_THRESHOLD_MS = 15 * 60_000;
const ETA_STATUSES: readonly string[] = ["running", "paused", "idle", "calculating", "yielded"];
const isNum = (v: unknown) => typeof v === "number" && Number.isFinite(v) && v >= 0;
const isNumOrNull = (v: unknown) => v === null || isNum(v);

export function decodeTimeframeProgress(raw: unknown): TimeframeProgress {
  const body = raw as Partial<TimeframeProgress> | null;
  if (!body || body.schema_version !== 1 || !Array.isArray(body.markets)) throw new Error("수집 진행률 응답 형식이 올바르지 않습니다.");
  for (const m of body.markets) {
    const b = m?.backfill;
    if ((m?.market !== "kr" && m?.market !== "us") || !Array.isArray(m.rows) || !b || !ETA_STATUSES.includes(b.eta_status)
      || !isNum(b.done) || !isNum(b.total) || !isNumOrNull(b.eta_seconds) || !isNumOrNull(b.rate_per_hour)) throw new Error("수집 진행률 응답 형식이 올바르지 않습니다.");
    if (m.update !== undefined && m.update !== null && (typeof m.update !== "object" || Array.isArray(m.update)
      || (m.update.running !== undefined && typeof m.update.running !== "boolean"))) throw new Error("수집 진행률 응답 형식이 올바르지 않습니다.");
    for (const r of m.rows) if (!isNum(r.stored_count) || !isNumOrNull(r.target_count) || !isNumOrNull(r.progress_percent)) throw new Error("수집 진행률 응답 형식이 올바르지 않습니다.");
  }
  return body as TimeframeProgress;
}

export async function getTimeframeProgress(signal?: AbortSignal): Promise<TimeframeProgress> {
  return decodeTimeframeProgress(await apiGet<unknown>("/api/candles/ingestion/timeframe-progress", { signal }));
}

/** 정지·대기·산출 중에는 숫자 ETA 를 만들지 않는다(거짓 ETA 금지). */
export function formatEta(etaSeconds: number | null, etaStatus: EtaStatus): string {
  if (etaStatus === "yielded") return "정기 갱신 대기 중";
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

/** 백필 갱신 시각이 기준 시각보다 15분 이상 멈춰 있는지 판정한다. 빈·잘못된 값은 stale 로 보지 않는다. */
export function isBackfillUpdatedAtStale(
  updatedAt: string | null | undefined,
  referenceMs: number,
  staleThresholdMs = BACKFILL_STALE_THRESHOLD_MS,
): boolean {
  if (!updatedAt || typeof updatedAt !== "string") return false;
  const updatedMs = Date.parse(updatedAt);
  if (!Number.isFinite(updatedMs)) return false;
  if (typeof referenceMs !== "number" || !Number.isFinite(referenceMs)) return false;
  return referenceMs - updatedMs >= staleThresholdMs;
}

export type BackfillDisplay = {
  kind: "normal" | "yielded" | "stale";
  etaText: string;
  summaryText: string;
  statusText: string;
  showRate: boolean;
};

/** 과거 데이터 채우기 ETA 를 정기 갱신·갱신 지연에 맞춰 거짓 숫자 대신 사람이 읽는 상태로 바꾼다. */
export function resolveBackfillDisplay(
  backfill: BackfillSummary,
  options?: {
    observedAt?: string | null;
    nowMs?: number;
    updateRunning?: boolean;
    incrementalUpdateActive?: boolean;
    staleThresholdMs?: number;
  },
): BackfillDisplay {
  const referenceMs = typeof options?.nowMs === "number" && Number.isFinite(options.nowMs)
    ? options.nowMs
    : options?.observedAt && Number.isFinite(Date.parse(options.observedAt))
      ? Date.parse(options.observedAt)
      : Date.now();
  const yielded: BackfillDisplay = {
    kind: "yielded", etaText: "정기 갱신 대기 중", summaryText: "정기 갱신 대기 중", statusText: "대기 중", showRate: false,
  };
  if (backfill.eta_status === "yielded") return yielded;
  if (backfill.running && options?.updateRunning === true) return yielded;
  if (backfill.running && backfill.eta_status === "running" && isBackfillUpdatedAtStale(backfill.updated_at, referenceMs, options?.staleThresholdMs)) {
    if (options?.incrementalUpdateActive === true) return yielded;
    return {
      kind: "stale", etaText: "속도 재계산 중", summaryText: "나머지 받는 중 · 속도 재계산 중", statusText: "실행 중", showRate: false,
    };
  }
  const etaText = formatEta(backfill.eta_seconds, backfill.eta_status);
  return {
    kind: "normal", etaText, summaryText: `나머지 받는 중 · ${etaText}`,
    statusText: backfill.running ? "실행 중" : "멈춤", showRate: true,
  };
}
