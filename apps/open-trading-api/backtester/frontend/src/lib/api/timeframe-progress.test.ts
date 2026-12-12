import assert from "node:assert/strict";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { decodeTimeframeProgress, formatEta, formatProgressPct, formatRate } from "./timeframe-progress";
import { TimeframeProgressView } from "../../components/markets/TimeframeProgressTable";

const backfill = (over: Record<string, unknown> = {}) => ({ running: false, done: 83, total: 43080, errors: 94, progress_percent: 0.2, started_at: "", updated_at: "", finished_at: null, rate_per_hour: null, eta_seconds: null, eta_status: "idle", ...over });
const row = (over: Record<string, unknown> = {}) => ({ market: "kr", venue: "krx", timeframe: "D", target_count: 4308, stored_count: 322, remaining_count: 3986, progress_percent: 7.5, oldest_date: "1999-11-04", newest_date: "2026-12-11", ...over });
const body = (over: Record<string, unknown> = {}) => ({ schema_version: 1, observed_at: "2026-12-12T00:00:00Z", cached: false, markets: [
  { market: "kr", target_daily_symbols: 4308, target_minute_symbols: 4308, backfill: backfill(), rows: [row()] },
  { market: "us", target_daily_symbols: 10, target_minute_symbols: 10, backfill: backfill({ running: true, eta_status: "running", eta_seconds: 5400, rate_per_hour: 120 }), rows: [row({ market: "us", venue: "us", timeframe: "5m" })] },
], ...over });

test("ETA 는 정지·대기·산출 중에 숫자를 만들지 않는다", () => {
  assert.equal(formatEta(null, "paused"), "일시 정지");
  assert.equal(formatEta(999, "paused"), "일시 정지");
  assert.equal(formatEta(null, "idle"), "대기(정지)");
  assert.equal(formatEta(null, "calculating"), "산출 중");
  assert.equal(formatEta(5400, "running"), "약 1시간 30분");
  assert.equal(formatEta(1500, "running"), "약 25분");
});

test("진행률은 범위로 자르고 없으면 대시", () => {
  assert.equal(formatProgressPct(null), "-");
  assert.equal(formatProgressPct(120), "100.0%");
  assert.equal(formatProgressPct(7.5), "7.5%");
  assert.equal(formatRate(null), "-");
});

test("응답 형식이 어긋나면 거부한다", () => {
  assert.throws(() => decodeTimeframeProgress({ schema_version: 2, markets: [] }));
  assert.throws(() => decodeTimeframeProgress(body({ markets: [{ market: "kr", rows: [], backfill: backfill({ eta_status: "soon" }) }] })));
  assert.equal(decodeTimeframeProgress(body()).markets.length, 2);
});

test("공용 표는 두 시장을 한 컴포넌트로 그리고 필터로 줄인다", () => {
  const data = decodeTimeframeProgress(body());
  const all = renderToStaticMarkup(React.createElement(TimeframeProgressView, { data, filter: "all", error: null }));
  assert.match(all, /1999-11-04/);
  assert.match(all, /일시 정지|대기\(정지\)/);
  assert.match(all, /약 1시간 30분/);
  const us = renderToStaticMarkup(React.createElement(TimeframeProgressView, { data, filter: "us", error: null }));
  assert.doesNotMatch(us, /data-market-block="kr"/);
  assert.match(us, /data-market-block="us"/);
});
