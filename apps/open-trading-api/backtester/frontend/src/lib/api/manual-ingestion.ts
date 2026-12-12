/**
 * BT #70 B2 — 수동 백필·증분 갱신·미장 1분봉 심도 딥닝 운영자 클라이언트.
 * 운영자 토큰은 인자로만 받는다(저장 금지). 변경 조작은 일회용 challenge 를 먼저 받는다.
 */

import { apiGet, apiPost, type ApiRequestOptions } from "./client";
import { issueOperatorChallenge } from "./system-status";

export type ManualMarket = "kr" | "us";
export type ManualAction = "backfill" | "update" | "deepen";

export type ManualRunsStatus = {
  market: ManualMarket;
  backfill: Record<string, unknown>;
  update: Record<string, unknown>;
  observed_at: string;
};

export const MANUAL_BACKFILL_PERIODS: Record<ManualMarket, string[]> = {
  kr: ["D", "W", "M", "Y", "1m"],
  us: ["D", "W", "M", "Y", "1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m"],
};

export type ManualTriggerOptions = {
  periods?: string[];
  signal?: AbortSignal;
};

function options(token: string, signal?: AbortSignal): ApiRequestOptions {
  return { headers: { Authorization: `Bearer ${token}` }, signal };
}

export function getManualRunsStatus(market: ManualMarket, token: string, signal?: AbortSignal): Promise<ManualRunsStatus> {
  return apiGet<ManualRunsStatus>(`/api/system/ops/candle-ingestion/markets/${market}/runs/status`, options(token, signal));
}

function newIdempotencyKey(): string {
  const random = typeof crypto !== "undefined" && crypto.randomUUID ? crypto.randomUUID() : `${Date.now()}-${Math.random().toString(16).slice(2)}`;
  return `manual-${random}`;
}

export async function triggerManualIngestion(
  market: ManualMarket,
  action: ManualAction,
  token: string,
  opts: ManualTriggerOptions = {},
): Promise<unknown> {
  const asset = `equity_${market}`;
  const idempotencyKey = newIdempotencyKey();
  const challenge = await issueOperatorChallenge(token, {
    operation_class: `ingestion_manual_${action}`,
    scope: { asset },
    idempotency_key: idempotencyKey,
  });
  const body: Record<string, unknown> = { scope: { asset }, challenge_id: challenge.challenge_id, idempotency_key: idempotencyKey };
  if (action === "backfill" && opts.periods && opts.periods.length > 0) body.periods = opts.periods;
  const path = action === "backfill" ? "backfill/start" : action;
  return apiPost<unknown>(`/api/system/ops/candle-ingestion/markets/${market}/${path}`, body, options(token, opts.signal));
}

export type ManualRunSummary = {
  running: boolean;
  done: number;
  total: number;
  progressPct: number | null;
  errors: number;
  currentKey: string;
  updatedAt: string;
  stoppedBecause: string;
  deepen: string;
};

function num(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) ? value : 0;
}

function str(value: unknown): string {
  return typeof value === "string" ? value : "";
}

/** Rust 상태 응답(국장·미장 필드 차이 포함)을 화면용 요약으로 줄인다. */
export function summarizeManualRun(raw: unknown): ManualRunSummary {
  const r = raw && typeof raw === "object" && !Array.isArray(raw) ? (raw as Record<string, unknown>) : {};
  const done = num(r.done);
  const total = num(r.total);
  const deepen = r.deepen && typeof r.deepen === "object" ? (r.deepen as Record<string, unknown>) : null;
  return {
    running: r.running === true,
    done,
    total,
    progressPct: total > 0 ? Math.min(100, Math.round((done / total) * 100)) : null,
    errors: num(r.errors),
    currentKey: str(r.current_key) || str(r.current),
    updatedAt: str(r.updated_at) || str(r.last_update_at),
    stoppedBecause: str(r.stopped_because),
    deepen: deepen ? [str(deepen.state), str(deepen.stopped_because)].filter(Boolean).join(" · ") : "",
  };
}
