import assert from "node:assert/strict";
import test from "node:test";
import {
  compareBacktestChartKeys,
  formatBacktestChartKey,
  formatCollectionDateLabel,
  formatTooltipLabel,
  formatTradeTimestamp,
  formatXAxisLabel,
  marketTimezone,
  normalizeTradeMarkerDate,
  parseBacktestDateKey,
  shiftMonthsYmd,
} from "./backtest-time";

// 이 파일은 TZ=UTC / Asia/Seoul / America/New_York / Pacific/Kiritimati 로 모두 돌린다.
// 결과는 브라우저 시간대와 무관해야 한다.

const FALL_BACK = ["2026-11-01T01:05:00-04:00", "2026-11-01T01:30:00-04:00", "2026-11-01T01:05:00-05:00", "2026-11-01T01:30:00-05:00"];

test("market timezone", () => {
  assert.equal(marketTimezone("us"), "America/New_York");
  assert.equal(marketTimezone("kr"), "Asia/Seoul");
  assert.equal(marketTimezone(undefined), "Asia/Seoul");
});

test("offset keys parse to distinct epochs and sort across the US fall-back", () => {
  const epochs = FALL_BACK.map(key => parseBacktestDateKey(key, "us"));
  assert.equal(new Set(epochs).size, 4);
  assert.deepEqual([...FALL_BACK].reverse().sort((a, b) => compareBacktestChartKeys(a, b, "us")), FALL_BACK);
  assert.equal(parseBacktestDateKey("2026-11-01T01:30:00-04:00")! + 3_600_000, parseBacktestDateKey("2026-11-01T01:30:00-05:00"));
});

test("naive keys are market wall-clock time, not browser time", () => {
  assert.equal(parseBacktestDateKey("2026-03-04T09:05:00", "kr"), Date.parse("2026-03-04T09:05:00+09:00"));
  assert.equal(parseBacktestDateKey("2026-03-04 09:05", "kr"), Date.parse("2026-03-04T09:05:00+09:00"));
  assert.equal(parseBacktestDateKey("2026-07-01T09:30:00", "us"), Date.parse("2026-07-01T09:30:00-04:00"));
  assert.equal(parseBacktestDateKey("2026-01-05T09:30:00", "us"), Date.parse("2026-01-05T09:30:00-05:00"));
  assert.equal(parseBacktestDateKey("2026-10-01"), Date.UTC(2026, 9, 1));
  assert.equal(parseBacktestDateKey(""), null);
  assert.equal(parseBacktestDateKey("garbage"), null);
});

test("formatting uses the market zone for offset keys", () => {
  assert.equal(formatBacktestChartKey("2026-03-04T09:05:00+09:00", "5m", "kr"), "2026-03-04 09:05");
  assert.equal(formatBacktestChartKey("2026-03-04T09:05:00+09:00", "1d", "kr"), "2026-03-04");
  assert.equal(formatBacktestChartKey("2026-11-01T01:30:00-05:00", "5m", "us"), "2026-11-01 01:30");
  assert.equal(formatTradeTimestamp("2026-03-04T09:05:00+09:00", "5m", "kr"), "2026-03-04 09:05:00");
  assert.equal(formatTradeTimestamp("2026-03-04", "1d", "kr"), "2026-03-04");
  assert.equal(formatXAxisLabel("2026-03-04T09:05:00+09:00", "kr"), "09:05");
  assert.equal(formatXAxisLabel("2026-03-04", "kr"), "03-04");
  assert.equal(formatTooltipLabel("2026-03-04T09:05:00+09:00", "kr"), "2026-03-04 09:05:00");
  // 시각이 시장 날짜를 넘겨도 날짜가 밀리지 않는다 (UTC 로는 3/4 이지만 뉴욕은 3/3 저녁).
  assert.equal(formatBacktestChartKey("2026-03-04T01:00:00+00:00", "5m", "us"), "2026-03-03 20:00");
});

test("trade markers match the exact chart point even when wall clocks collide", () => {
  const chart = FALL_BACK.map(date => ({ date }));
  for (const key of FALL_BACK) assert.equal(normalizeTradeMarkerDate(key, "5m", chart, "us"), key);
  assert.equal(normalizeTradeMarkerDate("2026-11-01T01:31:00-05:00", "5m", chart, "us"), "2026-11-01T01:30:00-05:00");
  assert.equal(normalizeTradeMarkerDate("2026-11-01T01:06:00-04:00", "5m", chart, "us"), "2026-11-01T01:05:00-04:00");
  assert.equal(normalizeTradeMarkerDate("2026-03-04", "1d", [{ date: "2026-03-04" }], "kr"), "2026-03-04");
  assert.equal(normalizeTradeMarkerDate("", "1d", chart, "us"), "");
});

test("collection range labels: daily is the UTC date, minute is the market date", () => {
  const ts = Date.UTC(2026, 2, 3, 20, 0) / 1000; // 2026-03-03 20:00Z = 2026-03-04 05:00 KST = 2026-03-03 15:00 EST
  assert.equal(formatCollectionDateLabel(ts, "D", "kr"), "2026-03-03");
  assert.equal(formatCollectionDateLabel(ts, "5m", "kr"), "2026-03-04");
  assert.equal(formatCollectionDateLabel(ts, "5m", "us"), "2026-03-03");
  assert.equal(formatCollectionDateLabel(null, "D", "kr"), "미확인");
});

test("shiftMonthsYmd clamps end-of-month dates without overflowing into the next month", () => {
  assert.equal(shiftMonthsYmd("2026-05-31", -3), "2026-02-28");
  assert.equal(shiftMonthsYmd("2024-05-31", -3), "2024-02-29");
  assert.equal(shiftMonthsYmd("2026-01-31", 1), "2026-02-28");
  assert.equal(shiftMonthsYmd("2026-03-31", -1), "2026-02-28");
  assert.equal(shiftMonthsYmd("2026-01-15", -2), "2025-11-15");
  assert.equal(shiftMonthsYmd("2026-11-30", 3), "2027-02-28");
  assert.equal(shiftMonthsYmd("invalid", -3), "invalid");
});
