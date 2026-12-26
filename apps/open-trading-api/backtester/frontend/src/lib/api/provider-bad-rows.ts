/** BT-BADROW Unit 3: UI projection of the fixed v2 provider bad-row API (API-SCHEMA.md).
 * Core owns every fact; this module only builds queries, validates the shape it
 * renders, and binds operator challenges. Missing/unknown fields are never read
 * as "empty" or "healthy". */
import { sha256Hex } from "@/lib/safe-crypto";
import { apiGet, apiMutate } from "./client";
import { opsRequestOptions, withOpsSession } from "./ops-session";
import { issueOperatorChallenge } from "./system-status";

export type BadRowStatus = "detected_unhandled" | "approved_excluded" | "resolved_by_provider";
export type BadRowSegment = "needs" | "auto" | "done";
export type ParsedOhlcv = { open: number | null; high: number | null; low: number | null; close: number | null; volume: number | null };
export type RefetchResult = { outcome: "still_invalid" | "normal_stored_wal_pending" | "normal_stored_finality_pending" | "resolved_by_provider" | "row_absent" | "range_not_reached" | "provider_retention_expired" | "blocked" | "failed"; reason: string | null; result_ref: unknown; response_sha256: string | null; provider_document_id: string | null };
export type Refetch = {
  observation_revision: number; request_id: string; state: "queued" | "running" | "completed" | "failed" | "deferred" | "unconfirmed";
  queued_at: string; started_at: string | null; last_attempt_at: string | null; completed_at: string | null; next_retry_at: string | null; result: RefetchResult | null;
};
export type Correction = { state: "wal_pending" | "finality_pending" | "eligible_settled"; finality: "pending" | "confirmed" | "not_required"; stored_at: string; settled_at: string | null };
export type PublicItem = {
  id: string; revision: number; observation_revision: number;
  market: "kr" | "us"; venue: string; session: string; symbol: string; period: string; provider: string; tr_id: string; price_basis: string;
  date: string | null; timestamp: number | null; bucket: string | null; status: BadRowStatus;
  violation_kinds: string[]; problem_fields: string[]; parsed_ohlcv: ParsedOhlcv;
  raw_row_sha256: string; current_raw_row_sha256s: string[]; conflict_count: number;
  first_detected_at: string; last_seen_at: string; last_checked_at: string | null; next_check_at: string | null;
  canonical_present: boolean | null; refetch: Refetch | null; refetch_is_current: boolean; correction: Correction | null; resolution: { resolved_at: string } | null;
};
export type ListPage = { schema_version: number; revision: number; approval_revision: number; total: number; page: number; page_size: number; items: PublicItem[] };
export type RecheckSummary = {
  connected: boolean; worker_active: boolean; worker_status: "not_connected" | "running" | "idle" | "stopped" | "unknown";
  last_tick_at: string | null; worker_started_at?: string | null; last_attempt_at: string | null; last_completed_at: string | null; last_failure_at: string | null; last_failure: string | null;
  due_count: number; queued_count: number; running_count: number; delayed_count: number; failure_count: number;
};
/** 첫 tick 이 없고 worker 기동 후 180초(서버 신선도 기준) 이내일 때만 기동 대기, 그 외 비활성은 경보. */
export function workerNotice(r: RecheckSummary, checkedAt: string): "none" | "booting" | "stopped" {
  if (!r.connected || r.worker_active) return "none";
  if (r.last_tick_at !== null || !r.worker_started_at) return "stopped";
  const age = (Date.parse(checkedAt) - Date.parse(r.worker_started_at)) / 1000;
  return age >= 0 && age <= 180 ? "booting" : "stopped";
}
export type Summary = {
  schema_version: number; revision: number; approval_revision: number; checked_at: string;
  unhandled_count: number; approved_excluded_count: number; resolved_count: number; old_unhandled_count: number;
  unhandled_gap_count: number; approved_excluded_gap_count: number; unknown_gap_count: number; refetch: RecheckSummary;
};
export type Observation = { raw_row: unknown; raw_row_sha256: string; response_sha256: string; raw_response_ref: string; row_index: number | null; source_evidence: { page_index: number } & Record<string, unknown> };
export type Decision = { reason: string; at: string; actor: string };
export type Detail = { item: PublicItem; observation: Observation; conflicting_observations: Observation[]; decision: Decision | null };
export type HistoryEvent = { sequence: number; kind: string; at: string; actor: string; reason: string | null };
export type Neighbor = { candle: { ts: number; open: number; high: number; low: number; close: number; volume: number }; source: string; price_basis: string };
export type Neighbors = { id: string; before: Neighbor[]; after: Neighbor[] };
export type Filters = { market: "kr" | "us"; status?: string; segment?: BadRowSegment; venue?: string; session?: string; symbol?: string; period?: string; violation_kind?: string; date_from?: string; date_to?: string; page?: number };
export type Selection = { id: string; revision: number; raw_row_sha256: string };
export type BadRowAction = "approve" | "revoke" | "refetch";

