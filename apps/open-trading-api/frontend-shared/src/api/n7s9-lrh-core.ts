/**
 * Shared LRH observation boundary (persistence coverage metadata).
 *
 * The decoder is deliberately fail-open: malformed/future metadata is
 * downgraded locally instead of invalidating a valid chart response.
 */
import {
  type JsonRecord,
  hasKeys,
  isIsoWithZone,
  isNonEmptyString,
  isNullableString,
  isOneOf,
  isPlainObject,
  isSafeNonNegInt,
  isSha256Hex,
} from "../utils/runtime-guards";

export type PersistenceIdentity = {
  asset: string;
  market: string;
  venue: string;
  symbol: string;
  timeframe: string;
  market_timezone: string;
};

export type PersistenceCoverage = JsonRecord & {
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
  source_mix: {
    unit: "returned_historical_row";
    total: number;
    ls: number;
    kis: number;
    legacy_unattributed: number;
    unknown: number;
  } | null;
  missing_buckets: { coordinate_id: string; bucket_id: string; reason: string }[] | null;
  generation: { snapshot_id: string | null; calendar: string | null; slot_contract: string | null };
  segments: Array<{
    identity: PersistenceIdentity;
    from_ts: number;
    to_ts: number;
    ledger_epoch: string | null;
    metadata_generation: number | null;
    coordinate_snapshot_id: string;
    rows_sha256: string;
    proof_ids: string[];
    tx_ids: string[];
  }>;
  rows_sha256: string | null;
  truncated: boolean;
};

export function unavailablePersistenceCoverage(
  reason: string,
  truncated = reason === "metadata_too_large",
): PersistenceCoverage {
  return {
    schema_version: 1,
    scope: "returned_confirmed_history",
    identity: { asset: "", market: "", venue: "", symbol: "", timeframe: "", market_timezone: "" },
    requested_range: { from_ts: null, to_ts: null },
    evaluated_range: null,
    status: "unavailable",
    coverage_state: "unavailable",
    coverage_complete: false,
    reason,
    observed_at: null,
    historical_rows: null,
    excluded_live_rows: null,
    source_mix: null,
    missing_buckets: null,
    generation: { snapshot_id: null, calendar: null, slot_contract: null },
    segments: [],
    rows_sha256: null,
    truncated,
  };
}

const nullableCount = (value: unknown): value is number | null =>
  value === null || isSafeNonNegInt(value);
const nullableIsoOrNull = (value: unknown): value is string | null =>
  value === null || isIsoWithZone(value);
const allCounts = (value: JsonRecord, keys: readonly string[]) =>
  keys.every((key) => isSafeNonNegInt(value[key]));
const allNonempty = (value: JsonRecord, keys: readonly string[]) =>
  keys.every((key) => isNonEmptyString(value[key]));

function persistenceIdentity(value: unknown): value is PersistenceIdentity {
  return isPlainObject(value)
    && ["asset", "market", "venue", "symbol", "timeframe", "market_timezone"]
      .every((key) => isNonEmptyString(value[key]) && String(value[key]).length <= 128);
}

