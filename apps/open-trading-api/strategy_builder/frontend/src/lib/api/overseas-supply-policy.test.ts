import assert from "node:assert/strict";
import test from "node:test";

import { decodeDeskChart, supplyWindowReasonLabel } from "./overseas-market";

const hash = "a".repeat(64);
const revision = "n15-e-supply-v1-nflx-20260806-07";

function envelope() {
  return {
    schema_version: 1,
    view: "desk_all_sessions_v1",
    state: "unavailable",
    reason: "evidence_unavailable",
    request: {
      symbol: "NFLX", exchange: "NAS", period: "1m", days: 1, to: "20260806",
      limit: 3000, include_today: false, session: "all", view: "desk_all_sessions_v1",
    },
    request_generation: hash,
    content_generation: null,
    as_of: 1786060800,
    valid_until: null,
    retry_at: 1786060860,
    authority: {
      schema_version: 1,
      market: "us",
      exchange: "NAS",
      state: "unknown",
      reason: "calendar_unverified",
      as_of: 1786060800,
      valid_until: 1786060830,
      active_session: null,
      trading_date: null,
      session_start_ts: null,
      calendar_state: "unverified",
      basis: "unverified",
      slot_generation: hash,
      calendar_generation: null,
      authority_generation: null,
    },
    windows: [],
    range: null,
    dispatch: "own",
    generations: { calendar: null, slot: null, source: null, evidence: null, policy: revision },
    rows: [],
    observed_rows: [],
    supply_windows: [{
      id: "nflx-20260806-after",
      trading_date: "2026-08-06",
      start_ts: 1786053600,
      end_ts_exclusive: 1786060740,
      state: "supply_unavailable",
      reason: "g3203_preserved_sample_after_supply_gap",
      expected_slots: 119,
      policy_revision: revision,
      evidence_sha256: hash,
    }],
    forming: null,
    confirmed_session_counts: {},
    unconfirmed_count: 0,
  };
}

const expected = {
  symbol: "NFLX", exchange: "NAS", period: "1m", days: 1,
  to: "20260806", limit: 3000, includeToday: false,
};

test("N15-E decoder keeps sampled supply window separate from unknown", () => {
  const raw = envelope();
  const accepted = decodeDeskChart(raw, [], expected);
  assert.equal(accepted.reason, "evidence_unavailable");
  assert.equal(accepted.chart?.supplyWindows[0].expectedSlots, 119);
  assert.equal(accepted.chart?.supplyWindows[0].policyRevision, revision);
  assert.equal(accepted.chart?.rows.length, 0);
  assert.equal(accepted.chart?.observedRows.length, 0);

  raw.supply_windows[0].expected_slots = 118;
  assert.equal(decodeDeskChart(raw, [], expected).reason, "desk_chart_invalid");
  raw.supply_windows[0].expected_slots = 119;
  raw.supply_windows[0].policy_revision = "old-revision";
  assert.equal(decodeDeskChart(raw, [], expected).reason, "desk_chart_invalid");
  raw.supply_windows = [];
  raw.generations.policy = "old-revision";
  assert.equal(decodeDeskChart(raw, [], expected).chart?.supplyWindows.length, 0);
});

test("N15-E labels both policy gaps without guessing an unknown reason", () => {
  assert.equal(supplyWindowReasonLabel("g3203_preserved_sample_daytime_supply_gap"), "주간거래 종료 뒤 미관측");
  assert.equal(supplyWindowReasonLabel("g3203_preserved_sample_after_supply_gap"), "애프터 공급 종료 뒤 미관측");
  assert.equal(supplyWindowReasonLabel("future_reason"), "미관측(사유 미확인)");
});