import {
  isFiniteNumber,
  isOneOf,
  isPlainObject,
  isSafeNonNegInt,
} from "@/generated/frontend-shared/utils/runtime-guards";
const object = isPlainObject;
const STATUSES = ["detected_unhandled", "approved_excluded", "resolved_by_provider"];
const REFETCH_STATES = ["queued", "running", "completed", "failed", "deferred", "unconfirmed"];
const OUTCOMES = ["still_invalid", "normal_stored_wal_pending", "normal_stored_finality_pending", "resolved_by_provider", "row_absent", "range_not_reached", "provider_retention_expired", "blocked", "failed"];
const REASONS = ["window_closed", "target_removed", "date_unknown", "pending_settlement", "price_basis_conflict", "storage_unavailable", "provider_unavailable", "credential_rejected", "budget_exhausted", "provider_no_data", "unexplained_response"];
const WORKERS = ["not_connected", "running", "idle", "stopped", "unknown"];
const CORRECTIONS = ["wal_pending", "finality_pending", "eligible_settled"];
const FINALITY = ["pending", "confirmed", "not_required"];
const str = (v: unknown) => typeof v === "string" && v !== "";
const nstr = (v: unknown) => v === null || typeof v === "string";
const num = (v: unknown) => isFiniteNumber(v);
const count = (v: unknown) => isSafeNonNegInt(v);
const nnum = (v: unknown) => v === null || num(v);
const oneOf = (v: unknown, values: readonly string[]) => isOneOf(v, values);
const validRefetch = (v: unknown) => v === null || (object(v) && count(v.observation_revision) && str(v.request_id) && oneOf(v.state, REFETCH_STATES) && str(v.queued_at)
  && ["started_at", "last_attempt_at", "completed_at", "next_retry_at"].every(k => nstr(v[k]))
  && (v.result === null || (object(v.result) && oneOf(v.result.outcome, OUTCOMES) && (v.result.reason === null || oneOf(v.result.reason, REASONS)))));
const validCorrection = (v: unknown) => v === null || (object(v) && oneOf(v.state, CORRECTIONS) && oneOf(v.finality, FINALITY) && str(v.stored_at) && nstr(v.settled_at));
const validItem = (v: unknown) => object(v) && str(v.id) && count(v.revision) && count(v.observation_revision)
  && (v.market === "kr" || v.market === "us") && ["venue", "session", "symbol", "period", "provider", "tr_id", "price_basis", "raw_row_sha256", "first_detected_at", "last_seen_at"].every(k => str(v[k]))
  && nstr(v.date) && nnum(v.timestamp) && nstr(v.bucket) && oneOf(v.status, STATUSES)
  && Array.isArray(v.violation_kinds) && v.violation_kinds.every(str) && Array.isArray(v.problem_fields) && v.problem_fields.every(str)
  && object(v.parsed_ohlcv) && ["open", "high", "low", "close", "volume"].every(k => k in (v.parsed_ohlcv as object) && nnum((v.parsed_ohlcv as Record<string, unknown>)[k]))
  && Array.isArray(v.current_raw_row_sha256s) && count(v.conflict_count) && nstr(v.last_checked_at) && nstr(v.next_check_at)
  && (v.canonical_present === null || typeof v.canonical_present === "boolean") && typeof v.refetch_is_current === "boolean"
  && validRefetch(v.refetch) && validCorrection(v.correction) && (v.resolution === null || (object(v.resolution) && str(v.resolution.resolved_at)));