export function decodePersistenceCoverage(
  raw: unknown,
  expected: Partial<PersistenceIdentity> = {},
): PersistenceCoverage {
  if (raw === undefined) return unavailablePersistenceCoverage("old_server_or_not_supported");
  if (raw === null || !isPlainObject(raw)) return unavailablePersistenceCoverage("invalid_metadata");
  let encodedBytes = 0;
  try {
    encodedBytes = new TextEncoder().encode(JSON.stringify(raw)).byteLength;
  } catch {
    return unavailablePersistenceCoverage("invalid_metadata");
  }
  if (encodedBytes > 1 << 20) return unavailablePersistenceCoverage("metadata_too_large");
  if (typeof raw.schema_version === "number" && raw.schema_version > 1) {
    return unavailablePersistenceCoverage("unsupported_version");
  }
  const required = [
    "schema_version", "scope", "identity", "requested_range", "evaluated_range",
    "status", "coverage_state", "coverage_complete", "reason", "observed_at",
    "historical_rows", "excluded_live_rows", "source_mix", "missing_buckets",
    "generation", "segments", "rows_sha256", "truncated",
  ];
  if (
    raw.schema_version !== 1
    || raw.scope !== "returned_confirmed_history"
    || !hasKeys(raw, required)
    || !persistenceIdentity(raw.identity)
  ) return unavailablePersistenceCoverage("invalid_metadata");
  const identity = raw.identity;
  if (Object.entries(expected).some(([key, value]) => value !== undefined && identity[key as keyof PersistenceIdentity] !== value)) {
    return unavailablePersistenceCoverage("identity_mismatch");
  }
  if (
    !isPlainObject(raw.requested_range)
    || !hasKeys(raw.requested_range, ["from_ts", "to_ts"])
    || !nullableCount(raw.requested_range.from_ts)
    || !nullableCount(raw.requested_range.to_ts)
  ) return unavailablePersistenceCoverage("invalid_metadata");
  if (
    raw.evaluated_range !== null
    && (
      !isPlainObject(raw.evaluated_range)
      || !hasKeys(raw.evaluated_range, ["from_ts", "to_ts"])
      || !isSafeNonNegInt(raw.evaluated_range.from_ts)
      || !isSafeNonNegInt(raw.evaluated_range.to_ts)
      || raw.evaluated_range.from_ts > raw.evaluated_range.to_ts
    )
  ) return unavailablePersistenceCoverage("invalid_metadata");
  if (
    !isOneOf(raw.status, ["verified", "partial", "unavailable", "conflict", "empty"] as const)
    || !isOneOf(raw.coverage_state, ["complete", "incomplete", "unavailable", "conflict", "empty"] as const)
    || typeof raw.coverage_complete !== "boolean"
    || !isNullableString(raw.reason)
    || !nullableIsoOrNull(raw.observed_at)
    || !nullableCount(raw.historical_rows)
    || !nullableCount(raw.excluded_live_rows)
    || typeof raw.truncated !== "boolean"
  ) return unavailablePersistenceCoverage("invalid_metadata");
  if (raw.coverage_complete && (raw.status !== "verified" || raw.coverage_state !== "complete" || raw.truncated)) {
    return unavailablePersistenceCoverage("invalid_metadata");
  }
  if (raw.source_mix !== null) {
    const sourceMix = raw.source_mix;
    if (
      !isPlainObject(sourceMix)
      || sourceMix.unit !== "returned_historical_row"
      || !allCounts(sourceMix, ["total", "ls", "kis", "legacy_unattributed", "unknown"])
    ) return unavailablePersistenceCoverage("invalid_metadata");
    if (
      Number(sourceMix.total)
      !== Number(sourceMix.ls) + Number(sourceMix.kis) + Number(sourceMix.legacy_unattributed) + Number(sourceMix.unknown)
    ) return unavailablePersistenceCoverage("invalid_metadata");
  }
  if (
    raw.missing_buckets !== null
    && (
      !Array.isArray(raw.missing_buckets)
      || raw.missing_buckets.length > 4096
      || !raw.missing_buckets.every((item) =>
        isPlainObject(item)
        && isSha256Hex(item.coordinate_id, "coord1:")
        && isNonEmptyString(item.bucket_id)
        && isNonEmptyString(item.reason))
    )
  ) {
    return unavailablePersistenceCoverage(
      raw.missing_buckets && Array.isArray(raw.missing_buckets) && raw.missing_buckets.length > 4096
        ? "metadata_too_large"
        : "invalid_metadata",
    );
  }
  if (
    !isPlainObject(raw.generation)
    || !hasKeys(raw.generation, ["snapshot_id", "calendar", "slot_contract"])
    || ![raw.generation.snapshot_id, raw.generation.calendar, raw.generation.slot_contract].every(isNullableString)
  ) return unavailablePersistenceCoverage("invalid_metadata");
  if (!Array.isArray(raw.segments) || raw.segments.length > 256) {
    return unavailablePersistenceCoverage(
      Array.isArray(raw.segments) && raw.segments.length > 256 ? "metadata_too_large" : "invalid_metadata",
    );
  }
  let proofCount = 0;
  for (const segment of raw.segments) {
    if (
      !isPlainObject(segment)
      || !hasKeys(segment, [
        "identity", "from_ts", "to_ts", "ledger_epoch", "metadata_generation",
        "coordinate_snapshot_id", "rows_sha256", "proof_ids", "tx_ids",
      ])
      || !persistenceIdentity(segment.identity)
      || !isSafeNonNegInt(segment.from_ts)
      || !isSafeNonNegInt(segment.to_ts)
      || segment.from_ts > segment.to_ts
      || !isNullableString(segment.ledger_epoch)
      || !nullableCount(segment.metadata_generation)
      || !isNonEmptyString(segment.coordinate_snapshot_id)
      || !isSha256Hex(segment.rows_sha256)
      || !Array.isArray(segment.proof_ids)
      || !segment.proof_ids.every(isNonEmptyString)
      || !Array.isArray(segment.tx_ids)
      || !segment.tx_ids.every(isNonEmptyString)
    ) return unavailablePersistenceCoverage("invalid_metadata");
    if (segment.proof_ids.length > 1024 || segment.tx_ids.length > 1024) {
      return unavailablePersistenceCoverage("metadata_too_large");
    }
    proofCount += segment.proof_ids.length + segment.tx_ids.length;
    if (proofCount > 1024) return unavailablePersistenceCoverage("metadata_too_large");
  }
  if (!(raw.rows_sha256 === null || isSha256Hex(raw.rows_sha256))) {
    return unavailablePersistenceCoverage("invalid_metadata");
  }
  if (raw.coverage_complete && (
    raw.evaluated_range === null
    || raw.historical_rows === null
    || raw.excluded_live_rows === null
    || raw.source_mix === null
    || raw.segments.length === 0
    || !isSha256Hex(raw.rows_sha256)
    || raw.reason !== null
    || raw.segments.some((segment) =>
      segment.proof_ids.length === 0 || !isSha256Hex(segment.coordinate_snapshot_id, "csnap1:"))
  )) return unavailablePersistenceCoverage("invalid_metadata");
  return raw as PersistenceCoverage;
}

