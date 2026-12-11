import assert from "node:assert/strict";
import test from "node:test";
import { execFileSync } from "node:child_process";
import { readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import {
  decodeCoordinateRetry,
  decodeExpectedCoordinatePage,
  expectedSnapshotUntrusted,
  expectedRequestIsCurrent,
  retryPollDelayMs,
} from "./n7s9-lrh";

const hash = "a".repeat(64);

test("N7S9 L accepts an empty immutable expected-coordinate page", () => {
  const page = decodeExpectedCoordinatePage({
    schema_version: 1, population: "frozen_expected_coordinates", owner: "kr_incremental",
    snapshot_campaign_id: "campaign", manifest_sha256: hash, snapshot_id: "snapshot",
    snapshot_semantics: "materialized_coordinate_read_set",
    snapshot_started_at: "2026-09-20T00:00:00Z", observed_at: "2026-09-20T00:00:01Z",
    target: { target_date: "2026-09-19", market_timezone: "Asia/Seoul" },
    authority: "frozen_manifest_with_coordinate_evidence", evidence_level: "mixed_coordinate_evidence",
    projection_age_ms: 1, projection_stale: false, total: 0, returned_count: 0,
    next_cursor: null, counts: { certified: 0, incomplete: 0, unavailable: 0, conflict: 0 }, rows: [],
  }, "kr_incremental");
  assert.equal(page.total, 0);
  assert.equal(page.snapshot_id, "snapshot");
});

function expectedCoordinateFixture() {
  return {
    schema_version: 1, population: "frozen_expected_coordinates", owner: "kr_incremental",
    snapshot_campaign_id: "campaign", manifest_sha256: hash, snapshot_id: "snapshot",
    snapshot_semantics: "materialized_coordinate_read_set",
    snapshot_started_at: "2026-09-20T00:00:00Z", observed_at: "2026-09-20T00:00:01Z",
    target: { target_date: "2026-09-19", market_timezone: "Asia/Seoul" },
    authority: "frozen_manifest_with_coordinate_evidence", evidence_level: "mixed_coordinate_evidence",
    projection_age_ms: 1, projection_stale: false, total: 1, returned_count: 1,
    next_cursor: null, counts: { certified: 1, incomplete: 0, unavailable: 0, conflict: 0 },
    rows: [{
      row_id: `row1:${hash}`, coordinate_id: `coord1:${hash}`, owner: "kr_incremental", snapshot_campaign_id: "campaign",
      identity: { asset: "equity_kr", market: "kr", venue: "krx", symbol: "005930", timeframe: "D", bucket_id: "2026-09-19", bucket_kind: "calendar_period", listing_exchange: null, market_timezone: "Asia/Seoul" },
      expected: true, expected_reason: "frozen_manifest", reported: {},
      ledger: { state: "complete", reason: null, date_entries: [], storage: "physical_v2", ledger_epoch: null, metadata_generation: 1, projection_tx_id: null, receipt_binding: "bound" },
      evidence: { coverage_state: "complete_ls", coverage_complete: true, reason: null, validation: "verified", source_mix: { unit: "canonical_bucket_row", total: 1, ls: 1, kis: 0, legacy_unattributed: 0, unknown: 0 }, row_proof_ids: ["proof"], calendar_proof_ids: [], tx_ids: [], tx_scope: "canonical_file_image", coordinate_snapshot_id: `csnap1:${hash}`, observed_at: "2026-09-20T00:00:01Z" },
      request_binding: { state: "none", request_ids: [], reason: null },
      retry: { supported: true, eligible: true, reason: null, native_owner: "kr_incremental", coordinate_revision: `rev1:${hash}`, not_before: null },
    }],
  };
}

test("N7S9 L rejects every certified-field omission and invalid ledger enum", () => {
  const valid = expectedCoordinateFixture();
  assert.equal(decodeExpectedCoordinatePage(valid, "kr_incremental").counts.certified, 1);
  const mutations: Array<[string, (value: ReturnType<typeof expectedCoordinateFixture>) => void]> = [
    ["page campaign", value => { delete (value as Partial<typeof value>).snapshot_campaign_id; }],
    ["row campaign", value => { delete (value.rows[0] as Partial<(typeof value.rows)[0]>).snapshot_campaign_id; }],
    ["expected", value => { delete (value.rows[0] as Partial<(typeof value.rows)[0]>).expected; }],
    ["source_mix", value => { delete (value.rows[0].evidence as Partial<typeof value.rows[0]["evidence"]>).source_mix; }],
    ["tx_scope", value => { delete (value.rows[0].evidence as Partial<typeof value.rows[0]["evidence"]>).tx_scope; }],
    ["ledger enum", value => { value.rows[0].ledger.receipt_binding = "invented"; }],
  ];
  for (const [name, mutate] of mutations) {
    const candidate = structuredClone(valid);
    mutate(candidate);
    assert.throws(() => decodeExpectedCoordinatePage(candidate, "kr_incremental"), /protocol_error/, name);
  }
});

function blockedCoordinateFixture() {
  const base = expectedCoordinateFixture();
  return {
    ...base, manifest_sha256: null as string | null, authority: "campaign_scope_blocked",
    coverage_state: "blocked", reason: "campaign_scope_blocked", stopped_reason: "scope_blocked", blocker_count: 1,
    scope_blocks: [{ scope: "universe:listing_validity", reason: "listing_validity_unavailable" }],
    total: 0, returned_count: 0, next_cursor: null as string | null, rows: [] as unknown[],
    counts: { certified: 0, incomplete: 0, unavailable: 0, conflict: 0 },
  };
}

test("BT28 campaign_scope_blocked page decodes and mixed/missing variants are protocol errors", () => {
  const page = decodeExpectedCoordinatePage(blockedCoordinateFixture(), "kr_incremental");
  assert.equal(page.authority, "campaign_scope_blocked");
  assert.equal(page.manifest_sha256, null);
  const mutations: Array<[string, (value: Record<string, unknown>) => void]> = [
    ["blocked with hash", value => { value.manifest_sha256 = hash; }],
    ["blocked with rows", value => { value.rows = [expectedCoordinateFixture().rows[0]]; }],
    ["blocker_count 0", value => { value.blocker_count = 0; }],
    ["no blocker_count", value => { delete value.blocker_count; }],
    ["wrong coverage_state", value => { value.coverage_state = "complete"; }],
    ["wrong reason", value => { value.reason = "other"; }],
    ["scope_blocks missing", value => { delete value.scope_blocks; }],
    ["scope_blocks count mismatch", value => { value.scope_blocks = []; }],
    ["scope item empty", value => { value.scope_blocks = [{ scope: "", reason: "x" }]; }],
    ["next_cursor", value => { value.next_cursor = "c"; }],
    ["unknown authority", value => { value.authority = "other"; }],
  ];
  for (const [name, mutate] of mutations) {
    const candidate = structuredClone(blockedCoordinateFixture()) as unknown as Record<string, unknown>;
    mutate(candidate);
    assert.throws(() => decodeExpectedCoordinatePage(candidate, "kr_incremental"), /protocol_error/, name);
  }
  const frozenNull = { ...expectedCoordinateFixture(), manifest_sha256: null };
  assert.throws(() => decodeExpectedCoordinatePage(frozenNull, "kr_incremental"), /protocol_error/);
  const frozenMixed = { ...expectedCoordinateFixture(), coverage_state: "blocked" };
  assert.throws(() => decodeExpectedCoordinatePage(frozenMixed, "kr_incremental"), /protocol_error/);
});

test("N7S9 UI invalidates stale/read-failed snapshots and backs off failed polling", () => {
  const page = decodeExpectedCoordinatePage(expectedCoordinateFixture(), "kr_incremental");
  const observed = Date.parse(page.observed_at);
  assert.equal(expectedSnapshotUntrusted(page, false, observed + 10_000), false);
  assert.equal(expectedSnapshotUntrusted(page, false, observed + 16_000), true);
  assert.equal(expectedSnapshotUntrusted(page, true, observed + 1_000), true);
  assert.deepEqual([0, 1, 2, 3, 4].map(retryPollDelayMs), [2_000, 4_000, 8_000, 15_000, 15_000]);
  assert.equal(expectedRequestIsCurrent(1, 2), false, "late response must not replace the newer request");
  assert.equal(expectedRequestIsCurrent(2, 2), true);
  assert.equal(expectedRequestIsCurrent(2, 2, true), false);
});

test("N7S9 R decodes durable queued state and rejects malformed coordinate identity", () => {
  const value = {
    schema_version: 1, operator_request_id: "operator-1", retry_id: "retry-1-a", owner: "us_incremental",
    coordinate_id: `coord1:${hash}`, coordinate_revision: `rev1:${hash}`, state: "queued",
    reason: null, not_before: null, attempts: { ls: 1, kis: 0 },
    attempts_scope: "current_persisted_retry_cycle",
    request_binding: { state: "none", request_ids: [], reason: "native_campaign_has_no_ectl_request" },
    deduplicated: false,
  };
  assert.equal(decodeCoordinateRetry(value).state, "queued");
  assert.equal(
    decodeCoordinateRetry({ ...value, state: "queued_for_next_window", reason: "queued_for_next_window", not_before: "2026-09-11T00:10:00Z" }).state,
    "queued_for_next_window",
  );
  assert.throws(() => decodeCoordinateRetry({ ...value, coordinate_id: "coord1:short" }), /protocol_error/);
});

test("N7S9 R consumes the Go-reserialized shared receipt fixture", () => {
  const output = join(tmpdir(), `mtd-n14d-receipt-${process.pid}.json`);
  const gateway = resolve(process.cwd(), "../../api-gateway-go");
  execFileSync("go", ["test", "./handlers", "-run", "^TestN14DCoordinateRetryReceiptFixtureRoundTrips$", "-count=1"], {
    cwd: gateway,
    env: { ...process.env, GOCACHE: "/tmp/mtd-w-d-go-cache", GOTOOLCHAIN: "local", MTD_N14D_RECEIPT_OUTPUT: output },
    stdio: "pipe",
  });
  try {
    const decoded = decodeCoordinateRetry(JSON.parse(readFileSync(output, "utf8")));
    assert.equal(decoded.state, "queued_for_next_window");
    assert.equal(decoded.not_before, "2026-09-05T00:10:00Z");
    assert.deepEqual(decoded.attempts, { ls: 2, kis: 1 });
  } finally {
    rmSync(output, { force: true });
  }
});
