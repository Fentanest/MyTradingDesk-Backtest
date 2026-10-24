/** N7-§9-O: typed observations, never a live census. Missing evidence stays
 * unavailable. A bad campaign is isolated; a 100% rate alone earns no badge.
 * Transport loss and monotonic client age revoke completion without rewriting
 * the retained server facts; wall-clock freshness guesses were rejected. */
import { apiGet } from "./client";
export const OBSERVATION_OWNERS = ["ectl", "kr_incremental", "us_incremental", "us_period_incremental"] as const;
export type ObservationOwner = typeof OBSERVATION_OWNERS[number];
export type ObservationFailure = "unsupported_version" | "unsupported" | "protocol_error" | "unavailable";
export type ObservationBlock = {
  authority: string; scope: string; unit: string; snapshot_id: string | null;
  observed_at: string | null; source_updated_at: string | null;
  availability: "available" | "absent" | "invalid" | "io_error" | "legacy" | "too_large";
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
  [key: string]: unknown;
};
export type DecodedBlock = { status: "ok"; value: ObservationBlock } | { status: ObservationFailure; legacyProcessing?: number; legacyDiagnostics?: string };
export type ObservationView = Record<ObservationOwner, DecodedBlock>;
const object = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);
const nullableString = (v: unknown) => v === null || typeof v === "string";
const nullableCount = (v: unknown) => v === null || typeof v === "number" && Number.isSafeInteger(v) && v >= 0;
const nullableRate = (v: unknown) => v === null || typeof v === "number" && Number.isFinite(v) && v >= 0 && v <= 100;
const timestamp = (v: unknown) => v === null || typeof v === "string" && /(?:Z|[+-]\d{2}:\d{2})$/.test(v) && Number.isFinite(Date.parse(v));
export function decodeObservationBlock(raw: unknown): DecodedBlock {
  if (!object(raw)) return { status: "protocol_error" };
  if (raw.status === "protocol_error" || raw.status === "unavailable") return { status: raw.status };
  const enumIn = (key: string, values: string[]) => typeof raw[key] === "string" && values.includes(raw[key]);
  const valid = ["authority", "scope", "unit", "evidence_level"].every(k => typeof raw[k] === "string" && raw[k] !== "")
    && ["snapshot_id", "reason"].every(k => k in raw && nullableString(raw[k]))
    && ["observed_at", "source_updated_at"].every(k => k in raw && timestamp(raw[k]))
    && "target" in raw && (raw.target === null || object(raw.target))
    && enumIn("availability", ["available", "absent", "invalid", "io_error", "legacy", "too_large"])
    && enumIn("coverage_state", ["reported_complete", "reported_incomplete", "blocked", "empty", "unavailable"])
    && typeof raw.coverage_complete === "boolean" && typeof raw.projection_stale === "boolean"
    && (raw.reported_coverage_complete === null || typeof raw.reported_coverage_complete === "boolean")
    && ["total", "processed_count", "blocker_count", "projection_age_ms"].every(k => k in raw && nullableCount(raw[k]))
    && ["processing_rate_percent", "coverage_rate_percent"].every(k => k in raw && nullableRate(raw[k]))
    && enumIn("evidence_level", ["request_state_reported", "checkpoint_reported"])
    && raw.target_freshness === "not_evaluated" && raw.current_store_verification === "not_performed";
  if (!valid) return { status: "protocol_error" };
  if (raw.calendar_wait !== undefined && (!object(raw.calendar_wait) || Object.values(raw.calendar_wait).some(wait =>
    !object(wait) || typeof wait.since_target_date !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(wait.since_target_date)
      || typeof wait.open_days !== "number" || !Number.isSafeInteger(wait.open_days) || wait.open_days < 0))) return { status: "protocol_error" };
  const value = raw as ObservationBlock;
  if (value.coverage_complete && (value.coverage_state !== "reported_complete" || value.reported_coverage_complete !== true || value.total === null || value.total <= 0 || value.blocker_count !== 0)) return { status: "protocol_error" };
  if (value.availability !== "available" && (value.coverage_complete || value.coverage_state !== "unavailable" || value.total !== null)) return { status: "protocol_error" };
  return { status: "ok", value };
}
export function decodeIngestionObservability(payload: unknown, nested = false): ObservationView {
  const failed = (status: ObservationFailure): ObservationView => Object.fromEntries(OBSERVATION_OWNERS.map(owner => [owner, { status }])) as ObservationView;
  if (!object(payload)) return failed("protocol_error");
  if (!nested && payload.schema_version === 2) {
    const view = failed("unsupported");
    const queue = object(payload.queue) ? payload.queue : null;
    const coverage = object(payload.coverage) ? payload.coverage : null;
    view.ectl = { status: "unsupported", ...(queue && typeof queue.processing_rate_percent === "number" && nullableRate(queue.processing_rate_percent) ? { legacyProcessing: queue.processing_rate_percent } : {}), ...(coverage ? { legacyDiagnostics: `기존 범위 진단 ${Object.keys(coverage).length}건 · 버킷 완전성 인증 아님` } : {}) };
    return view;
  }
  if (!nested && payload.schema_version !== 3) return failed(typeof payload.schema_version === "number" && payload.schema_version > 3 ? "unsupported_version" : "protocol_error");
  const raw = nested ? payload : payload.ingestion_observability;
  if (!object(raw)) return failed("protocol_error");
  if (raw.status === "unsupported_version" || raw.status === "unavailable" || raw.status === "protocol_error") return failed(raw.status);
  if (raw.schema_version !== 1) return failed(typeof raw.schema_version === "number" && raw.schema_version > 1 ? "unsupported_version" : "protocol_error");
  return Object.fromEntries(OBSERVATION_OWNERS.map(owner => {
    let decoded = decodeObservationBlock(raw[owner]);
    if (decoded.status === "ok") {
      const expected = owner === "ectl" ? ["ectl_request_ledger", "retained_request_history", "request", null] : owner === "kr_incremental" ? ["kr_update_checkpoint", "frozen_campaign", "planned_task", "Asia/Seoul"] : ["us_update_checkpoint", "frozen_run_with_retained_isolation", "planned_leg", "America/New_York"];
      if (decoded.value.authority !== expected[0] || decoded.value.scope !== expected[1] || decoded.value.unit !== expected[2] || decoded.value.market_timezone !== expected[3]) decoded = { status: "protocol_error" };
    }
    return [owner, decoded];
  })) as ObservationView;
}
export type ObservationFreshness = { receivedAtMs: number | null; readFailed: boolean };
export function observationPresentation(block: DecodedBlock, freshness?: ObservationFreshness, nowMs = performance.now()) {
  if (block.status !== "ok") return { complete: false, label: block.status === "unsupported" ? "지원되지 않음" : block.status, processing: block.legacyProcessing === undefined ? "—" : `${block.legacyProcessing.toFixed(1)}%`, coverage: "—", target: "—" };
  const v = block.value;
  const elapsed = freshness?.receivedAtMs == null ? null : nowMs - freshness.receivedAtMs;
  const stale = v.projection_stale || v.projection_age_ms === null || v.projection_age_ms > 15_000
    || freshness !== undefined && (elapsed === null || elapsed < 0 || v.projection_age_ms + elapsed > 15_000);
  const failed = freshness?.readFailed === true;
  const complete = v.availability === "available" && v.coverage_state === "reported_complete" && v.coverage_complete && v.reported_coverage_complete === true && v.blocker_count === 0 && !stale && !failed && !v.degraded_reason && (!v.calendar_wait || Object.keys(v.calendar_wait).length === 0);
  const labels = { reported_complete: "캠페인 완료 기록", reported_incomplete: "캠페인 미완 기록", blocked: "차단 사유 있음", empty: "대상 없음", unavailable: "완전성 지원되지 않음" };
  const waitDays = v.calendar_wait ? Math.max(0, ...Object.values(v.calendar_wait).map(wait => wait.open_days)) : 0;
  return { complete, label: failed ? "관측 갱신 실패" : stale ? "관측 갱신 지연" : v.calendar_wait && Object.keys(v.calendar_wait).length > 0 ? `달력 확정 대기 ${waitDays}일` : labels[v.coverage_state], processing: v.processing_rate_percent === null ? "—" : `${v.processing_rate_percent.toFixed(1)}%`, coverage: v.coverage_rate_percent === null ? "—" : `${v.coverage_rate_percent.toFixed(1)}%`, target: typeof v.target?.target_date === "string" ? v.target.target_date : "—" };
}
export async function getIngestionSummary(signal?: AbortSignal): Promise<ObservationView> {
  return decodeIngestionObservability(await apiGet<unknown>("/api/candles/ingestion/summary", { signal }));
}
export type ObservationPage = { schema_version: 1; population: string; owner: ObservationOwner; snapshot_id: string; observed_at: string; total: number; returned_count: number; next_cursor: string | null; rows: Record<string, unknown>[] };
export const coordinateStateLabel = (value: unknown) => value === "target_removed" ? "수집 중단" : value === "not_collection_target" ? "수집 대상 아님" : value === "not_collected" ? "저장 데이터 없음" : value === "supply_unavailable" ? "공급 부재" : value === "label_unverified" ? "라벨 미확인 보류" : String(value ?? "—");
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
    return row.owner === owner && ["snapshot_campaign_id", "origin_campaign_id", "asset", "market", "venue", "symbol", "timeframe", "bucket_id"].every(k => nonempty(row[k]))
      && typeof row.execution_state === "string" && ["queued", "ls_inflight", "ls_retry_wait", "kis_queued", "kis_inflight", "kis_retry_wait", "settled"].includes(row.execution_state)
      && typeof row.coverage_state === "string" && ["complete_ls", "complete_kis", "no_trade_proved", "not_expected", "missing_retryable", "fallback_unsupported", "quarantined", "recovery_conflict", "missing_terminal", "supply_unavailable", "target_removed"].includes(row.coverage_state)
      && typeof row.was_isolated === "boolean" && "next_retry_at" in row && timestamp(row.next_retry_at) && "resolved_at" in row && timestamp(row.resolved_at)
      && object(row.attempts) && ["ls", "kis"].every(k => typeof (row.attempts as Record<string, unknown>)[k] === "number" && nullableCount((row.attempts as Record<string, unknown>)[k]))
      && row.attempts_scope === "current_persisted_retry_cycle" && [null, "ls", "kis"].includes(row.source as null | string)
      && "source_reason" in row && (row.source === null ? row.source_reason === "not_recorded" : row.source_reason === null)
      && "last_error_class" in row && (row.last_error_class === null || typeof row.last_error_class === "string" && ["none", "recovery_conflict", "basis_mismatch", "provider_global", "provider_response_invalid", "provider_transient", "credential_unavailable", "generation_busy", "nonpositive_price", "provider_empty", "integrity_rejected", "fallback_unsupported", "retry_exhausted", "supply_unavailable", "label_unverified", "target_removed"].includes(row.last_error_class))
      && Array.isArray(row.proof_ids) && row.proof_ids.every(nonempty) && row.proof_validation === "not_performed"
      && row.tx_id === null && row.tx_id_reason === "not_recorded_in_checkpoint";
  };
  if (!object(raw) || raw.schema_version !== 1 || raw.owner !== owner || raw.population !== (owner === "ectl" ? "retained_request_history" : "retained_coordinate_states") || !nonempty(raw.snapshot_id) || !nonempty(raw.observed_at) || !timestamp(raw.observed_at) || !nullableCount(raw.total) || raw.total === null || !nullableCount(raw.returned_count) || raw.returned_count === null || (raw.total as number) < (raw.returned_count as number) || !nullableString(raw.next_cursor) || typeof raw.next_cursor === "string" && (raw.next_cursor.length === 0 || raw.next_cursor.length > 4096) || !Array.isArray(raw.rows) || raw.rows.length !== raw.returned_count || raw.rows.length > 200 || !raw.rows.every(validRow)) throw new Error("protocol_error");
  return raw as ObservationPage;
}
export async function getIngestionPage(owner: ObservationOwner, filters: Record<string, string> = {}, cursor?: string, signal?: AbortSignal): Promise<ObservationPage> {
  const query = new URLSearchParams({ ...filters, limit: "100" });
  if (owner !== "ectl") query.set("owner", owner);
  if (cursor) query.set("cursor", cursor);
  const raw = await apiGet<unknown>(`/api/candles/ingestion/${owner === "ectl" ? "requests" : "coordinates"}?${query}`, { signal });
  return decodeObservationPage(raw, owner);
}