export type ExpectedCoordinateRow = JsonRecord & {
  row_id: string;
  coordinate_id: string;
  owner: "kr_incremental" | "us_incremental" | "us_period_incremental";
  snapshot_campaign_id: string;
  identity: {
    asset: string;
    market: string;
    venue: string;
    symbol: string;
    timeframe: string;
    bucket_id: string;
    bucket_kind: string;
    listing_exchange: string | null;
    market_timezone: string;
  };
  expected: boolean | null;
  expected_reason: string | null;
  reported: JsonRecord;
  ledger: JsonRecord;
  evidence: JsonRecord & {
    coverage_state: string;
    coverage_complete: boolean;
    reason: string | null;
    validation: string;
    row_proof_ids: string[];
    calendar_proof_ids: string[];
    tx_ids: string[];
  };
  request_binding: {
    state: "bound" | "none" | "ambiguous" | "legacy_unbound";
    request_ids: string[];
    reason: string | null;
  };
  retry: {
    supported: boolean;
    eligible: boolean;
    reason: string | null;
    native_owner: string;
    coordinate_revision: string | null;
    not_before: string | null;
  };
};

export type ExpectedCoordinatePage = {
  schema_version: 1;
  population: "frozen_expected_coordinates";
  owner: "kr_incremental" | "us_incremental" | "us_period_incremental";
  snapshot_campaign_id: string;
  manifest_sha256: string | null;
  snapshot_id: string;
  snapshot_semantics: "materialized_coordinate_read_set";
  snapshot_started_at: string;
  observed_at: string;
  target: { target_date: string; market_timezone: string };
  authority: "frozen_manifest_with_coordinate_evidence" | "campaign_scope_blocked";
  coverage_state?: "blocked";
  reason?: string | null;
  stopped_reason?: string | null;
  blocker_count?: number;
  scope_blocks?: Array<{ scope: string; reason: string }>;
  evidence_level: "mixed_coordinate_evidence";
  projection_age_ms: number;
  projection_stale: boolean;
  total: number;
  returned_count: number;
  next_cursor: string | null;
  counts: { certified: number; incomplete: number; unavailable: number; conflict: number };
  rows: ExpectedCoordinateRow[];
};

