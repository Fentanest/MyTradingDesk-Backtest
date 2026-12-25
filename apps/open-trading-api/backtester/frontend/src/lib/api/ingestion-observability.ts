/** N7-§9-O: typed observations, never a live census. Missing evidence stays
 * unavailable. A bad campaign is isolated; a 100% rate alone earns no badge.
 * Transport loss and monotonic client age revoke completion without rewriting
 * the retained server facts; wall-clock freshness guesses were rejected. */
import { ApiError, apiGet } from "./client";
import { formatTimeframeDisplay } from "./ingestion-display";
export const OBSERVATION_OWNERS = ["ectl", "kr_incremental", "us_incremental", "us_period_incremental"] as const;
export type ObservationOwner = typeof OBSERVATION_OWNERS[number];
export type ObservationFailure = "unsupported_version" | "unsupported" | "protocol_error" | "unavailable";
export const OBSERVATION_ISSUE_KINDS = ["ls_period_unconfirmed", "kis_scale_mismatch", "basis_other", "generation_busy", "ls_missing_outblock", "target_unproven", "integrity_rejected", "kis_page_cap", "provider_transient", "supply_unavailable", "fallback_unsupported", "retry_exhausted", "provider_empty", "nonpositive_price", "provider_response_invalid", "recovery_conflict", "other"] as const;
export type ObservationIssueKind = typeof OBSERVATION_ISSUE_KINDS[number];
export type ObservationIssueCounts = Record<string, number>;
export type ObservationBlock = {
  authority: string; scope: string; unit: string; snapshot_id: string | null;
  observed_at: string | null; source_updated_at: string | null;
  availability: "available" | "absent" | "invalid" | "io_error" | "legacy" | "too_large" | "unavailable";
  reason: string | null; target: Record<string, unknown> | null;
  coverage_state: "reported_complete" | "reported_incomplete" | "blocked" | "empty" | "unavailable";
  coverage_complete: boolean; reported_coverage_complete: boolean | null;
  total: number | null; processed_count: number | null; processing_rate_percent: number | null;
  coverage_rate_percent: number | null; blocker_count: number | null;
  projection_age_ms: number | null; projection_stale: boolean;
  target_freshness: "not_evaluated"; evidence_level: string;
  current_store_verification: "not_performed";
  market_timezone?: string | null; degraded_reason?: string | null;
  calendar_wait?: Record<string, { since_target_date: string; open_days: number }>;
  execution_settled?: boolean;
  superseded_count?: number; last_superseded?: { settled_at: string } | null;
  started_at?: string | null; finished_at?: string | null;
  retry_pending?: boolean | null; stopped_reason?: string | null;
  recorded_totals?: { total: number | null; processed_count: number | null; processing_rate_percent: number | null };
  excluded_count?: number;
  isolated_truncated?: boolean; isolated_total_count?: number;
  issue_counts?: ObservationIssueCounts | null;
  issue_counts_by_timeframe?: Record<string, ObservationIssueCounts> | null;
  [key: string]: unknown;
};
export type DecodedBlock = { status: "ok"; value: ObservationBlock } | { status: ObservationFailure; legacyProcessing?: number; legacyDiagnostics?: string };
export type BasisChangeItem = {
  market: string; venue: string; symbol: string; period: string; detected_at: string;
  issue_kind: string; reference_bucket: string | null; ratio: number | null; receiving: boolean;
  auto_reimport?: "reimporting" | "failed" | null;
};
export type BasisChangesValue = { schema_version: 1; total: number; truncated: boolean; items: BasisChangeItem[]; error?: string | null };
export type DecodedBasisChanges = { status: "ok"; value: BasisChangesValue } | { status: "protocol_error" | "unavailable" };
export type AutoBasisReimportMaintenance = {
  phase: "waiting" | "applying" | "deferred"; since: string; reason: "auto_basis_reimport";
  targets: number; next_window_at: string | null;
};
export type DecodedAutoBasisReimportMaintenance =
  | { status: "ok"; value: AutoBasisReimportMaintenance | null }
  | { status: "protocol_error" };
