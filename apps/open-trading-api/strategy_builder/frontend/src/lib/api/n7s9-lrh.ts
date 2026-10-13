/** N7-§9-L/R/H strict browser boundary.
 *
 * L is an immutable, server-issued snapshot. R accepts only the retry
 * descriptor carried by one L row. H is optional on old servers, but consumers
 * always receive a typed unavailable object so absence can never be read as
 * verified persistence.
 */
import { apiGet, apiPost, type ApiRequestOptions } from "./client";

type Obj = Record<string, unknown>;
const object = (value: unknown): value is Obj => value !== null && typeof value === "object" && !Array.isArray(value);
const text = (value: unknown): value is string => typeof value === "string";
const nonempty = (value: unknown): value is string => text(value) && value.length > 0;
const count = (value: unknown): value is number => typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
const integerOrNull = (value: unknown): value is number | null => value === null || count(value);
const nullableText = (value: unknown): value is string | null => value === null || text(value);
const utcOrNull = (value: unknown): value is string | null => value === null || text(value) && /(?:Z|[+-]\d{2}:\d{2})$/.test(value) && Number.isFinite(Date.parse(value));
const oneOf = (value: unknown, values: readonly string[]) => text(value) && values.includes(value);
const has = (value: Obj, keys: readonly string[]) => keys.every((key) => Object.hasOwn(value, key));
const allCounts = (value: Obj, keys: readonly string[]) => keys.every((key) => count(value[key]));
const allNonempty = (value: Obj, keys: readonly string[]) => keys.every((key) => nonempty(value[key]));
const hash = (value: unknown, prefix = "") => text(value) && new RegExp(`^${prefix}[a-f0-9]{64}$`).test(value);

export type PersistenceIdentity = {
  asset: string; market: string; venue: string; symbol: string; timeframe: string; market_timezone: string;
};
export type PersistenceCoverage = Obj & {
  schema_version: 1;
  scope: "returned_confirmed_history";
  identity: PersistenceIdentity;
  requested_range: { from_ts: number | null; to_ts: number | null };
  evaluated_range: { from_ts: number; to_ts: number } | null;
  status: "verified" | "partial" | "unavailable" | "conflict" | "empty";
  coverage_state: "complete" | "incomplete" | "unavailable" | "conflict" | "empty";
  coverage_complete: boolean;
  reason: string | null;
  observed_at: string | null;
  historical_rows: number | null;
  excluded_live_rows: number | null;
  source_mix: { unit: "returned_historical_row"; total: number; ls: number; kis: number; legacy_unattributed: number; unknown: number } | null;
  missing_buckets: { coordinate_id: string; bucket_id: string; reason: string }[] | null;
  generation: { snapshot_id: string | null; calendar: string | null; slot_contract: string | null };
  segments: Array<{
    identity: PersistenceIdentity; from_ts: number; to_ts: number;
    ledger_epoch: string | null; metadata_generation: number | null;
    coordinate_snapshot_id: string; rows_sha256: string; proof_ids: string[]; tx_ids: string[];
  }>;
  rows_sha256: string | null;
  truncated: boolean;
};

export function unavailablePersistenceCoverage(reason: string, truncated = reason === "metadata_too_large"): PersistenceCoverage {
  return {
    schema_version: 1,
    scope: "returned_confirmed_history",
    identity: { asset: "", market: "", venue: "", symbol: "", timeframe: "", market_timezone: "" },
    requested_range: { from_ts: null, to_ts: null }, evaluated_range: null,
    status: "unavailable", coverage_state: "unavailable", coverage_complete: false,
    reason, observed_at: null, historical_rows: null, excluded_live_rows: null,
    source_mix: null, missing_buckets: null,
    generation: { snapshot_id: null, calendar: null, slot_contract: null },
    segments: [], rows_sha256: null, truncated,
  };
}

function persistenceIdentity(value: unknown): value is PersistenceIdentity {
  return object(value) && ["asset", "market", "venue", "symbol", "timeframe", "market_timezone"].every((key) => nonempty(value[key]) && String(value[key]).length <= 128);
}

