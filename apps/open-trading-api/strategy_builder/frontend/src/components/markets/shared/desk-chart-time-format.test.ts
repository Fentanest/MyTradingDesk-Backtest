import assert from "node:assert/strict";
import test from "node:test";

import { createDeskChartTimeFormatter, type DeskChartMarketId } from "@/lib/markets/shared/desk-format";

/**
 * N15-A1 시간 라벨 계약.
 *
 * 결론: D/W/M/Y의 epoch는 거래일의 UTC 자정 라벨이고, 분봉만 실제 순간을
 * 시장 존으로 표시한다. timestamp 보정과 브라우저 로컬 존 fallback은 같은 숫자의
 * 뜻을 바꾸므로 기각한다. 이 fixture는 KR/US, 네 기간 주기, 월·연 경계와 미국
 * DST 양 전환을 고정한다.
 */

const PERIODS = ["D", "W", "M", "Y"] as const;
const MARKETS: DeskChartMarketId[] = ["kr", "us"];

function epoch(iso: string) {
  return Date.parse(iso) / 1000;
}

test("N15 A1 KR/US D/W/M/Y는 UTC 거래일 라벨을 그대로 표시한다", () => {
  const september4 = 1_788_480_000;
  let fixtures = 0;
  for (const market of MARKETS) {
    for (const period of PERIODS) {
      const formatter = createDeskChartTimeFormatter(market, period);
      assert.equal(formatter.intraday, false);
      assert.equal(formatter.timeZone, "UTC");
      assert.equal(formatter.formatLabel(september4), "2026-09-04");
      fixtures += 1;
    }
  }
  assert.equal(fixtures, 8, "KR/US × D/W/M/Y fixture 수가 바뀌었다");
});

test("N15 A1 기간축은 12월↔1월·월말에도 UTC 연월일 눈금과 일치한다", () => {
  const newYear = createDeskChartTimeFormatter("us", "D");
  const january1 = epoch("2026-01-01T00:00:00Z");
  assert.equal(newYear.formatLabel(january1), "2026-01-01");
  assert.equal(newYear.formatTick(january1, "year"), "2026년");
  assert.equal(newYear.formatTick(january1, "month"), "1월");
  assert.equal(newYear.formatTick(january1, "day"), "1일");

  const monthEnd = epoch("2026-04-01T00:00:00Z");
  assert.equal(newYear.formatLabel(monthEnd), "2026-04-01");
  assert.equal(newYear.formatTick(monthEnd, "month"), "4월");
  assert.equal(newYear.formatTick(monthEnd, "day"), "1일");
});

test("N15 A1 분봉은 실제 순간을 KST/ET로 표시하고 DST 시작·종료를 따른다", () => {
  const kr = createDeskChartTimeFormatter("kr", "1m");
  const us = createDeskChartTimeFormatter("us", "1m");
  assert.equal(kr.timeZone, "Asia/Seoul");
  assert.equal(us.timeZone, "America/New_York");

  assert.equal(us.formatLabel(epoch("2026-03-08T06:30:00Z")), "2026-03-08 01:30");
  assert.equal(us.formatLabel(epoch("2026-03-08T07:30:00Z")), "2026-03-08 03:30");
  assert.equal(us.formatLabel(epoch("2026-11-01T05:30:00Z")), "2026-11-01 01:30");
  assert.equal(us.formatLabel(epoch("2026-11-01T06:30:00Z")), "2026-11-01 01:30");
  assert.equal(kr.formatLabel(epoch("2025-12-31T15:00:00Z")), "2026-01-01 00:00");
  assert.equal(us.formatLabel(epoch("2025-12-31T15:00:00Z")), "2025-12-31 10:00");
});

test("N15 A1 D↔분봉 양방향 전환은 날짜/시장존 formatter를 매번 교체한다", () => {
  const daily = createDeskChartTimeFormatter("us", "D");
  const minute = createDeskChartTimeFormatter("us", "3m");
  const weekly = createDeskChartTimeFormatter("us", "W");
  const sample = epoch("2026-09-04T00:00:00Z");

  assert.equal(daily.formatLabel(sample), "2026-09-04");
  assert.equal(minute.formatLabel(sample), "2026-09-03 20:00");
  assert.equal(weekly.formatLabel(sample), "2026-09-04");
  assert.strictEqual(daily, weekly, "같은 기간축 formatter는 안정 identity여야 한다");
  assert.notStrictEqual(daily, minute, "기간축과 분봉 formatter가 섞이면 안 된다");
});