export type ObservationView = Record<ObservationOwner, DecodedBlock> & {
  servedAt?: string | null; basisChanges?: DecodedBasisChanges | null;
  autoBasisReimportMaintenance?: DecodedAutoBasisReimportMaintenance;
};
import {
  isFiniteNumber,
  isIsoWithZone,
  isNullableString,
  isPlainObject,
  isSafeNonNegInt,
} from "@/generated/frontend-shared/utils/runtime-guards";
const object = isPlainObject;
const nullableString = isNullableString;
const nullableCount = (v: unknown) => v === null || isSafeNonNegInt(v);
const nullableRate = (v: unknown) => v === null || (isFiniteNumber(v) && v >= 0 && v <= 100);
const timestamp = (v: unknown) => v === null || isIsoWithZone(v);
const issueCounts = (v: unknown) => object(v) && Object.values(v).every(n => typeof n === "number" && nullableCount(n));
export function decodeObservationBlock(raw: unknown): DecodedBlock {
  if (!object(raw)) return { status: "protocol_error" };
  if (raw.status === "protocol_error" || raw.status === "unavailable") return { status: raw.status };
  const enumIn = (key: string, values: string[]) => typeof raw[key] === "string" && values.includes(raw[key]);
  const valid = ["authority", "scope", "unit", "evidence_level"].every(k => typeof raw[k] === "string" && raw[k] !== "")
    && ["snapshot_id", "reason"].every(k => k in raw && nullableString(raw[k]))
    && ["observed_at", "source_updated_at"].every(k => k in raw && timestamp(raw[k]))
    && "target" in raw && (raw.target === null || object(raw.target))
    && enumIn("availability", ["available", "absent", "invalid", "io_error", "legacy", "too_large", "unavailable"])
    && enumIn("coverage_state", ["reported_complete", "reported_incomplete", "blocked", "empty", "unavailable"])
    && typeof raw.coverage_complete === "boolean" && typeof raw.projection_stale === "boolean"
    && (raw.reported_coverage_complete === null || typeof raw.reported_coverage_complete === "boolean")
    && ["total", "processed_count", "blocker_count", "projection_age_ms"].every(k => k in raw && nullableCount(raw[k]))
    && ["processing_rate_percent", "coverage_rate_percent"].every(k => k in raw && nullableRate(raw[k]))
    && enumIn("evidence_level", ["request_state_reported", "checkpoint_reported"])
    && raw.target_freshness === "not_evaluated" && raw.current_store_verification === "not_performed";
  if (!valid) return { status: "protocol_error" };
  if ("execution_settled" in raw && typeof raw.execution_settled !== "boolean"
    || "superseded_count" in raw && (typeof raw.superseded_count !== "number" || !nullableCount(raw.superseded_count))
    || "last_superseded" in raw && raw.last_superseded !== null && (!object(raw.last_superseded) || typeof raw.last_superseded.settled_at !== "string" || !timestamp(raw.last_superseded.settled_at))
    || ["started_at", "finished_at"].some(k => k in raw && !timestamp(raw[k]))
    || "retry_pending" in raw && raw.retry_pending !== null && typeof raw.retry_pending !== "boolean"
    || "stopped_reason" in raw && !nullableString(raw.stopped_reason)
    || "isolated_truncated" in raw && typeof raw.isolated_truncated !== "boolean"
    || "isolated_total_count" in raw && !nullableCount(raw.isolated_total_count)
    || "issue_counts" in raw && raw.issue_counts !== null && !issueCounts(raw.issue_counts)
    || "issue_counts_by_timeframe" in raw && raw.issue_counts_by_timeframe !== null && (!object(raw.issue_counts_by_timeframe) || !Object.values(raw.issue_counts_by_timeframe).every(issueCounts))) return { status: "protocol_error" };
  if (raw.calendar_wait !== undefined && (!object(raw.calendar_wait) || Object.values(raw.calendar_wait).some(wait =>
    !object(wait) || typeof wait.since_target_date !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(wait.since_target_date)
      || typeof wait.open_days !== "number" || !Number.isSafeInteger(wait.open_days) || wait.open_days < 0))) return { status: "protocol_error" };
  const recorded = raw.recorded_totals;
  if ("recorded_totals" in raw && (!object(recorded) || !["total", "processed_count"].every(k => k in recorded && nullableCount(recorded[k])) || !("processing_rate_percent" in recorded) || !nullableRate(recorded.processing_rate_percent))) return { status: "protocol_error" };
  const value = raw as ObservationBlock;
  if (value.coverage_complete && (value.coverage_state !== "reported_complete" || value.reported_coverage_complete !== true || value.total === null || value.total <= 0 || value.blocker_count !== 0)) return { status: "protocol_error" };
  if (value.availability !== "available" && (value.coverage_complete || value.coverage_state !== "unavailable" || value.total !== null)) return { status: "protocol_error" };
  return { status: "ok", value };
}
export function decodeBasisChanges(raw: unknown): DecodedBasisChanges {
  if (!object(raw) || raw.schema_version !== 1 || typeof raw.total !== "number"
    || !Number.isSafeInteger(raw.total) || raw.total < 0
    || typeof raw.truncated !== "boolean" || !Array.isArray(raw.items) || raw.items.length > 100 || raw.items.length > raw.total
    || "error" in raw && raw.error !== null && raw.error !== undefined && typeof raw.error !== "string") {
    return { status: "protocol_error" };
  }
  const total = raw.total;
  const items: BasisChangeItem[] = [];
  for (const item of raw.items) {
    if (!object(item)) return { status: "protocol_error" };
    if (!["market", "venue", "symbol", "period", "detected_at", "issue_kind"].every(k => typeof item[k] === "string" && (item[k] as string).length > 0)) return { status: "protocol_error" };
    if (!timestamp(item.detected_at)) return { status: "protocol_error" };
    if (!("reference_bucket" in item) || !(item.reference_bucket === null || typeof item.reference_bucket === "string")) return { status: "protocol_error" };
    if (!("ratio" in item) || !(item.ratio === null || typeof item.ratio === "number" && Number.isFinite(item.ratio))) return { status: "protocol_error" };
    if (typeof item.receiving !== "boolean") return { status: "protocol_error" };
    if ("auto_reimport" in item && item.auto_reimport !== null && item.auto_reimport !== undefined && item.auto_reimport !== "reimporting" && item.auto_reimport !== "failed") return { status: "protocol_error" };
    items.push(item as BasisChangeItem);
  }
  return { status: "ok", value: { schema_version: 1, total, truncated: raw.truncated, items, ...(typeof raw.error === "string" ? { error: raw.error } : {}) } };
}