/** Unknown additive keys survive a valid decode. Invalid/future/absent metadata
 * is downgraded locally and never invalidates the OHLCV response. */
export function decodePersistenceCoverage(raw: unknown, expected: Partial<PersistenceIdentity> = {}): PersistenceCoverage {
  if (raw === undefined) return unavailablePersistenceCoverage("old_server_or_not_supported");
  if (raw === null || !object(raw)) return unavailablePersistenceCoverage("invalid_metadata");
  let encodedBytes = 0;
  try { encodedBytes = new TextEncoder().encode(JSON.stringify(raw)).byteLength; } catch { return unavailablePersistenceCoverage("invalid_metadata"); }
  if (encodedBytes > 1 << 20) return unavailablePersistenceCoverage("metadata_too_large");
  if (typeof raw.schema_version === "number" && raw.schema_version > 1) return unavailablePersistenceCoverage("unsupported_version");
  const required = ["schema_version", "scope", "identity", "requested_range", "evaluated_range", "status", "coverage_state", "coverage_complete", "reason", "observed_at", "historical_rows", "excluded_live_rows", "source_mix", "missing_buckets", "generation", "segments", "rows_sha256", "truncated"];
  if (raw.schema_version !== 1 || raw.scope !== "returned_confirmed_history" || !has(raw, required) || !persistenceIdentity(raw.identity)) return unavailablePersistenceCoverage("invalid_metadata");
  const identity = raw.identity;
  if (Object.entries(expected).some(([key, value]) => value !== undefined && identity[key as keyof PersistenceIdentity] !== value)) return unavailablePersistenceCoverage("identity_mismatch");
  if (!object(raw.requested_range) || !has(raw.requested_range, ["from_ts", "to_ts"]) || !integerOrNull(raw.requested_range.from_ts) || !integerOrNull(raw.requested_range.to_ts)) return unavailablePersistenceCoverage("invalid_metadata");
  if (raw.evaluated_range !== null && (!object(raw.evaluated_range) || !has(raw.evaluated_range, ["from_ts", "to_ts"]) || !count(raw.evaluated_range.from_ts) || !count(raw.evaluated_range.to_ts) || raw.evaluated_range.from_ts > raw.evaluated_range.to_ts)) return unavailablePersistenceCoverage("invalid_metadata");
  if (!oneOf(raw.status, ["verified", "partial", "unavailable", "conflict", "empty"]) || !oneOf(raw.coverage_state, ["complete", "incomplete", "unavailable", "conflict", "empty"]) || typeof raw.coverage_complete !== "boolean" || !nullableText(raw.reason) || !utcOrNull(raw.observed_at) || !(raw.historical_rows === null || count(raw.historical_rows)) || !(raw.excluded_live_rows === null || count(raw.excluded_live_rows)) || typeof raw.truncated !== "boolean") return unavailablePersistenceCoverage("invalid_metadata");
  if (raw.coverage_complete && (raw.status !== "verified" || raw.coverage_state !== "complete" || raw.truncated)) return unavailablePersistenceCoverage("invalid_metadata");
  if (raw.source_mix !== null) {
    const sourceMix = raw.source_mix;
    if (!object(sourceMix) || sourceMix.unit !== "returned_historical_row" || !allCounts(sourceMix, ["total", "ls", "kis", "legacy_unattributed", "unknown"])) return unavailablePersistenceCoverage("invalid_metadata");
    if (Number(sourceMix.total) !== Number(sourceMix.ls) + Number(sourceMix.kis) + Number(sourceMix.legacy_unattributed) + Number(sourceMix.unknown)) return unavailablePersistenceCoverage("invalid_metadata");
  }
  if (raw.missing_buckets !== null && (!Array.isArray(raw.missing_buckets) || raw.missing_buckets.length > 4096 || !raw.missing_buckets.every((item) => object(item) && hash(item.coordinate_id, "coord1:") && nonempty(item.bucket_id) && nonempty(item.reason)))) return unavailablePersistenceCoverage(raw.missing_buckets && Array.isArray(raw.missing_buckets) && raw.missing_buckets.length > 4096 ? "metadata_too_large" : "invalid_metadata");
  if (!object(raw.generation) || !has(raw.generation, ["snapshot_id", "calendar", "slot_contract"]) || ![raw.generation.snapshot_id, raw.generation.calendar, raw.generation.slot_contract].every(nullableText)) return unavailablePersistenceCoverage("invalid_metadata");
  if (!Array.isArray(raw.segments) || raw.segments.length > 256) return unavailablePersistenceCoverage(Array.isArray(raw.segments) && raw.segments.length > 256 ? "metadata_too_large" : "invalid_metadata");
  let proofCount = 0;
  for (const segment of raw.segments) {
    if (!object(segment) || !has(segment, ["identity", "from_ts", "to_ts", "ledger_epoch", "metadata_generation", "coordinate_snapshot_id", "rows_sha256", "proof_ids", "tx_ids"]) || !persistenceIdentity(segment.identity) || !count(segment.from_ts) || !count(segment.to_ts) || segment.from_ts > segment.to_ts || !nullableText(segment.ledger_epoch) || !(segment.metadata_generation === null || count(segment.metadata_generation)) || !nonempty(segment.coordinate_snapshot_id) || !hash(segment.rows_sha256) || !Array.isArray(segment.proof_ids) || !segment.proof_ids.every(nonempty) || !Array.isArray(segment.tx_ids) || !segment.tx_ids.every(nonempty)) return unavailablePersistenceCoverage("invalid_metadata");
    if (segment.proof_ids.length > 1024 || segment.tx_ids.length > 1024) return unavailablePersistenceCoverage("metadata_too_large");
    proofCount += segment.proof_ids.length + segment.tx_ids.length;
    if (proofCount > 1024) return unavailablePersistenceCoverage("metadata_too_large");
  }
  if (!(raw.rows_sha256 === null || hash(raw.rows_sha256))) return unavailablePersistenceCoverage("invalid_metadata");
  if (raw.coverage_complete && (
    raw.evaluated_range === null || raw.historical_rows === null || raw.excluded_live_rows === null ||
    raw.source_mix === null || raw.segments.length === 0 || !hash(raw.rows_sha256) || raw.reason !== null ||
    raw.segments.some(segment => segment.proof_ids.length === 0 || !hash(segment.coordinate_snapshot_id, "csnap1:"))
  )) return unavailablePersistenceCoverage("invalid_metadata");
  return raw as PersistenceCoverage;
}

