import assert from "node:assert/strict";
import test from "node:test";

import { getOverseasLsChart } from "./overseas-market";

const hash = (letter: string) => letter.repeat(64);

test("N15-B additive unavailable context preserves the original raw observation", async () => {
  const originalFetch = globalThis.fetch;
  const raw = {
    ts: 100,
    ts_end: 160,
    local_date: "20260904",
    local_time: "100000",
    local_time_end: "100100",
    trading_date: "2026-09-04",
    session: "regular",
    o: 100,
    h: 101,
    l: 99,
    c: 100.5,
    v: 10,
    amount: 1005,
    origin: "fixture",
  };
  globalThis.fetch = (async () => new Response(JSON.stringify({
    symbol: "N15FIX",
    exchange: "NAS",
    exchcd: "82",
    period: "3m",
    timezone: "America/New_York",
    bar_labeling: "interval_start",
    candles: [raw],
    current_bar_state: "not_expected",
    current_bar_ts: null,
    expected_bucket: "2026-09-04",
    state_as_of: "2026-09-04T14:00:00Z",
    retry_at: "2026-09-04T14:01:00Z",
    desk_chart: {
      schema_version: 1,
      view: "desk_all_sessions_v1",
      state: "unavailable",
      reason: "evidence_unavailable",
      request: {
        symbol: "N15FIX",
        exchange: "NAS",
        period: "3m",
        days: 1,
        to: null,
        limit: 3000,
        include_today: true,
        session: "all",
        view: "desk_all_sessions_v1",
      },
      request_generation: hash("a"),
      content_generation: null,
      as_of: 100,
      valid_until: null,
      retry_at: 120,
      authority: {
        schema_version: 1,
        market: "us",
        exchange: "NAS",
        state: "unknown",
        reason: "calendar_unverified",
        as_of: 100,
        valid_until: 120,
        active_session: null,
        trading_date: null,
        session_start_ts: null,
        calendar_state: "unverified",
        basis: "unverified",
        slot_generation: hash("c"),
        calendar_generation: null,
        authority_generation: null,
      },
      windows: null,
      range: null,
      dispatch: "own",
      generations: {
        calendar: null,
        slot: null,
        source: null,
        evidence: null,
        policy: null,
      },
      rows: [{
        ts: 100,
        ts_end: 160,
        trading_date: "2026-09-04",
        market_session: null,
        attribution: "unconfirmed",
        kind: "own_minute",
        state: "unavailable",
        reason: "attribution_unconfirmed",
        price_basis: null,
        o: null,
        h: null,
        l: null,
        c: null,
        v: null,
        data_as_of: null,
        required_count: null,
        verified_trade_count: null,
        verified_no_trade_count: null,
        source_generation: null,
        evidence_generation: null,
        origin: "fixture",
      }],
      observed_rows: [{
        base_index: 0,
        row_content_generation: hash("d"),
        ts: 100,
        ts_end: 160,
        market_session: null,
        attribution: "unconfirmed",
        reason: "attribution_unconfirmed",
        native_verified: false,
        price_basis: null,
      }],
      forming: null,
      confirmed_session_counts: {},
      unconfirmed_count: 1,
    },
  }), { status: 200, headers: { "content-type": "application/json" } })) as typeof fetch;
  try {
    const series = await getOverseasLsChart({
      symbol: "N15FIX",
      exchange: "NAS",
      period: "3m",
      days: 1,
      limit: 3000,
      includeToday: true,
      view: "desk_all_sessions_v1",
    });
    assert.equal(series.bars[0].close, 100.5);
    assert.equal(series.deskChart?.state, "unavailable");
    assert.equal(series.deskChart?.contentGeneration, null);
    assert.equal(series.deskChart?.observedRows[0].attribution, "unconfirmed");
    assert.equal(series.deskChart?.rows[0].open, null);
  } finally {
    globalThis.fetch = originalFetch;
  }
});