export function decodeAutoBasisReimportMaintenance(raw: unknown): DecodedAutoBasisReimportMaintenance {
  if (raw === null) return { status: "ok", value: null };
  if (!object(raw)
    || !["waiting", "applying", "deferred"].includes(String(raw.phase))
    || typeof raw.since !== "string" || !timestamp(raw.since)
    || raw.reason !== "auto_basis_reimport"
    || typeof raw.targets !== "number" || !Number.isSafeInteger(raw.targets) || raw.targets < 0
    || !("next_window_at" in raw)
    || (raw.next_window_at !== null && (typeof raw.next_window_at !== "string" || !timestamp(raw.next_window_at)))) {
    return { status: "protocol_error" };
  }
  return { status: "ok", value: raw as unknown as AutoBasisReimportMaintenance };
}

export function decodeIngestionObservability(payload: unknown, nested = false): ObservationView {
  const failed = (status: ObservationFailure): ObservationView => Object.fromEntries(OBSERVATION_OWNERS.map(owner => [owner, { status }])) as Record<ObservationOwner, DecodedBlock>;
  if (!object(payload)) return failed("protocol_error");
  if (!nested && payload.schema_version === 2) {
    const view = failed("unsupported");
    const queue = object(payload.queue) ? payload.queue : null;
    const coverage = object(payload.coverage) ? payload.coverage : null;
    view.ectl = { status: "unsupported", ...(queue && typeof queue.processing_rate_percent === "number" && nullableRate(queue.processing_rate_percent) ? { legacyProcessing: queue.processing_rate_percent } : {}), ...(coverage ? { legacyDiagnostics: "이전 수집 기록입니다. 현재 저장된 자료는 별도로 확인해 주세요." } : {}) };
    return view;
  }
  if (!nested && payload.schema_version !== 3) return failed(typeof payload.schema_version === "number" && payload.schema_version > 3 ? "unsupported_version" : "protocol_error");
  const raw = nested ? payload : payload.ingestion_observability;
  if (!object(raw)) return failed("protocol_error");
  if (raw.status === "unsupported_version" || raw.status === "unavailable" || raw.status === "protocol_error") return failed(raw.status);
  if (raw.schema_version !== 1) return failed(typeof raw.schema_version === "number" && raw.schema_version > 1 ? "unsupported_version" : "protocol_error");
  if ("served_at" in raw && !timestamp(raw.served_at)) return failed("protocol_error");
  const view: ObservationView = Object.fromEntries(OBSERVATION_OWNERS.map(owner => {
    let decoded = decodeObservationBlock(raw[owner]);
    if (decoded.status === "ok") {
      const expected = owner === "ectl" ? ["ectl_request_ledger", "retained_request_history", "request", null] : owner === "kr_incremental" ? ["kr_update_checkpoint", "frozen_campaign", "planned_task", "Asia/Seoul"] : ["us_update_checkpoint", "frozen_run_with_retained_isolation", "planned_leg", "America/New_York"];
      if (decoded.value.authority !== expected[0] || decoded.value.scope !== expected[1] || decoded.value.unit !== expected[2] || decoded.value.market_timezone !== expected[3]) decoded = { status: "protocol_error" };
    }
    return [owner, decoded];
  })) as Record<ObservationOwner, DecodedBlock>;
  view.servedAt = typeof raw.served_at === "string" ? raw.served_at : null;
  if (!nested && "basis_changes" in payload) {
    view.basisChanges = payload.basis_changes === undefined ? undefined : decodeBasisChanges(payload.basis_changes);
  }
  if (!nested && "auto_basis_reimport_maintenance" in payload) {
    view.autoBasisReimportMaintenance = decodeAutoBasisReimportMaintenance(payload.auto_basis_reimport_maintenance);
  }
  return view;
}
export type ObservationFreshness = {
  receivedAtMs: number | null;
  readFailed: boolean;
  /** 실패 유예 안: 실패 시작 단조 시각으로 표시를 고정한다(이미 만료된 창은 되감지 않음). */
  pendingFailure?: boolean;
  failureSincePerfMs?: number | null;
  /** 지속 실패 표시 중(transport 실패 또는 저하 응답 유예 초과). */
  failureShown?: boolean;
  /** 마지막 정상 수신의 절대 벽시계 시각(ms). */
  lastSuccessAtMs?: number | null;
};
/** Gate for owner-detail requests. While the summary is still loading, or when
 * it already reports no checkpoint, the detail endpoints must not be called:
 * they are fail-closed 503 by design and would only paint console errors for a
 * legitimately empty store. Any other state asks and surfaces real failures. */