export type ExpectedCoordinateRow = Obj & {
  row_id: string; coordinate_id: string; owner: "kr_incremental" | "us_incremental" | "us_period_incremental"; snapshot_campaign_id: string;
  identity: { asset: string; market: string; venue: string; symbol: string; timeframe: string; bucket_id: string; bucket_kind: string; listing_exchange: string | null; market_timezone: string };
  expected: boolean | null; expected_reason: string | null;
  reported: Obj; ledger: Obj;
  evidence: Obj & { coverage_state: string; coverage_complete: boolean; reason: string | null; validation: string; row_proof_ids: string[]; calendar_proof_ids: string[]; tx_ids: string[] };
  request_binding: { state: "bound" | "none" | "ambiguous" | "legacy_unbound"; request_ids: string[]; reason: string | null };
  retry: { supported: boolean; eligible: boolean; reason: string | null; native_owner: string; coordinate_revision: string | null; not_before: string | null };
};
export type ExpectedCoordinatePage = {
  schema_version: 1; population: "frozen_expected_coordinates"; owner: "kr_incremental" | "us_incremental" | "us_period_incremental";
  snapshot_campaign_id: string; manifest_sha256: string; snapshot_id: string;
  snapshot_semantics: "materialized_coordinate_read_set"; snapshot_started_at: string; observed_at: string;
  target: { target_date: string; market_timezone: string }; authority: "frozen_manifest_with_coordinate_evidence";
  evidence_level: "mixed_coordinate_evidence"; projection_age_ms: number; projection_stale: boolean;
  total: number; returned_count: number; next_cursor: string | null;
  counts: { certified: number; incomplete: number; unavailable: number; conflict: number };
  rows: ExpectedCoordinateRow[];
};

