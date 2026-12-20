/** BT #70 B2 — 수동 백필·증분 갱신·미장 딥닝 운영자 클라이언트(토큰은 인자로만 받는다). */

import { statusTimestamp } from "../display";
import { apiGet, apiPost, type ApiRequestOptions } from "./client";
import { basisReimportHref, nativeFailureReason } from "./ingestion-display";
import { issueKindLabel } from "./ingestion-observability";
import { opsAuthHeaders, withOpsSession } from "./ops-session";
import { issueOperatorChallenge } from "./system-status";

export type ManualMarket = "kr" | "us";
export type ManualAction = "backfill" | "update" | "deepen";
export type ManualRunKind = "backfill" | "update";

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
  return { headers: opsAuthHeaders(token), signal };
}

export function getManualRunsStatus(market: ManualMarket, token: string = "", signal?: AbortSignal): Promise<ManualRunsStatus> {
  return withOpsSession(
    () => apiGet<ManualRunsStatus>(`/api/system/ops/candle-ingestion/markets/${market}/runs/status`, options(token, signal)),
    token,
  );
}

function newIdempotencyKey(): string {
  const random = typeof crypto !== "undefined" && crypto.randomUUID ? crypto.randomUUID() : `${Date.now()}-${Math.random().toString(16).slice(2)}`;
  return `manual-${random}`;
}

export async function triggerManualIngestion(
  market: ManualMarket,
  action: ManualAction,
  token: string = "",
  opts: ManualTriggerOptions = {},
): Promise<unknown> {
  return withOpsSession(async () => {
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
  }, token);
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
  lastError: string;
  retryPending: boolean;
  retryAttempts: number;
  retryNextAt: string;
  needsReimport: boolean;
  reimportHref: string;
  retryManualRequired: boolean;
  retryNotice: string;
};

const NATIVE_FAILURE_FALLBACK = "수집을 마치지 못했습니다. 상세 원인은 기록되지 않았습니다.";
const ISSUE_LABEL_FALLBACK = "원인 미확인";
const REIMPORT_ERRORS = ["basis_mismatch", "kis_scale_mismatch", "basis_other", "requires_rebase"];
export const MANUAL_NO_AUTO_RETRY_NOTICE = "자동 재시도하지 않습니다. 원인을 확인한 뒤 다시 시작해 주세요.";
export const UPDATE_SCHEDULED_RETRY_NOTICE = "다음 예약 실행에서 다시 시도합니다. 계속 실패하면 수집기 상태를 확인해 주세요.";

function dictionaryLabel(token: string): string {
  const normalized = token.toLowerCase();
  if (normalized === "generation_busy") return issueKindLabel("generation_busy");
  const native = nativeFailureReason(normalized);
  if (native !== NATIVE_FAILURE_FALLBACK) return native;
  const issue = issueKindLabel(normalized);
  return issue === ISSUE_LABEL_FALLBACK ? "" : issue;
}

/**
 * #161: only a structured classifier at the start of last_error is looked up
 * (e.g. `runtime_write: <Kind>:` or `<venue>:<code>:<period>: <class>:`).
 * Ordinary words must never replace the raw failure text.
 */
function structuredFailureText(raw: string): string {
  const trimmed = raw.trim();
  const camelToSnake = (token: string) => token.replace(/([a-z0-9])([A-Z])/g, "$1_$2");
  const leg = /^[a-z][a-z0-9/]*:[^:\s]+:[A-Za-z0-9]+:\s+([A-Za-z][A-Za-z0-9_]*)(?=[:\s]|$)/.exec(trimmed);
  if (leg) {
    const hit = dictionaryLabel(camelToSnake(leg[1]));
    if (hit) return hit;
  }
  const prefix = /^([a-z][a-z0-9_]*):\s*(.*)$/.exec(trimmed);
  if (prefix) {
    const direct = dictionaryLabel(camelToSnake(prefix[1]));
    if (direct) return direct;
    const nested = /^([A-Za-z][A-Za-z0-9_]*)(?=[:\s]|$)/.exec(prefix[2]);
    if (nested) {
      const hit = dictionaryLabel(camelToSnake(nested[1]));
      if (hit) return hit;
    }
  }
  if (/^[A-Za-z][A-Za-z0-9_]*$/.test(trimmed)) {
    return dictionaryLabel(camelToSnake(trimmed));
  }
  return "";
}