export function ownerDetailGate(observations: ObservationView | null, freshness: ObservationFreshness, owner: ObservationOwner): "loading" | "absent" | "ready" {
  if (observations === null) return freshness.readFailed ? "ready" : "loading";
  if (freshness.readFailed) return "ready";
  const block = observations[owner];
  return block?.status === "ok" && block.value.availability === "absent" ? "absent" : "ready";
}
export function observationBlockStale(block: DecodedBlock, freshness?: ObservationFreshness, nowMs = performance.now()): boolean {
  if (block.status !== "ok") return false;
  const v = block.value;
  const elapsed = freshness?.receivedAtMs == null ? null : nowMs - freshness.receivedAtMs;
  return v.projection_stale || v.projection_age_ms === null || v.projection_age_ms > 15_000
    || freshness !== undefined && (elapsed === null || elapsed < 0 || v.projection_age_ms + elapsed > 15_000);
}
export function observationPresentation(block: DecodedBlock, freshness?: ObservationFreshness, nowMs = performance.now()) {
  if (block.status !== "ok") return { complete: false, label: coordinateStateLabel(block.status), processing: block.legacyProcessing === undefined ? "—" : `${block.legacyProcessing.toFixed(1)}%`, coverage: "—", target: "—" };
  const v = block.value;
  const stale = observationBlockStale(block, freshness, nowMs);
  const failed = freshness?.readFailed === true;
  const complete = v.availability === "available" && v.coverage_state === "reported_complete" && v.coverage_complete && v.reported_coverage_complete === true && v.blocker_count === 0 && !stale && !failed && !v.degraded_reason && (!v.calendar_wait || Object.keys(v.calendar_wait).length === 0);
  const labels = { reported_complete: "수집 완료 기록", reported_incomplete: "수집 미완료 기록", blocked: "차단 사유 있음", empty: "대상 없음", unavailable: "수집 상태 미확인" };
  const waitDays = v.calendar_wait ? Math.max(0, ...Object.values(v.calendar_wait).map(wait => wait.open_days)) : 0;
  return { complete, label: failed ? "관측 갱신 실패" : v.availability !== "available" ? coordinateStateLabel(v.availability) : stale ? "관측 갱신 지연" : v.calendar_wait && Object.keys(v.calendar_wait).length > 0 ? `달력 확정 대기 ${waitDays}일` : labels[v.coverage_state], processing: v.processing_rate_percent === null ? "—" : `${v.processing_rate_percent.toFixed(1)}%`, coverage: v.coverage_rate_percent === null ? "—" : `${v.coverage_rate_percent.toFixed(1)}%`, target: typeof v.target?.target_date === "string" ? v.target.target_date : "—" };
}
/** Only checkpoint records are described here; this is no process heartbeat.
 * Server UTC and monotonic receipt age remain separate clocks. */
export function campaignHealth(block: DecodedBlock, servedAt: string | null | undefined, freshness: ObservationFreshness, nowMs = performance.now()) {
  const unknown = { label: "상태 미확인", warning: false, ageMs: null as number | null, averagePerHour: null as number | null };
  const elapsed = freshness.receivedAtMs === null ? NaN : nowMs - freshness.receivedAtMs;
  if (block.status !== "ok" || freshness.readFailed || !Number.isFinite(elapsed) || elapsed < 0) return unknown;
  const v = block.value;
  if (v.availability !== "available" || v.projection_stale || v.projection_age_ms === null || v.projection_age_ms + elapsed > 15_000 || v.degraded_reason) return v.availability === "available" && v.stopped_reason ? { ...unknown, label: v.stopped_reason === "collectors_paused" ? "수집 일시 정지 중 (마지막 기록)" : `기록된 중단 사유: ${stoppedReasonLabel(v.stopped_reason)}` } : unknown;
  const served = servedAt ? Date.parse(servedAt) : NaN;
  const source = v.source_updated_at ? Date.parse(v.source_updated_at) : NaN;
  if (!Number.isFinite(served) || !Number.isFinite(source) || source > served + elapsed) return unknown;
  // Old responses must not be promoted to active collection records.
  if (v.started_at === undefined || v.finished_at === undefined || v.stopped_reason === undefined || typeof v.execution_settled !== "boolean") return unknown;
  const ageMs = served + elapsed - source;
  const stopped = v.stopped_reason;
  const finished = v.finished_at;
  const label = stopped ? stopped === "collectors_paused" ? "수집 일시 정지 중 (마지막 기록)" : `기록된 중단 사유: ${stoppedReasonLabel(stopped)}`
    : finished ? "기록상 종료" : v.execution_settled ? "상태 미확인"
    : ageMs >= 30 * 60_000 ? "30분 이상 기록 갱신 없음" : ageMs >= 15 * 60_000 ? "15분 이상 기록 갱신 없음" : "최근 수집 기록 갱신";
  const start = v.started_at ? Date.parse(v.started_at) : NaN;
  const end = finished ? Date.parse(finished) : served + elapsed;
  const averagePerHour = Number.isFinite(start) && Number.isFinite(end) && end > start && v.processed_count !== null
    ? v.processed_count * 3_600_000 / (end - start) : null;
  if (!stopped && !finished && (!Number.isFinite(start) || v.execution_settled)) return unknown;
  return { label, warning: !stopped && !finished && ageMs >= 15 * 60_000, ageMs, averagePerHour };
}

