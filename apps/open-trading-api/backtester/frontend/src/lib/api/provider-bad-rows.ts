/** BT-BADROW Unit 3: UI projection of the fixed v2 provider bad-row API (API-SCHEMA.md).
 * Core owns every fact; this module only builds queries, validates the shape it
 * renders, and binds operator challenges. Missing/unknown fields are never read
 * as "empty" or "healthy". */
import { apiGet, apiMutate } from "./client";
import { issueOperatorChallenge } from "./system-status";

export type BadRowStatus = "detected_unhandled" | "approved_excluded" | "resolved_by_provider";
export type ParsedOhlcv = { open: number | null; high: number | null; low: number | null; close: number | null; volume: number | null };
export type RefetchResult = { outcome: string; reason: string | null; result_ref: unknown; response_sha256: string | null; provider_document_id: string | null };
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
  last_tick_at: string | null; last_attempt_at: string | null; last_completed_at: string | null; last_failure_at: string | null; last_failure: string | null;
  due_count: number; queued_count: number; running_count: number; delayed_count: number; failure_count: number;
};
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
export type Filters = { market: "kr" | "us"; status?: string; venue?: string; session?: string; symbol?: string; period?: string; violation_kind?: string; date_from?: string; date_to?: string; page?: number };
export type Selection = { id: string; revision: number; raw_row_sha256: string };
export type BadRowAction = "approve" | "revoke" | "refetch";

const object = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);
const STATUSES = ["detected_unhandled", "approved_excluded", "resolved_by_provider"];
const validItem = (v: unknown) => object(v) && typeof v.id === "string" && typeof v.revision === "number" && typeof v.observation_revision === "number"
  && (v.market === "kr" || v.market === "us") && typeof v.symbol === "string" && typeof v.period === "string" && typeof v.status === "string" && STATUSES.includes(v.status)
  && Array.isArray(v.violation_kinds) && Array.isArray(v.problem_fields) && object(v.parsed_ohlcv) && typeof v.raw_row_sha256 === "string";

/** An old/foreign response is an error, not an empty list. */
function decodeList(raw: unknown): ListPage {
  if (!object(raw) || raw.schema_version !== 2 || !Array.isArray(raw.items) || typeof raw.total !== "number" || !raw.items.every(validItem)) throw new Error("provider-bad-rows: unsupported list response");
  return raw as unknown as ListPage;
}
function decodeSummary(raw: unknown): Summary {
  if (!object(raw) || raw.schema_version !== 2 || typeof raw.unhandled_count !== "number" || !object(raw.refetch)) throw new Error("provider-bad-rows: unsupported summary response");
  return raw as unknown as Summary;
}

const root = "/api/candles/provider-bad-rows";
export function badRowQuery(filters: Filters): string {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(filters)) if (value !== undefined && value !== "" && !(key === "page" && value === 1)) params.set(key, String(value));
  return params.toString();
}
const auth = (token: string) => ({ headers: { Authorization: `Bearer ${token}` } });
const withQuery = (path: string, filters: Filters) => `${path}?${badRowQuery(filters)}`;

export const getBadRows = async (filters: Filters, signal?: AbortSignal) => decodeList(await apiGet<unknown>(withQuery(root, filters), { signal }));
export const getBadRowSummary = async (filters: Filters, signal?: AbortSignal) => decodeSummary(await apiGet<unknown>(withQuery(`${root}/summary`, { ...filters, page: undefined }), { signal }));
export const getBadRowNeighbors = (id: string, signal?: AbortSignal) => apiGet<Neighbors>(`${root}/${id}/neighbors`, { signal });
export const getBadRowDetail = (id: string, token: string, signal?: AbortSignal) => apiGet<Detail>(`${root}/${id}`, { ...auth(token), signal });
export const getBadRowHistory = (id: string, token: string, signal?: AbortSignal) => apiGet<{ id: string; events: HistoryEvent[] }>(`${root}/${id}/history`, { ...auth(token), signal });

/** Nav badge: undefined means "unknown" (never rendered as zero). */
export async function getUnhandledCount(signal?: AbortSignal): Promise<number | undefined> {
  try { return (await getBadRowSummary({ market: "kr" }, signal)).unhandled_count + (await getBadRowSummary({ market: "us" }, signal)).unhandled_count; }
  catch { return undefined; }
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

export async function badRowBinding(action: BadRowAction, items: Selection[], reason: string, key: string) {
  const batch = normalizeBatch(items, reason);
  const itemJson = batch.items.map(i => `{"id":${goJsonString(i.id)},"revision":${i.revision},"raw_row_sha256":${goJsonString(i.raw_row_sha256)}}`).join(",");
  const canonical = `{"action":${goJsonString(action)},"items":[${itemJson}],"reason":${goJsonString(batch.reason)}}`;
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(canonical));
  const scope = { request_id: `badrow1:${Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, "0")).join("")}` };
  return { batch, binding: { operation_class: `provider_bad_row_${action}`, scope, idempotency_key: key } };
}

export type MutationResult = { status: "success"; revision: number; approval_revision: number; items: { id: string; revision: number; status: string }[]; request_id: string } | { deduplicated: true; request_id: string; result_class: string };

export async function changeBadRows(action: BadRowAction, token: string, items: Selection[], reason: string, key: string): Promise<MutationResult> {
  const { batch, binding } = await badRowBinding(action, items, reason, key);
  const challenge = await issueOperatorChallenge(token, binding);
  return apiMutate<MutationResult>(`/api/system/ops/provider-bad-rows/${action}`, "POST", {
    scope: binding.scope, idempotency_key: key, challenge_id: challenge.challenge_id, items: batch.items, reason: batch.reason,
  }, auth(token));
}