const expectedPageRequired = ["schema_version", "population", "owner", "snapshot_campaign_id", "manifest_sha256", "snapshot_id", "snapshot_semantics", "snapshot_started_at", "observed_at", "target", "authority", "evidence_level", "projection_age_ms", "projection_stale", "total", "returned_count", "next_cursor", "counts", "rows"];
const expectedRowRequired = ["row_id", "coordinate_id", "owner", "snapshot_campaign_id", "identity", "expected", "expected_reason", "reported", "ledger", "evidence", "request_binding", "retry"];
const evidenceRequired = ["coverage_state", "coverage_complete", "reason", "validation", "source_mix", "row_proof_ids", "calendar_proof_ids", "tx_ids", "tx_scope", "coordinate_snapshot_id", "observed_at"];

function expectedLedger(value: Obj): boolean {
  if (!has(value, ["state", "reason", "date_entries", "storage", "ledger_epoch", "metadata_generation", "projection_tx_id", "receipt_binding"])) return false;
  return (value.state === null || oneOf(value.state, ["complete", "no_trade", "partial", "retry", "terminal"]))
    && nullableText(value.reason)
    && Array.isArray(value.date_entries)
    && oneOf(value.storage, ["unavailable", "legacy_v1", "absent", "physical_v2"])
    && nullableText(value.ledger_epoch)
    && (value.metadata_generation === null || count(value.metadata_generation))
    && nullableText(value.projection_tx_id)
    && oneOf(value.receipt_binding, ["unavailable", "bound", "missing_or_stale"]);
}

function expectedSourceMix(value: unknown): boolean {
  if (value === null) return true;
  if (!object(value) || value.unit !== "canonical_bucket_row" || !allCounts(value, ["total", "ls", "kis", "legacy_unattributed", "unknown"])) return false;
  return Number(value.total) === Number(value.ls) + Number(value.kis) + Number(value.legacy_unattributed) + Number(value.unknown);
}