/** 모든 보류·누락 사유의 짧은/전체 한국어 이름 단일 정본. */
export const OBSERVATION_ISSUE_LABELS: Record<ObservationIssueKind, { short: string; full: string }> = {
  ls_period_unconfirmed: { short: "기간봉 확인 필요", full: "LS 증권 기간봉 확인 필요" },
  kis_scale_mismatch: { short: "가격 기준 불일치", full: "한국투자 가격 기준 불일치" },
  basis_other: { short: "가격 기준 불일치", full: "그 밖의 가격 기준 불일치" },
  generation_busy: { short: "다른 작업과 겹쳐 대기", full: "저장소 점유" },
  ls_missing_outblock: { short: "증권사 응답 누락", full: "LS 증권 응답 누락" },
  target_unproven: { short: "목표 구간 확인 필요", full: "목표 구간 자료 확인 필요" },
  integrity_rejected: { short: "자료 오류로 저장 보류", full: "자료 오류로 저장하지 못함" },
  kis_page_cap: { short: "조회 한도 도달", full: "한국투자 조회 한도 도달" },
  provider_transient: { short: "증권사 응답 지연", full: "증권사 일시 응답 오류" },
  supply_unavailable: { short: "증권사 자료 제공 불가", full: "증권사 자료 제공 불가" },
  fallback_unsupported: { short: "대체 조회 미지원", full: "대체 조회 지원 안 됨" },
  retry_exhausted: { short: "재시도 횟수 소진", full: "재시도 횟수 소진" },
  provider_empty: { short: "증권사 응답에 봉 없음", full: "증권사 봉 없음" },
  nonpositive_price: { short: "0 이하 가격", full: "0 이하 가격" },
  provider_response_invalid: { short: "증권사 응답 형식 오류", full: "증권사 응답 형식 오류" },
  recovery_conflict: { short: "저장 기록 충돌", full: "저장 기록 충돌" },
  other: { short: "그 밖의 사유", full: "사유 추가 확인 필요" },
};
export const issueKindLabel = (value: unknown) => typeof value === "string" && Object.hasOwn(OBSERVATION_ISSUE_LABELS, value) ? OBSERVATION_ISSUE_LABELS[value as ObservationIssueKind].full : "원인 미확인";
export const issueShortLabel = (value: unknown) => typeof value === "string" && Object.hasOwn(OBSERVATION_ISSUE_LABELS, value) ? OBSERVATION_ISSUE_LABELS[value as ObservationIssueKind].short : issueKindLabel(value);
const issueNotes: Partial<Record<ObservationIssueKind, string>> = {
  ls_period_unconfirmed: "LS의 마지막 기간 봉이 확정됐다는 증명이 없거나 한투 값과 종가가 달라 안전을 위해 보류했습니다. 현재 기록으로는 둘을 구분할 수 없습니다.",
  kis_scale_mismatch: "한투 봉의 가격이 저장된 값과 달라(가격 기준 불일치) 보류했습니다.",
  basis_other: "기존 봉과 새로 받은 봉의 가격 기준이 달라 저장을 보류했습니다.",
  provider_empty: "증권사 응답에 수집할 봉이 없었습니다.",
  nonpositive_price: "공급된 봉에 0 이하 가격이 있어 저장하지 않았습니다.",
  provider_response_invalid: "증권사 응답 형식이 올바르지 않아 봉을 읽지 못했습니다.",
  recovery_conflict: "저장 기록이 서로 일치하지 않아 복구를 보류했습니다.",
  generation_busy: "저장소 점유로 보류된 기록입니다. 재시도 여부는 상태·다음 가능 시각에 따릅니다.",
  ls_missing_outblock: "LS 가 성공 코드로 응답했지만 필요한 봉 응답 블록이 없었습니다. 증권사 자료 부재인지 요청 문제인지 아직 확정되지 않았습니다. 재시도 대상·시점은 수집 정책과 현재 상태에 따릅니다. 오류 응답 보관 기능이 있으나 이 종목·주기 항목의 보관 여부·원문 연결은 화면에서 확인할 수 없습니다.",
};
export const issueKindNote = (value: unknown) => typeof value === "string" && Object.hasOwn(issueNotes, value) ? issueNotes[value as ObservationIssueKind] ?? null : null;
const haltStatusLabels = {
  halted: "거래정지 확인됨",
  not_halted: "거래정지 아님 · 증권사 봉 없음",
  liquidation: "정리매매 · 증권사 봉 없음",
  unverified: "거래정지 여부 미확인 · 증권사 봉 없음",
};
type HaltStatus = keyof typeof haltStatusLabels;
const isHaltStatus = (value: unknown): value is HaltStatus =>
  typeof value === "string" && Object.hasOwn(haltStatusLabels, value);
export const haltStatusLabel = (value: unknown) => isHaltStatus(value) ? haltStatusLabels[value] : null;

