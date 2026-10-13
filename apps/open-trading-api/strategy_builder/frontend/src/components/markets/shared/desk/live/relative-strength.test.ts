import assert from "node:assert/strict";
import test from "node:test";

import type { DeskCandle } from "../types";
import {
  buildRelativeStrength,
  domesticBenchmarkForExchange,
  foldIndexCloses,
  indexDateToEpochSeconds,
  usBenchmarkForExchange,
} from "./relative-strength";

function candle(time: number, close: number): DeskCandle {
  return { time, open: close, high: close, low: close, close, volume: 1 };
}

test("RS는 종목과 지수의 정확한 epoch 교집합만 남긴다", () => {
  const result = buildRelativeStrength(
    [candle(1, 100), candle(2, 110), candle(4, 150)],
    [{ time: 1, close: 10 }, { time: 3, close: 11 }, { time: 4, close: 12 }],
  );
  assert.deepEqual(result.map((point) => point.time), [1, 4]);
});

test("RS는 첫 유효 공통 봉을 100으로 리베이스한다", () => {
  const result = buildRelativeStrength(
    [candle(1, 100), candle(2, 120), candle(3, 90)],
    [{ time: 1, close: 10 }, { time: 2, close: 10 }, { time: 3, close: 10 }],
  );
  assert.deepEqual(result, [
    { time: 1, value: 100 },
    { time: 2, value: 120 },
    { time: 3, value: 90 },
  ]);
});

test("RS는 결측·0·음수 종가를 보간하지 않고 건너뛴다", () => {
  const result = buildRelativeStrength(
    [candle(1, 0), candle(2, 100), candle(3, -5), candle(4, 120)],
    [{ time: 1, close: 10 }, { time: 2, close: 0 }, { time: 3, close: 10 }, { time: 4, close: 12 }],
  );
  assert.deepEqual(result, [{ time: 4, value: 100 }]);
});

test("지수 일봉은 달력 주별 마지막 거래일 종가로 접힌다", () => {
  const mon = indexDateToEpochSeconds("20260803")!;
  const fri = indexDateToEpochSeconds("20260807")!;
  const nextMon = indexDateToEpochSeconds("20260810")!;
  assert.deepEqual(
    foldIndexCloses(
      [{ time: fri, close: 102 }, { time: mon, close: 100 }, { time: nextMon, close: 103 }],
      "W",
    ),
    [{ time: fri, close: 102 }, { time: nextMon, close: 103 }],
  );
});

test("유효한 YYYYMMDD만 UTC epoch로 변환한다", () => {
  assert.equal(indexDateToEpochSeconds("20260812"), Date.UTC(2026, 7, 12) / 1000);
  assert.equal(indexDateToEpochSeconds("20260230"), null);
  assert.equal(indexDateToEpochSeconds("2026-08-12"), null);
});

test("국장·미장 거래소 코드는 확정된 벤치마크에만 매핑한다", () => {
  assert.equal(domesticBenchmarkForExchange("kospi"), "kospi");
  assert.equal(domesticBenchmarkForExchange("KOSDAQ"), "kosdaq");
  assert.equal(domesticBenchmarkForExchange(""), null);
  assert.equal(usBenchmarkForExchange("NAS"), "nasdaq");
  assert.equal(usBenchmarkForExchange("NYSE"), "spx");
  assert.equal(usBenchmarkForExchange("AMS"), "spx");
  assert.equal(usBenchmarkForExchange("BAQ"), null);
});