export function decodeExpectedCoordinatePage(raw: unknown, owner: ExpectedCoordinatePage["owner"]): ExpectedCoordinatePage {
  if (!object(raw) || !has(raw, expectedPageRequired) || raw.schema_version !== 1 || raw.population !== "frozen_expected_coordinates" || raw.owner !== owner || !nonempty(raw.snapshot_campaign_id) || raw.snapshot_semantics !== "materialized_coordinate_read_set" || raw.authority !== "frozen_manifest_with_coordinate_evidence" || raw.evidence_level !== "mixed_coordinate_evidence" || !hash(raw.manifest_sha256) || !nonempty(raw.snapshot_id) || !utcOrNull(raw.snapshot_started_at) || !utcOrNull(raw.observed_at) || !count(raw.projection_age_ms) || typeof raw.projection_stale !== "boolean" || !count(raw.total) || !count(raw.returned_count) || raw.returned_count > raw.total || !nullableText(raw.next_cursor) || !object(raw.target) || !nonempty(raw.target.target_date) || !nonempty(raw.target.market_timezone) || !object(raw.counts) || !allCounts(raw.counts, ["certified", "incomplete", "unavailable", "conflict"]) || Object.values(raw.counts).reduce<number>((sum, value) => sum + Number(value), 0) !== raw.total || !Array.isArray(raw.rows) || raw.rows.length !== raw.returned_count || raw.rows.length > 200) throw new Error("protocol_error");
  for (const row of raw.rows) {
    if (!object(row) || !has(row, expectedRowRequired) || !hash(row.row_id, "row1:") || !hash(row.coordinate_id, "coord1:") || row.owner !== owner || !nonempty(row.snapshot_campaign_id) || row.snapshot_campaign_id !== raw.snapshot_campaign_id || !object(row.identity) || !allNonempty(row.identity, ["asset", "market", "venue", "symbol", "timeframe", "bucket_id", "bucket_kind", "market_timezone"]) || !oneOf(row.identity.bucket_kind, ["trading_date_scope", "calendar_period"]) || !(row.identity.listing_exchange === null || nonempty(row.identity.listing_exchange)) || !(row.expected === null || typeof row.expected === "boolean") || !nullableText(row.expected_reason) || !object(row.reported) || !object(row.ledger) || !expectedLedger(row.ledger) || !object(row.evidence) || !has(row.evidence, evidenceRequired) || !object(row.request_binding) || !object(row.retry)) throw new Error("protocol_error");
    const evidence = row.evidence;
    const evidenceLists = [evidence.row_proof_ids, evidence.calendar_proof_ids, evidence.tx_ids];
    if (!oneOf(evidence.coverage_state, ["complete_ls", "complete_kis", "complete_mixed", "no_trade_proved", "not_expected", "incomplete", "unavailable", "conflict"]) || typeof evidence.coverage_complete !== "boolean" || !nullableText(evidence.reason) || !oneOf(evidence.validation, ["verified", "not_performed", "failed", "unavailable"]) || !expectedSourceMix(evidence.source_mix) || !(evidence.tx_scope === null || evidence.tx_scope === "canonical_file_image") || !evidenceLists.every(list => Array.isArray(list) && list.length <= 1024 && list.every(nonempty)) || !(evidence.coordinate_snapshot_id === null || hash(evidence.coordinate_snapshot_id, "csnap1:")) || !utcOrNull(evidence.observed_at)) throw new Error("protocol_error");
    if (evidence.coverage_complete && (!oneOf(evidence.coverage_state, ["complete_ls", "complete_kis", "complete_mixed", "no_trade_proved", "not_expected"]) || evidence.validation !== "verified" || !hash(evidence.coordinate_snapshot_id, "csnap1:") || evidence.reason !== null)) throw new Error("protocol_error");
    if (evidence.coverage_complete && oneOf(evidence.coverage_state, ["complete_ls", "complete_kis", "complete_mixed"]) && (evidence.row_proof_ids as unknown[]).length === 0) throw new Error("protocol_error");
    if (!oneOf(row.request_binding.state, ["bound", "none", "ambiguous", "legacy_unbound"]) || !Array.isArray(row.request_binding.request_ids) || row.request_binding.request_ids.length > 256 || !row.request_binding.request_ids.every(nonempty) || !nullableText(row.request_binding.reason) || typeof row.retry.supported !== "boolean" || typeof row.retry.eligible !== "boolean" || !nullableText(row.retry.reason) || !nonempty(row.retry.native_owner) || !(row.retry.coordinate_revision === null || hash(row.retry.coordinate_revision, "rev1:")) || !utcOrNull(row.retry.not_before)) throw new Error("protocol_error");
  }
  return raw as unknown as ExpectedCoordinatePage;
}

export function expectedSnapshotUntrusted(page: ExpectedCoordinatePage | null, readFailed: boolean, nowMs: number): boolean {
  if (!page || readFailed || page.projection_stale) return true;
  const observedAt = Date.parse(page.observed_at);
  return !Number.isFinite(observedAt) || page.projection_age_ms + Math.max(0, nowMs - observedAt) > 15_000;
}

export function retryPollDelayMs(consecutiveFailures: number): number {
  return Math.min(15_000, 2_000 * 2 ** Math.min(3, Math.max(0, consecutiveFailures)));
}

export function expectedRequestIsCurrent(sequence: number, currentSequence: number, aborted = false): boolean {
  return !aborted && sequence === currentSequence;
}