/** Missing/unknown required fields are an explicit error, never an empty list or false/0. */
function decodeList(raw: unknown): ListPage {
  if (!object(raw) || raw.schema_version !== 2 || !Array.isArray(raw.items) || !["revision", "approval_revision", "total", "page", "page_size"].every(k => count(raw[k])) || !raw.items.every(validItem)) throw new Error("provider-bad-rows: unsupported list response");
  return raw as unknown as ListPage;
}
function decodeSummary(raw: unknown): Summary {
  const r = object(raw) ? raw.refetch : null;
  if (!object(raw) || raw.schema_version !== 2 || !str(raw.checked_at)
    || !["revision", "approval_revision", "unhandled_count", "approved_excluded_count", "resolved_count", "old_unhandled_count", "unhandled_gap_count", "approved_excluded_gap_count", "unknown_gap_count"].every(k => count(raw[k]))
    || !object(r) || typeof r.connected !== "boolean" || typeof r.worker_active !== "boolean" || !oneOf(r.worker_status, WORKERS)
    || !["last_tick_at", "last_attempt_at", "last_completed_at", "last_failure_at"].every(k => nstr(r[k])) || !(r.worker_started_at === undefined || nstr(r.worker_started_at)) || !(r.last_failure === null || oneOf(r.last_failure, REASONS))
    || !["due_count", "queued_count", "running_count", "delayed_count", "failure_count"].every(k => count(r[k]))) throw new Error("provider-bad-rows: unsupported summary response");
  return raw as unknown as Summary;
}
function decodeDetail(raw: unknown): Detail {
  const obs = (o: unknown) => object(o) && str(o.raw_row_sha256) && str(o.response_sha256) && "raw_row" in o && (o.row_index === null || count(o.row_index)) && object(o.source_evidence) && count(o.source_evidence.page_index);
  if (!object(raw) || !validItem(raw.item) || !obs(raw.observation) || !Array.isArray(raw.conflicting_observations) || !raw.conflicting_observations.every(obs)
    || !(raw.decision === null || (object(raw.decision) && str(raw.decision.reason) && str(raw.decision.at)))) throw new Error("provider-bad-rows: unsupported detail response");
  return raw as unknown as Detail;
}
function decodeHistory(raw: unknown): { id: string; events: HistoryEvent[] } {
  if (!object(raw) || !Array.isArray(raw.events) || !raw.events.every(e => object(e) && count(e.sequence) && str(e.kind) && str(e.at) && nstr(e.reason))) throw new Error("provider-bad-rows: unsupported history response");
  return raw as unknown as { id: string; events: HistoryEvent[] };
}
function decodeNeighbors(raw: unknown): Neighbors {
  const n = (v: unknown) => object(v) && object(v.candle) && ["ts", "open", "high", "low", "close", "volume"].every(k => num((v.candle as Record<string, unknown>)[k]));
  if (!object(raw) || !Array.isArray(raw.before) || !Array.isArray(raw.after) || !raw.before.every(n) || !raw.after.every(n)) throw new Error("provider-bad-rows: unsupported neighbors response");
  return raw as unknown as Neighbors;
}

const root = "/api/candles/provider-bad-rows";
export function badRowQuery(filters: Filters): string {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(filters)) if (value !== undefined && value !== "" && !(key === "page" && value === 1)) params.set(key, String(value));
  return params.toString();
}
const withQuery = (path: string, filters: Filters) => `${path}?${badRowQuery(filters)}`;

export const getBadRows = async (filters: Filters, signal?: AbortSignal) => decodeList(await apiGet<unknown>(withQuery(root, filters), { signal }));
export const getBadRowSummary = async (filters: Filters, signal?: AbortSignal) => decodeSummary(await apiGet<unknown>(withQuery(`${root}/summary`, { ...filters, page: undefined, segment: undefined }), { signal }));
export const getBadRowNeighbors = async (id: string, signal?: AbortSignal) => decodeNeighbors(await apiGet<unknown>(`${root}/${id}/neighbors`, { signal }));
export const getBadRowDetail = async (id: string, token: string = "", signal?: AbortSignal) =>
  withOpsSession(async () => decodeDetail(await apiGet<unknown>(`${root}/${id}`, opsRequestOptions(token, signal))), token);
export const getBadRowHistory = async (id: string, token: string = "", signal?: AbortSignal) =>
  withOpsSession(async () => decodeHistory(await apiGet<unknown>(`${root}/${id}/history`, opsRequestOptions(token, signal))), token);
