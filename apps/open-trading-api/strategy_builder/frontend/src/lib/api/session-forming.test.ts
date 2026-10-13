import assert from "node:assert/strict";
import test from "node:test";

import { decodeSessionForming, SESSION_FORMING_CONTRACT, sessionFormingCacheUsable, setSessionFormingClockForTest } from "./session-forming";

const RECEIVED = 5_000_000; // monotonic (performance.now) ms, arbitrary
let mono = RECEIVED;
setSessionFormingClockForTest(() => mono);
const SERVED = 1_788_000_000; // server seconds

function block(extra: Record<string, unknown> = {}) {
  return {
    contract: SESSION_FORMING_CONTRACT,
    gateway_contract: SESSION_FORMING_CONTRACT,
    served_at: SERVED,
    served_at_ms: SERVED * 1_000,
    schema_version: 1,
    identity: {
      schema: 1,
      symbol: "AAPL",
      period: "D",
      trading_date: "2026-09-09",
      session_code: "regular",
      session_start_ts: SERVED - 600,
      authority_generation: "c".repeat(64),
    },
    identity_key: "k-regular",
    discard_previous: true,
    session_state: "open",
    attachment: "eligible",
    calendar_generation: "cal",
    slot_generation: "slot",
    as_of: SERVED - 1,
    active_session: "regular",
    trading_date: "2026-09-09",
    next_boundary_ts: SERVED + 3600,
    forming_bar: { time: 1788912000, open: 100, high: 104, low: 99, close: 103, volume: 20 },
    state: "forming",
    reason: "provider_unsettled",
    bar_kind: "provider_unsettled",
    price_basis: "official_regular",
    window_start: SERVED - 600,
    window_end: SERVED + 3600,
    observed_one_minute_count: null,
    verified_no_trade_count: null,
    required_prefix_count: null,
    evidence_generation: null,
    data_as_of: null,
    data_as_of_reason: "provider_data_as_of_unreported",
    observed_at: SERVED - 5,
    valid_until: SERVED + 20,
    retry_at: SERVED + 20,
    diagnostics: null,
    supply: {
      source: "g3204", state: "unknown", reason: null, window_id: null, window_start: null,
      window_end: null, policy_revision: null, evidence_sha256: null,
    },
    ...extra,
  };
}

const decode = (raw: unknown, receivedMono = RECEIVED, requested = true, requestStartMono = receivedMono) =>
  decodeSessionForming(raw, { requested, symbol: "AAPL", requestStartMono, receivedMono });

test("N15-R3-2 D not entered: W/M/Y/minute never request or carry F", () => {
  assert.equal(decode(block(), RECEIVED, false), null);
});

test("N15-R3-2 wall-clock rewind after receipt cannot extend F or its cache", () => {
  const realNow = Date.now;
  try {
    Date.now = () => 1_800_000_000_000;
    mono = RECEIVED;
    const raw = decode(block())!;
    // 25s of real (monotonic) time pass, then the wall clock jumps back 1h.
    mono = RECEIVED + 25_000;
    Date.now = () => 1_800_000_000_000 - 3_600_000 + 25_000;
    assert.equal(sessionFormingCacheUsable(raw), false);
    // A wall-clock jump forward does not shorten it either.
    mono = RECEIVED + 1_000;
    Date.now = () => 1_800_000_000_000 + 3_600_000;
    assert.equal(sessionFormingCacheUsable(raw), true);
  } finally {
    Date.now = realNow;
    mono = RECEIVED;
  }
});

test("N15-R3-2 sub-second serve instant is honored, never rounded into extra lifetime", () => {
  // Served at S.999 with valid_until = S+1: exactly 1 ms remains.
  const edge = decode(block({ served_at_ms: SERVED * 1_000 + 999, valid_until: SERVED + 1 }))!;
  assert.equal(edge.deadlineMonoMs, RECEIVED + 1);
  assert.equal(edge.state, "forming");
  // Second precision only (older gateway field set): assume the end of the
  // floored second (S.999), never its start.
  const legacy: Record<string, unknown> = { ...block({ valid_until: SERVED + 1 }) };
  delete legacy.served_at_ms;
  assert.equal(decode(legacy)!.deadlineMonoMs, RECEIVED + 1);
  // An inconsistent millisecond stamp is not trusted to extend the lifetime.
  const skewedMs = decode(block({ served_at_ms: (SERVED - 5) * 1_000, valid_until: SERVED + 1 }))!;
  assert.equal(skewedMs.deadlineMonoMs, RECEIVED + 1);
});