export async function getExpectedCoordinates(owner: ExpectedCoordinatePage["owner"], filters: Record<string, string> = {}, cursor?: string, signal?: AbortSignal): Promise<ExpectedCoordinatePage> {
  const query = new URLSearchParams({ owner, ...filters, limit: filters.limit ?? "100" });
  if (cursor) query.set("cursor", cursor);
  return decodeExpectedCoordinatePage(await apiGet<unknown>(`/api/candles/ingestion/expected-coordinates?${query}`, { signal }), owner);
}

export type CoordinateRetry = {
  schema_version: 1; operator_request_id: string; retry_id: string;
  owner: "kr_incremental" | "us_incremental" | "us_period_incremental"; coordinate_id: string; coordinate_revision: string;
  state: "queued" | "queued_for_next_window" | "waiting" | "running" | "settled" | "rejected" | "superseded" | "expired" | "outcome_unknown";
  reason: string | null; not_before: string | null; attempts: { ls: number; kis: number };
  attempts_scope: "current_persisted_retry_cycle";
  request_binding: ExpectedCoordinateRow["request_binding"];
  deduplicated: boolean;
};

export function decodeCoordinateRetry(raw: unknown): CoordinateRetry {
  if (!object(raw) || raw.schema_version !== 1 || !nonempty(raw.operator_request_id) || !nonempty(raw.retry_id) || !oneOf(raw.owner, ["kr_incremental", "us_incremental", "us_period_incremental"]) || !hash(raw.coordinate_id, "coord1:") || !hash(raw.coordinate_revision, "rev1:") || !oneOf(raw.state, ["queued", "queued_for_next_window", "waiting", "running", "settled", "rejected", "superseded", "expired", "outcome_unknown"]) || !nullableText(raw.reason) || !utcOrNull(raw.not_before) || !object(raw.attempts) || !count(raw.attempts.ls) || !count(raw.attempts.kis) || raw.attempts_scope !== "current_persisted_retry_cycle" || !object(raw.request_binding) || !oneOf(raw.request_binding.state, ["bound", "none", "ambiguous", "legacy_unbound"]) || !Array.isArray(raw.request_binding.request_ids) || !raw.request_binding.request_ids.every(nonempty) || !nullableText(raw.request_binding.reason) || typeof raw.deduplicated !== "boolean") throw new Error("protocol_error");
  return raw as unknown as CoordinateRetry;
}

export type CoordinateRetryRequest = {
  schema_version: 1; owner: ExpectedCoordinatePage["owner"]; origin_campaign_id: string;
  coordinate_id: string; coordinate_revision: string; snapshot_id: string;
  idempotency_key: string; challenge_id: string;
};

function operatorOptions(token: string, signal?: AbortSignal): ApiRequestOptions {
  return { headers: { Authorization: `Bearer ${token}` }, signal };
}

export async function requestCoordinateRetry(token: string, body: CoordinateRetryRequest, signal?: AbortSignal): Promise<CoordinateRetry> {
  return decodeCoordinateRetry(await apiPost<unknown>("/api/system/ops/candle-ingestion/coordinate-retries", body, operatorOptions(token, signal)));
}

export async function getCoordinateRetry(token: string, retryID: string, signal?: AbortSignal): Promise<CoordinateRetry> {
  return decodeCoordinateRetry(await apiGet<unknown>(`/api/system/ops/candle-ingestion/coordinate-retries/${encodeURIComponent(retryID)}`, operatorOptions(token, signal)));
}

export async function coordinateRetryRef(row: ExpectedCoordinateRow): Promise<string> {
  const revision = row.retry.coordinate_revision;
  if (!revision) throw new Error("protocol_error");
  const tuple = JSON.stringify(["n7-coordinate-retry.v1", "coordinate_retry", row.owner,
    row.snapshot_campaign_id, row.coordinate_id, revision]);
  const bytes = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(tuple)));
  return `retry1:${Array.from(bytes, value => value.toString(16).padStart(2, "0")).join("")}`;
}