const stoppedLabels: Record<string, string> = {
  collectors_paused: "수집기 일시 중지", window_exceeded: "수집 시간 한도 도달", collection_wait_window_exceeded: "수집 대기 시간 한도 도달",
  provider_breaker: "증권사 데이터 오류로 중단", manual_retry_budget_exhausted: "수동 재시도 한도 도달", scope_blocked: "수집 범위 확인 필요",
  boundary_wait_calendar: "거래일 달력 확정 대기", boundary_not_due: "수집 가능 시각 대기", no_collection_targets: "수집 대상 없음",
  settled_coverage_complete: "기록상 수집 범위 확보", settled_with_gaps: "누락을 남기고 처리 종료", runaway_guard: "수집 반복 제한 도달",
  journal_unavailable: "수집 기록 확인 불가", bad_target_date: "목표 거래일 확인 필요", target_already_complete: "목표 구간 처리 기록 있음",
  no_ls_credentials: "LS 연결 정보 확인 필요", collection_targets_unavailable: "수집 대상 확인 불가", superseded: "새 요청으로 대체",
  replacement_pending: "대체 요청 대기", campaign_manifest_unavailable: "수집 대상 기록 확인 불가", listing_validity_unavailable: "종목 유효기간 확인 불가",
  daily_family_pending: "일봉 계열 처리 보류", period_lane_pending: "기간봉 처리 대기",
  daily_family_busy_exhausted: "저장소 점유 지속으로 일봉 계열 처리 중단",
  update_failed: "수집 기록상 실패", unknown: "상태 미확인",
};
export const stoppedReasonLabel = (value: unknown) => typeof value === "string" && Object.hasOwn(stoppedLabels, value) ? stoppedLabels[value] : "상태 미확인";