function reimportHrefFor(raw: string, market: ManualMarket): string {
  const key = /^([a-z][a-z0-9/]*):([^:\s]+):([A-Za-z0-9]+):\s/.exec(raw);
  if (key) return basisReimportHref({ venue: key[1], period: key[3], symbol: key[2] });
  return `/markets/candle-reimport?${new URLSearchParams({ venue: market === "us" ? "us" : "krx" }).toString()}`;
}

function num(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) ? value : 0;
}

function str(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function arrLen(value: unknown): number {
  return Array.isArray(value) ? value.length : 0;
}

/** 미장 백필 상태의 평탄 deepen_* 필드를 우선 요약하고, 중첩 deepen 객체는 폴백으로 둔다. */
function deepenSummary(r: Record<string, unknown>): string {
  const parts: string[] = [];
  if (r.mode === "deepen") parts.push("딥닝");
  const note = str(r.deepen_note);
  if (note) parts.push(note);
  const bottomed = arrLen(r.deepen_bottomed);
  if (bottomed > 0) parts.push(`바닥 ${bottomed}건`);
  const partial = arrLen(r.deepen_partial_day);
  if (partial > 0) parts.push(`부분절단 ${partial}건`);
  if (parts.length > 0) return parts.join(" · ");
  const nested = r.deepen && typeof r.deepen === "object" && !Array.isArray(r.deepen) ? (r.deepen as Record<string, unknown>) : null;
  return nested ? [str(nested.state), str(nested.stopped_because)].filter(Boolean).join(" · ") : "";
}

/** Rust 상태 응답(국장·미장 필드 차이 포함)을 화면용 요약으로 줄인다. */
export function summarizeManualRun(raw: unknown, market: ManualMarket = "kr", kind: ManualRunKind = "backfill"): ManualRunSummary {
  const r = raw && typeof raw === "object" && !Array.isArray(raw) ? (raw as Record<string, unknown>) : {};
  const done = num(r.done);
  const total = num(r.total) || num(r.legs_total);
  const rawError = str(r.last_error).trim();
  const normalizedError = rawError.toLowerCase().replace(/generationbusy/g, "generation_busy");
  const translatedError = rawError ? structuredFailureText(rawError) : "";
  const needsReimport = rawError !== "" && REIMPORT_ERRORS.some(code => normalizedError.includes(code));
  const nextRaw = str(r.startup_retry_next_at);
  const running = r.running === true;
  const retryPending = r.startup_retry_pending === true;
  const retryRequired = rawError !== "" && !retryPending && !running;
  const retryNotice = retryRequired
    ? (kind === "update" ? UPDATE_SCHEDULED_RETRY_NOTICE : MANUAL_NO_AUTO_RETRY_NOTICE)
    : "";
  return {
    running,
    done,
    total,
    progressPct: total > 0 ? Math.min(100, Math.round((done / total) * 100)) : null,
    errors: num(r.errors),
    currentKey: str(r.current_key) || str(r.current),
    updatedAt: str(r.updated_at) || str(r.last_update_at),
    stoppedBecause: str(r.stopped_because),
    deepen: deepenSummary(r),
    lastError: rawError ? (translatedError ? `${translatedError} (원문: ${rawError})` : rawError) : "",
    retryPending,
    retryAttempts: num(r.startup_retry_attempts),
    retryNextAt: nextRaw ? statusTimestamp(nextRaw, "") : "",
    needsReimport,
    reimportHref: needsReimport ? reimportHrefFor(rawError, market) : "",
    retryManualRequired: retryRequired && kind !== "update",
    retryNotice,
  };
}