/** Active-request status path (fixed API). Unit 2 defines the body; the UI only uses it as a "changed, reload the list" signal. 501 = not connected. */
export const getRefetchStatus = (requestId: string, token: string = "", signal?: AbortSignal) =>
  withOpsSession(() => apiGet<unknown>(`/api/system/ops/provider-bad-rows/refetch/${encodeURIComponent(requestId)}`, opsRequestOptions(token, signal)), token);

/** Nav badge: undefined means "unknown" (never rendered as zero). */
export async function getUnhandledCount(signal?: AbortSignal): Promise<number | undefined> {
  try { return (await getBadRowSummary({ market: "kr" }, signal)).unhandled_count + (await getBadRowSummary({ market: "us" }, signal)).unhandled_count; }
  catch { return undefined; }
}

/** Tab badge: KR+US old_unhandled_count sum; undefined means "unknown" (never rendered as zero). */
export async function getOldUnhandledCount(signal?: AbortSignal): Promise<number | undefined> {
  try {
    const [kr, us] = await Promise.all([
      getBadRowSummary({ market: "kr" }, signal),
      getBadRowSummary({ market: "us" }, signal),
    ]);
    return kr.old_unhandled_count + us.old_unhandled_count;
  } catch {
    return undefined;
  }
}

/** Go encoding/json parity for the challenge digest: <,>,&,U+2028/9 escaped, rest UTF-8. */
export function goJsonString(value: string): string {
  let out = "\"";
  for (const ch of value) {
    const code = ch.codePointAt(0)!;
    if (ch === "\"") out += "\\\"";
    else if (ch === "\\") out += "\\\\";
    else if (ch === "\n") out += "\\n";
    else if (ch === "\r") out += "\\r";
    else if (ch === "\t") out += "\\t";
    else if (ch === "\b") out += "\\b";
    else if (ch === "\f") out += "\\f";
    else if (code < 0x20 || ch === "<" || ch === ">" || ch === "&" || code === 0x2028 || code === 0x2029) out += `\\u${code.toString(16).padStart(4, "0")}`;
    else if (code >= 0xd800 && code <= 0xdfff) out += "\\ufffd";
    else out += ch;
  }
  return `${out}"`;
}

export class BadRowBatchError extends Error {}

