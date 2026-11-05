import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { BACKTEST_INTERVAL_OPTIONS, backtestIntervalSupport } from "./backtest-intervals";

test("시장·시간대별 간격은 자동 선택 경로의 지원 범위와 일치한다", () => {
  const all = ["1d", "1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m", "1w", "1mo", "1y"];
  const extended = all.filter(interval => !["60m", "120m", "240m"].includes(interval));
  const values = (market: string, session: string) => backtestIntervalSupport(market, session).options.map(option => option.value);
  const capabilities = JSON.parse(readFileSync(new URL("../../../../lean_backend/backtest_engine_capabilities.json", import.meta.url), "utf8"));
  for (const [market, profile] of Object.entries(capabilities.lean) as [string, { sessions: string[]; intervals: string[] }][]) {
    for (const session of profile.sessions) {
      assert.deepEqual(values(market, session), all);
      assert.deepEqual(BACKTEST_INTERVAL_OPTIONS.filter(option => profile.intervals.includes(option.value)).map(option => option.value), all);
    }
  }
  for (const session of ["J", "NX", "UN"]) assert.deepEqual(values("kr", session), all);
  for (const session of ["daytime", "premarket", "after"]) {
    assert.deepEqual(values("us", session), extended);
    assert.match(backtestIntervalSupport("us", session).hint, /정규장 자료/);
  }
  assert.deepEqual(values("us", "J"), []);
  assert.deepEqual(values("kr", "regular"), []);
});