export async function getIngestionSummary(signal?: AbortSignal): Promise<ObservationView> {
  return decodeIngestionObservability(await apiGet<unknown>("/api/candles/ingestion/summary", { signal }));
}
export type ObservationRow = Record<string, unknown> & { issue_kind?: string; last_seen_at?: string | null; halt_status?: HaltStatus | null };
export type ObservationPage = { schema_version: 1; population: string; owner: ObservationOwner; snapshot_id: string; observed_at: string; total: number; returned_count: number; next_cursor: string | null; rows: ObservationRow[] };
const stateLabels: Record<string, string> = {
  wall_clock_cap: "수집 시간 한도 도달", coverage_unattainable: "요청 범위 확보 불가", finalization_stale: "확정 자료 갱신 대기", cap_reached: "한국투자증권 대기열 한도 도달", period_reset_retired: "기간 봉 재수집 종료", ingestion_failed: "수집 실패",
  storage_pending: "저장 처리 대기", requires_rebase: "저장 자료 기준 재설정 필요", period_reset_receiving: "기간 봉 다시 수집 중", calendar_projection_unavailable_before_prepare: "과거 거래일 달력 확인 대기",
  permanent_delete_in_progress: "영구 삭제 진행 중", restore_expired: "복원 기간 만료", saved_coordinate_missing: "저장된 봉 위치 없음", invalid_symbol: "종목 코드가 올바르지 않습니다", empty_symbols: "선택한 종목이 없습니다", unknown_market: "지원하지 않는 시장입니다", "수집 대상 종목 삭제 불가": "수집 대상 종목은 삭제할 수 없습니다",
  new: "접수됨", queued: "순서 대기", running: "수집 중", pausing: "중지 중", paused: "중지됨", completed: "처리 완료", failed: "실패",
  ls_inflight: "LS증권 수집 중", ls_retry_wait: "LS증권 재시도 대기", kis_queued: "한국투자증권 대기", kis_inflight: "한국투자증권 수집 중", kis_retry_wait: "한국투자증권 재시도 대기", settled: "처리 종료",
  provider_gap_unhandled: "증권사 데이터 오류 · 미처리 빈칸", provider_gap_excluded: "증권사 데이터 오류 · 제외 확정 결손", complete_ls: "LS증권 수집 완료", complete_kis: "한국투자증권 수집 완료", no_trade_proved: "거래 없음 확인", not_expected: "수집 불필요",
  missing_retryable: "누락 · 재시도 가능", fallback_unsupported: "보충 수집 미지원", quarantined: "오류로 보류", recovery_conflict: "저장 기록 충돌", missing_terminal: "미수집 · 이번 수집 시도 종료",
  target_removed: "수집 중단", not_collection_target: "수집 대상 아님", not_collected: "저장 데이터 없음", supply_unavailable: "공급 자료 없음", label_unverified: "봉 시각 미확인 보류",
  none: "없음", basis_mismatch: "자료 기준 불일치", provider_global: "증권사 데이터 오류", provider_response_invalid: "공급 자료 형식 오류", provider_transient: "일시적 공급 오류", credential_unavailable: "증권사 연결 정보 확인 필요", generation_busy: "저장 데이터 갱신 중", nonpositive_price: "가격 오류", provider_empty: "공급 자료 없음", integrity_rejected: "자료 오류로 저장하지 못함", retry_exhausted: "재시도 횟수 소진",
  unsupported_version: "지원하지 않는 자료 형식", unsupported: "이 자료는 지원하지 않습니다", protocol_error: "응답 형식 오류", unavailable: "자료 미제공", absent: "자료 없음", invalid: "자료 오류로 저장하지 못함", io_error: "자료 읽기 실패", legacy: "이전 형식 자료", too_large: "조회 범위 초과",
  projection_unavailable: "수집 현황을 아직 확인할 수 없습니다. 잠시 후 새로고침해 주세요.", projection_timeout: "조회 시간이 초과되었습니다. 잠시 후 새로고침해 주세요.", projection_busy: "수집 현황을 조회 중입니다. 잠시 후 새로고침해 주세요.", snapshot_memory_limit: "상세 조회 메모리 한도 도달", detail_too_large: "조회 자료가 많습니다. 종목이나 주기를 좁혀 주세요.",
  minute_evidence_not_supported: "분봉 저장 자료를 아직 확인할 수 없습니다.",
  boundary_evidence_unavailable: "기간봉의 시작과 끝을 확인할 자료가 없습니다.",
  manual_dispatch_not_supported: "이 항목은 화면에서 재수집할 수 없습니다.",
  already_complete: "수집기 완료 기록 있음", non_retryable: "현재 상태는 재수집 대상이 아닙니다.",
  calendar_proof_unlinked: "거래일 달력을 확인하지 못했습니다.",
  checkpoint_io_error: "수집 기록 읽기 실패",
  manifest_io_error: "수집 대상 기록 읽기 실패",
  summary_too_large: "조회 범위 초과",
  invalid_projection: "수집 현황 자료의 형식이 올바르지 않습니다. 잠시 후 새로고침해 주세요. 계속되면 관리자에게 문의해 주세요.",
  expected_bucket_evidence_not_projected: "수집 기록의 상세 자료를 아직 확인할 수 없습니다.", verification_scope_too_large: "조회 범위를 넘었습니다. 종목이나 주기를 좁혀 주세요.", evidence_too_large: "자료가 조회 한도를 넘었습니다.", storage_unavailable: "저장 자료를 확인할 수 없습니다.", calendar_unavailable: "거래일 달력을 확인할 수 없습니다.", calendar_wait_stalled: "거래일 달력 확정을 기다리고 있습니다.", campaign_scope_blocked: "수집 조건을 확인할 수 없어 보류되었습니다.", collection_targets_filtered: "이전 수집 범위에 현재 제외된 대상이 포함되어 있습니다. 건수는 당시 기록이며 현재 대상의 저장 확보율은 따로 확인해야 합니다.",
  queued_for_next_window: "다음 수집 시간 대기", waiting: "대기", rejected: "요청 거절", superseded: "새 요청으로 대체됨", expired: "유효기간 만료", outcome_unknown: "처리 결과 미확인", incomplete: "미완료", conflict: "자료 충돌", certified: "자료 확인 완료", not_performed: "자료 확인 필요", reference_only: "참고 기록", checkpoint_absent: "수집 기록 없음", manifest_absent: "수집 대상 기록 없음", malformed_checkpoint: "수집 기록 형식 오류", manifest_hash_mismatch: "수집 대상 기록 불일치", inconsistent_checkpoint: "수집 기록 불일치", required_checkpoint_field_missing: "이전 수집 기록으로 상세 조회 불가", invalid_source: "수집 자료 오류로 저장하지 못함",
};
export const coordinateStateLabel = (value: unknown) => value == null ? "—" : stateLabels[String(value)] ?? "상태 미확인";
export function coordinateFailureText(row: ObservationRow): string {
  const kind = row.issue_kind;
  const halt = haltStatusLabel(row.halt_status);
  const error = row.last_error_class;
  const sameReason = error === kind
    || (error === "basis_mismatch" && ["basis_other", "ls_period_unconfirmed", "kis_scale_mismatch"].includes(kind ?? ""))
    || (error === "provider_response_invalid" && kind === "ls_missing_outblock")
    || (error === "provider_transient" && kind === "kis_page_cap");
  const hasError = error != null && error !== "none";
  const showKind = kind && !(kind === "provider_empty" && halt) && (kind !== "other" || hasError);
  const label = showKind ? issueKindLabel(kind) : null;
  const detail = hasError && !sameReason ? coordinateStateLabel(error) : null;
  return [label, halt, detail].filter(Boolean).join(" · ") || "—";
}
export const candlePeriodLabel = (value: string) => formatTimeframeDisplay(value);
export const candleMarketLabel = (value: string) => {
  const labels: Record<string, string> = {
    kr: "국내 주식", us: "미국 주식", krx: "한국거래소", nxt: "넥스트레이드", regular: "정규장",
    unified: "통합", premarket: "프리마켓", after: "애프터마켓", daytime: "주간거래", "index/krx": "한국거래소 지수",
  };
  return labels[value.toLowerCase()] ?? "시장 미확인";
};
export function observationError(cause: unknown): string {
  const payload = cause instanceof ApiError ? cause.payload as { error?: { code?: string } } | undefined : undefined;
  const code = payload?.error?.code ?? (cause instanceof Error ? cause.message : "");
  if (code === "too_large") return "수집 기록이 조회 한도를 넘었습니다. 관리자에게 문의해 주세요.";
  if (code && stateLabels[code]) return stateLabels[code];
  return "수집 현황을 조회하지 못했습니다. 잠시 후 새로고침해 주세요.";
}
export function decodeObservationPage(raw: unknown, owner: ObservationOwner): ObservationPage {
  const nonempty = (v: unknown): v is string => typeof v === "string" && v.length > 0;
  const validRow = (row: unknown) => {
    if (!object(row) || !nonempty(row.row_id)) return false;
    if (!["last_error_class", "last_error_summary"].every(k => k in row && nullableString(row[k])) || (row.last_error_class === null) !== (row.last_error_summary === null)) return false;
    // E-CTL owns an open String error_class. Campaign enums must not redefine it.
    if (owner === "ectl") return nonempty(row.request_id) && object(row.key) && ["asset", "market", "symbol", "timeframe"].every(k => nonempty((row.key as Record<string, unknown>)[k])) && typeof row.state === "string" && ["new", "queued", "running", "pausing", "paused", "completed", "failed"].includes(row.state) && typeof row.durable_rows_written === "number" && nullableCount(row.durable_rows_written)
      && ["request_source", "source"].every(k => typeof row[k] === "string")
      && typeof row.attempt === "number" && nullableCount(row.attempt)
      && "last_timestamp" in row && (row.last_timestamp === null || typeof row.last_timestamp === "number" && Number.isSafeInteger(row.last_timestamp))
      && ["created_at", "updated_at"].every(k => nonempty(row[k]) && timestamp(row[k]));
    // New evidence is optional for old servers. Future string codes remain
    // readable so the label owner can present an unknown cause safely.
    if ("issue_kind" in row && !nonempty(row.issue_kind) || "last_seen_at" in row && !timestamp(row.last_seen_at)) return false;
    if ("halt_status" in row && row.halt_status !== null && !isHaltStatus(row.halt_status)) return false;
    return row.owner === owner && ["snapshot_campaign_id", "origin_campaign_id", "asset", "market", "venue", "symbol", "timeframe", "bucket_id"].every(k => nonempty(row[k]))
      && typeof row.execution_state === "string" && ["queued", "ls_inflight", "ls_retry_wait", "kis_queued", "kis_inflight", "kis_retry_wait", "settled"].includes(row.execution_state)
      && typeof row.coverage_state === "string" && ["complete_ls", "complete_kis", "no_trade_proved", "not_expected", "missing_retryable", "fallback_unsupported", "quarantined", "recovery_conflict", "missing_terminal", "supply_unavailable", "target_removed", "provider_gap_unhandled", "provider_gap_excluded"].includes(row.coverage_state)
      && typeof row.was_isolated === "boolean" && "next_retry_at" in row && timestamp(row.next_retry_at) && "resolved_at" in row && timestamp(row.resolved_at)
      && object(row.attempts) && ["ls", "kis"].every(k => typeof (row.attempts as Record<string, unknown>)[k] === "number" && nullableCount((row.attempts as Record<string, unknown>)[k]))
      && row.attempts_scope === "current_persisted_retry_cycle" && [null, "ls", "kis"].includes(row.source as null | string)
      && "source_reason" in row && (row.source === null ? row.source_reason === "not_recorded" : row.source_reason === null)
      && "last_error_class" in row && (row.last_error_class === null || typeof row.last_error_class === "string" && ["none", "recovery_conflict", "basis_mismatch", "provider_global", "provider_response_invalid", "provider_transient", "credential_unavailable", "generation_busy", "nonpositive_price", "provider_empty", "integrity_rejected", "fallback_unsupported", "retry_exhausted", "supply_unavailable", "label_unverified", "target_removed", "storage_pending", "requires_rebase", "period_reset_receiving", "calendar_projection_unavailable_before_prepare"].includes(row.last_error_class))
      && Array.isArray(row.proof_ids) && row.proof_ids.every(nonempty) && row.proof_validation === "not_performed"
      && (row.tx_id === null ? row.tx_id_reason === "not_recorded_in_checkpoint" : nonempty(row.tx_id) && row.tx_id_reason == null);
  };
  if (!object(raw) || raw.schema_version !== 1 || raw.owner !== owner || raw.population !== (owner === "ectl" ? "retained_request_history" : "retained_coordinate_states") || !nonempty(raw.snapshot_id) || !nonempty(raw.observed_at) || !timestamp(raw.observed_at) || !nullableCount(raw.total) || raw.total === null || !nullableCount(raw.returned_count) || raw.returned_count === null || (raw.total as number) < (raw.returned_count as number) || !nullableString(raw.next_cursor) || typeof raw.next_cursor === "string" && (raw.next_cursor.length === 0 || raw.next_cursor.length > 4096) || !Array.isArray(raw.rows) || raw.rows.length !== raw.returned_count || raw.rows.length > 200 || !raw.rows.every(validRow)) throw new Error("protocol_error");
  return raw as ObservationPage;
}
export async function getIngestionPage(owner: ObservationOwner, filters: Record<string, string> = {}, cursor?: string, signal?: AbortSignal): Promise<ObservationPage> {
  const query = new URLSearchParams({ ...filters, limit: "20" });
  if (owner !== "ectl") query.set("owner", owner);
  if (cursor) query.set("cursor", cursor);
  const raw = await apiGet<unknown>(`/api/candles/ingestion/${owner === "ectl" ? "requests" : "coordinates"}?${query}`, { signal });
  return decodeObservationPage(raw, owner);
}