const expectedPageRequired = [
  "schema_version", "population", "owner", "snapshot_campaign_id", "manifest_sha256",
  "snapshot_id", "snapshot_semantics", "snapshot_started_at", "observed_at", "target",
  "authority", "evidence_level", "projection_age_ms", "projection_stale", "total",
  "returned_count", "next_cursor", "counts", "rows",
];
const expectedRowRequired = [
  "row_id", "coordinate_id", "owner", "snapshot_campaign_id", "identity", "expected",
  "expected_reason", "reported", "ledger", "evidence", "request_binding", "retry",
];
const evidenceRequired = [
  "coverage_state", "coverage_complete", "reason", "validation", "source_mix",
  "row_proof_ids", "calendar_proof_ids", "tx_ids", "tx_scope",
  "coordinate_snapshot_id", "observed_at",
];

function expectedLedger(value: JsonRecord): boolean {
  if (!hasKeys(value, [
    "state", "reason", "date_entries", "storage", "ledger_epoch",
    "metadata_generation", "projection_tx_id", "receipt_binding",
  ])) return false;
  return (value.state === null || isOneOf(value.state, ["complete", "no_trade", "partial", "retry", "terminal"] as const))
    && isNullableString(value.reason)
    && Array.isArray(value.date_entries)
    && isOneOf(value.storage, ["unavailable", "legacy_v1", "absent", "physical_v2"] as const)
    && isNullableString(value.ledger_epoch)
    && (value.metadata_generation === null || isSafeNonNegInt(value.metadata_generation))
    && isNullableString(value.projection_tx_id)
    && isOneOf(value.receipt_binding, ["unavailable", "bound", "missing_or_stale"] as const);
}

function expectedSourceMix(value: unknown): boolean {
  if (value === null) return true;
  if (
    !isPlainObject(value)
    || value.unit !== "canonical_bucket_row"
    || !allCounts(value, ["total", "ls", "kis", "legacy_unattributed", "unknown"])
  ) return false;
  return Number(value.total)
    === Number(value.ls) + Number(value.kis) + Number(value.legacy_unattributed) + Number(value.unknown);
}