/** Trim, sort by id, collapse exact duplicates; same id with other revision/hash is rejected. */
export function normalizeBatch(items: Selection[], reason: string) {
  const trimmed = reason.trim();
  if (!trimmed || [...trimmed].length > 1000) throw new BadRowBatchError("사유는 1~1000자로 입력해 주세요.");
  const byId = new Map<string, Selection>();
  for (const item of items) {
    const prior = byId.get(item.id);
    if (prior && (prior.revision !== item.revision || prior.raw_row_sha256 !== item.raw_row_sha256)) throw new BadRowBatchError("같은 항목이 다른 상태로 중복 선택되었습니다.");
    byId.set(item.id, { id: item.id, revision: item.revision, raw_row_sha256: item.raw_row_sha256 });
  }
  const sorted = [...byId.values()].sort((a, b) => a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
  if (sorted.length < 1 || sorted.length > 20) throw new BadRowBatchError("한 번에 1~20건까지 처리할 수 있습니다.");
  return { items: sorted, reason: trimmed };
}

export const BAD_ROW_CHUNK_SIZE = 20;
export type BadRowChunkProgress = {
  completedChunks: number;
  totalChunks: number;
  processedItems: number;
  totalItems: number;
  completedIds?: string[];
  failedChunk?: number;
};

/** Collapse exact duplicate ids, reject conflicting revisions/hashes, sort by id and split into API-sized chunks. */
export function chunkBadRowSelections(items: Selection[], chunkSize = BAD_ROW_CHUNK_SIZE): Selection[][] {
  if (!Number.isSafeInteger(chunkSize) || chunkSize < 1 || chunkSize > 20) {
    throw new BadRowBatchError("한 번에 1~20건까지 처리할 수 있습니다.");
  }
  const byId = new Map<string, Selection>();
  for (const item of items) {
    const prior = byId.get(item.id);
    if (prior && (prior.revision !== item.revision || prior.raw_row_sha256 !== item.raw_row_sha256)) {
      throw new BadRowBatchError("같은 항목이 다른 상태로 중복 선택되었습니다.");
    }
    byId.set(item.id, { id: item.id, revision: item.revision, raw_row_sha256: item.raw_row_sha256 });
  }
  const sorted = [...byId.values()].sort((a, b) => a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
  const chunks: Selection[][] = [];
  for (let index = 0; index < sorted.length; index += chunkSize) chunks.push(sorted.slice(index, index + chunkSize));
  return chunks;
}

/**
 * Run a bad-row mutation sequentially over 1..20-item chunks.
 * Each chunk gets its own idempotency key (`keyPrefix-chunk-1`, ...) and progress is reported
 * before the first chunk and after every completed chunk. A failed chunk reports progress and
 * rethrows the original error so callers keep HTTP status semantics.
 */
export async function changeBadRowsInChunks(
  action: BadRowAction,
  token: string,
  items: Selection[],
  reason: string,
  keyPrefix: string,
  onProgress?: (progress: BadRowChunkProgress) => void,
): Promise<MutationResult[]> {
  const trimmed = reason.trim();
  if (!trimmed || [...trimmed].length > 1000) throw new BadRowBatchError("사유는 1~1000자로 입력해 주세요.");
  const chunks = chunkBadRowSelections(items, BAD_ROW_CHUNK_SIZE);
  if (chunks.length === 0) throw new BadRowBatchError("한 번에 1~20건까지 처리할 수 있습니다.");
  const totalItems = chunks.reduce((sum, chunk) => sum + chunk.length, 0);
  const completedIds: string[] = [];
  const emitProgress = (snapshot: BadRowChunkProgress) => {
    if (!onProgress) return;
    Object.defineProperty(snapshot, "completedIds", { value: [...completedIds], enumerable: false, configurable: true });
    onProgress(snapshot);
  };
  const progress: BadRowChunkProgress = {
    completedChunks: 0,
    totalChunks: chunks.length,
    processedItems: 0,
    totalItems,
  };
  emitProgress({ ...progress });
  const results: MutationResult[] = [];
  for (let index = 0; index < chunks.length; index += 1) {
    const chunk = chunks[index];
    try {
      const result = await changeBadRows(action, token, chunk, trimmed, `${keyPrefix}-chunk-${index + 1}`);
      results.push(result);
      progress.completedChunks += 1;
      progress.processedItems += chunk.length;
      completedIds.push(...chunk.map(item => item.id));
      emitProgress({ ...progress });
    } catch (error) {
      emitProgress({ ...progress, failedChunk: index + 1 });
      throw error;
    }
  }
  return results;
}

/** YYYY-MM-DD cutoff `years` before `now` (UTC date), used by the recent-window quick filter. */
export function dateFromYearsAgo(years: number, now = new Date()): string {
  const cutoff = new Date(Date.UTC(now.getUTCFullYear() - years, now.getUTCMonth(), now.getUTCDate()));
  return cutoff.toISOString().slice(0, 10);
}

export async function badRowBinding(action: BadRowAction, items: Selection[], reason: string, key: string) {
  const batch = normalizeBatch(items, reason);
  const itemJson = batch.items.map(i => `{"id":${goJsonString(i.id)},"revision":${i.revision},"raw_row_sha256":${goJsonString(i.raw_row_sha256)}}`).join(",");
  const canonical = `{"action":${goJsonString(action)},"items":[${itemJson}],"reason":${goJsonString(batch.reason)}}`;
  const scope = { request_id: `badrow1:${await sha256Hex(canonical)}` };
  return { batch, binding: { operation_class: `provider_bad_row_${action}`, scope, idempotency_key: key } };
}

export type MutationResult = { status: "success"; revision: number; approval_revision: number; items: { id: string; revision: number; status: string }[]; request_id: string } | { deduplicated: true; request_id: string; result_class: string };

export async function changeBadRows(action: BadRowAction, token: string = "", items: Selection[], reason: string, key: string): Promise<MutationResult> {
  return withOpsSession(async () => {
    const { batch, binding } = await badRowBinding(action, items, reason, key);
    const challenge = await issueOperatorChallenge(token, binding);
    return apiMutate<MutationResult>(`/api/system/ops/provider-bad-rows/${action}`, "POST", {
      scope: binding.scope, idempotency_key: key, challenge_id: challenge.challenge_id, items: batch.items, reason: batch.reason,
    }, opsRequestOptions(token));
  }, token);
}
