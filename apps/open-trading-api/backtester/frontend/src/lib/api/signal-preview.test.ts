import assert from "node:assert/strict";
import test from "node:test";
import { buildChartModel, chartTime, formatPreviewValue, timezoneLabel, type SignalPreviewResponse } from "./signal-preview";

const base = {
  status: "success" as const,
  meta: { market: "kr" as const, symbol: "005930", timeframe: "1d", timezone: "Asia/Seoul", bar_count: 3, truncated: false, warnings: [] },
};
const candle = (ts: number, date: string, label = date) => ({ ts, date, label, open: 1, high: 2, low: 0.5, close: 1.5, volume: 10 });

test("무거래 봉을 만들지 않고 결측 지표는 선에서 빠지며 '-' 로 표기한다", () => {
  const data: SignalPreviewResponse = {
    ...base,
    candles: [candle(100, "2026-01-02"), candle(300, "2026-01-05"), candle(400, "2026-01-06")],
    indicators: [{ alias: "fast", indicator_id: "sma", pane: "price", series: [
      { ts: 100, value: null }, { ts: 300, value: 1.2 }, { ts: 400, value: 1.3 }] }],
    signals: [],
  };
  const model = buildChartModel(data);
  assert.equal(model.candles.length, 3);
  assert.deepEqual(model.candles.map((c) => c.time), ["2026-01-02", "2026-01-05", "2026-01-06"]);
  assert.equal(model.lines[0].points.length, 2);
  assert.equal(model.lines[0].values.get(100), null);
  assert.equal(formatPreviewValue(model.lines[0].values.get(100)), "-");
  assert.equal(formatPreviewValue(1234.5678), "1,234.57");
  assert.equal(formatPreviewValue(Number.NaN), "-");
});

test("국장 KST·미장 ET 분봉은 현지 벽시계 라벨로 시간축을 만든다", () => {
  const kr = chartTime({ date: "2026-03-02", label: "2026-03-02 09:00" });
  const us = chartTime({ date: "2026-07-01", label: "2026-07-01 09:30" });
  assert.equal(kr, Date.UTC(2026, 2, 2, 9, 0) / 1000);
  assert.equal(us, Date.UTC(2026, 6, 1, 9, 30) / 1000);
  assert.equal(chartTime({ date: "2026-03-02", label: "2026-03-02" }), "2026-03-02");
  assert.equal(timezoneLabel("Asia/Seoul", "kr"), "한국시간(KST)");
  assert.equal(timezoneLabel("America/New_York", "us"), "미국 동부시간(ET)");
});

test("매수·청산 신호가 마커로 바뀌고 표시 봉에 없는 신호는 버려진다", () => {
  const data: SignalPreviewResponse = {
    ...base,
    candles: [candle(100, "2026-01-02"), candle(200, "2026-01-05")],
    indicators: [],
    signals: [
      { ts: 100, action: "BUY", reason: "r1", price: 1, filled: true },
      { ts: 200, action: "SELL", reason: "r2", price: 1, filled: true },
      { ts: 999, action: "SCALE_IN", reason: "r3", price: 1, filled: false },
    ],
  };
  const { markers } = buildChartModel(data);
  assert.equal(markers.length, 2);
  assert.deepEqual(markers.map((m) => [m.text, m.position, m.shape]), [
    ["매수", "belowBar", "arrowUp"], ["매도", "aboveBar", "arrowDown"]]);
});