export function decodeExpectedCoordinatePage(
  raw: unknown,
  owner: ExpectedCoordinatePage["owner"],
): ExpectedCoordinatePage {
  if (
    !isPlainObject(raw)
    || !hasKeys(raw, expectedPageRequired)
    || raw.schema_version !== 1
    || raw.population !== "frozen_expected_coordinates"
    || raw.owner !== owner
    || !isNonEmptyString(raw.snapshot_campaign_id)
    || raw.snapshot_semantics !== "materialized_coordinate_read_set"
    || raw.evidence_level !== "mixed_coordinate_evidence"
    || !isNonEmptyString(raw.snapshot_id)
    || !nullableIsoOrNull(raw.snapshot_started_at)
    || !nullableIsoOrNull(raw.observed_at)
    || !isSafeNonNegInt(raw.projection_age_ms)
    || typeof raw.projection_stale !== "boolean"
    || !isSafeNonNegInt(raw.total)
    || !isSafeNonNegInt(raw.returned_count)
    || raw.returned_count > raw.total
    || !isNullableString(raw.next_cursor)
    || !isPlainObject(raw.target)
    || !isNonEmptyString(raw.target.target_date)
    || !isNonEmptyString(raw.target.market_timezone)
    || !isPlainObject(raw.counts)
    || !allCounts(raw.counts, ["certified", "incomplete", "unavailable", "conflict"])
    || Object.values(raw.counts).reduce<number>((sum, value) => sum + Number(value), 0) !== raw.total
    || !Array.isArray(raw.rows)
    || raw.rows.length !== raw.returned_count
    || raw.rows.length > 200
  ) throw new Error("protocol_error");
  const blockedFields = ["coverage_state", "reason", "stopped_reason", "blocker_count", "scope_blocks"];
  if (raw.authority === "frozen_manifest_with_coordinate_evidence") {
    if (!isSha256Hex(raw.manifest_sha256) || blockedFields.some((key) => key in raw)) {
      throw new Error("protocol_error");
    }
  } else if (raw.authority === "campaign_scope_blocked") {
    if (
      raw.manifest_sha256 !== null
      || raw.coverage_state !== "blocked"
      || raw.reason !== "campaign_scope_blocked"
      || !isNullableString(raw.stopped_reason)
      || raw.total !== 0
      || raw.returned_count !== 0
      || raw.next_cursor !== null
      || raw.rows.length !== 0
      || !isSafeNonNegInt(raw.blocker_count)
      || raw.blocker_count < 1
      || !Array.isArray(raw.scope_blocks)
      || raw.scope_blocks.length !== raw.blocker_count
      || !raw.scope_blocks.every((item) =>
        isPlainObject(item) && isNonEmptyString(item.scope) && isNonEmptyString(item.reason))
    ) throw new Error("protocol_error");
  } else throw new Error("protocol_error");
  for (const row of raw.rows) {
    if (
      !isPlainObject(row)
      || !hasKeys(row, expectedRowRequired)
      || !isSha256Hex(row.row_id, "row1:")
      || !isSha256Hex(row.coordinate_id, "coord1:")
      || row.owner !== owner
      || !isNonEmptyString(row.snapshot_campaign_id)
      || row.snapshot_campaign_id !== raw.snapshot_campaign_id
      || !isPlainObject(row.identity)
      || !allNonempty(row.identity, ["asset", "market", "venue", "symbol", "timeframe", "bucket_id", "bucket_kind", "market_timezone"])
      || !isOneOf(row.identity.bucket_kind, ["trading_date_scope", "calendar_period"] as const)
      || !(row.identity.listing_exchange === null || isNonEmptyString(row.identity.listing_exchange))
      || !(row.expected === null || typeof row.expected === "boolean")
      || !isNullableString(row.expected_reason)
      || !isPlainObject(row.reported)
      || !isPlainObject(row.ledger)
      || !expectedLedger(row.ledger)
      || !isPlainObject(row.evidence)
      || !hasKeys(row.evidence, evidenceRequired)
      || !isPlainObject(row.request_binding)
      || !isPlainObject(row.retry)
    ) throw new Error("protocol_error");
    const evidence = row.evidence;
    const evidenceLists = [evidence.row_proof_ids, evidence.calendar_proof_ids, evidence.tx_ids];
    if (
      !isOneOf(evidence.coverage_state, [
        "complete_ls", "complete_kis", "complete_mixed", "no_trade_proved",
        "not_expected", "incomplete", "unavailable", "conflict",
      ] as const)
      || typeof evidence.coverage_complete !== "boolean"
      || !isNullableString(evidence.reason)
      || !isOneOf(evidence.validation, ["verified", "not_performed", "failed", "unavailable"] as const)
      || !expectedSourceMix(evidence.source_mix)
      || !(evidence.tx_scope === null || evidence.tx_scope === "canonical_file_image")
      || !evidenceLists.every((list) =>
        Array.isArray(list) && list.length <= 1024 && list.every(isNonEmptyString))
      || !(evidence.coordinate_snapshot_id === null || isSha256Hex(evidence.coordinate_snapshot_id, "csnap1:"))
      || !nullableIsoOrNull(evidence.observed_at)
    ) throw new Error("protocol_error");
    if (
      evidence.coverage_complete
      && (
        !isOneOf(evidence.coverage_state, [
          "complete_ls", "complete_kis", "complete_mixed", "no_trade_proved", "not_expected",
        ] as const)
        || evidence.validation !== "verified"
        || !isSha256Hex(evidence.coordinate_snapshot_id, "csnap1:")
        || evidence.reason !== null
      )
    ) throw new Error("protocol_error");
    if (
      evidence.coverage_complete
      && isOneOf(evidence.coverage_state, ["complete_ls", "complete_kis", "complete_mixed"] as const)
      && (evidence.row_proof_ids as unknown[]).length === 0
    ) throw new Error("protocol_error");
    if (
      !isOneOf(row.request_binding.state, ["bound", "none", "ambiguous", "legacy_unbound"] as const)
      || !Array.isArray(row.request_binding.request_ids)
      || row.request_binding.request_ids.length > 256
      || !row.request_binding.request_ids.every(isNonEmptyString)
      || !isNullableString(row.request_binding.reason)
      || typeof row.retry.supported !== "boolean"
      || typeof row.retry.eligible !== "boolean"
      || !isNullableString(row.retry.reason)
      || !isNonEmptyString(row.retry.native_owner)
      || !(row.retry.coordinate_revision === null || isSha256Hex(row.retry.coordinate_revision, "rev1:"))
      || !nullableIsoOrNull(row.retry.not_before)
    ) throw new Error("protocol_error");
  }
  return raw as unknown as ExpectedCoordinatePage;
}

export function expectedSnapshotUntrusted(
  page: ExpectedCoordinatePage | null,
  readFailed: boolean,
  nowMs: number,
): boolean {
  if (!page || readFailed || page.projection_stale) return true;
  const observedAt = Date.parse(page.observed_at);
  return !Number.isFinite(observedAt) || page.projection_age_ms + Math.max(0, nowMs - observedAt) > 15_000;
}

/** 서버 관측 시각과 벽시계 차이를 겹쳐 세지 않도록 수신 후 경과만 더한다. */
export function expectedSnapshotExpired(
  page: ExpectedCoordinatePage,
  receivedAtPerfMs: number,
  nowPerfMs: number,
): boolean {
  return page.projection_stale
    || page.projection_age_ms + Math.max(0, nowPerfMs - receivedAtPerfMs) > 15_000;
}

export function retryPollDelayMs(consecutiveFailures: number): number {
  return Math.min(15_000, 2_000 * 2 ** Math.min(3, Math.max(0, consecutiveFailures)));
}

export function expectedRequestIsCurrent(
  sequence: number,
  currentSequence: number,
  aborted = false,
): boolean {
  return !aborted && sequence === currentSequence;
}

export type CoordinateRetry = {
  schema_version: 1;
  operator_request_id: string;
  retry_id: string;
  owner: "kr_incremental" | "us_incremental" | "us_period_incremental";
  coordinate_id: string;
  coordinate_revision: string;
  state: "queued" | "queued_for_next_window" | "waiting" | "running" | "settled"
    | "rejected" | "superseded" | "expired" | "outcome_unknown";
  reason: string | null;
  not_before: string | null;
  attempts: { ls: number; kis: number };
  attempts_scope: "current_persisted_retry_cycle";
  request_binding: ExpectedCoordinateRow["request_binding"];
  deduplicated: boolean;
};

export function decodeCoordinateRetry(raw: unknown): CoordinateRetry {
  if (
    !isPlainObject(raw)
    || raw.schema_version !== 1
    || !isNonEmptyString(raw.operator_request_id)
    || !isNonEmptyString(raw.retry_id)
    || !isOneOf(raw.owner, ["kr_incremental", "us_incremental", "us_period_incremental"] as const)
    || !isSha256Hex(raw.coordinate_id, "coord1:")
    || !isSha256Hex(raw.coordinate_revision, "rev1:")
    || !isOneOf(raw.state, [
      "queued", "queued_for_next_window", "waiting", "running", "settled",
      "rejected", "superseded", "expired", "outcome_unknown",
    ] as const)
    || !isNullableString(raw.reason)
    || !nullableIsoOrNull(raw.not_before)
    || !isPlainObject(raw.attempts)
    || !isSafeNonNegInt(raw.attempts.ls)
    || !isSafeNonNegInt(raw.attempts.kis)
    || raw.attempts_scope !== "current_persisted_retry_cycle"
    || !isPlainObject(raw.request_binding)
    || !isOneOf(raw.request_binding.state, ["bound", "none", "ambiguous", "legacy_unbound"] as const)
    || !Array.isArray(raw.request_binding.request_ids)
    || !raw.request_binding.request_ids.every(isNonEmptyString)
    || !isNullableString(raw.request_binding.reason)
    || typeof raw.deduplicated !== "boolean"
  ) throw new Error("protocol_error");
  return raw as unknown as CoordinateRetry;
}

export type CoordinateRetryRequest = {
  schema_version: 1;
  owner: ExpectedCoordinatePage["owner"];
  origin_campaign_id: string;
  coordinate_id: string;
  coordinate_revision: string;
  snapshot_id: string;
  idempotency_key: string;
  challenge_id: string;
};
