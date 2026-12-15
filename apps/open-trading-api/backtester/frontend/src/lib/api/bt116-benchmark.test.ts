import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import type { BacktestResult } from "@/types/backtest";
import { benchmarkSeriesForResult } from "./backtest-benchmark";

const asResult = (value: unknown) => value as BacktestResult;
const curve = { "2026-01-05T09:05:00+09:00": 0, "2026-01-05T09:10:00+09:00": 1 };
const identity = (market: "kr" | "us", id: string, label: string, source: string) => ({
  market, id, label, source, currency: market === "us" ? "USD" : "KRW", session: market === "us" ? "regular" : "J",
});

test("KR minute benchmarks 001/101/301 connect for every minute frame", () => {
  for (const frame of ["1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m"]) {
    for (const [id, label, code] of [["kospi", "KOSPI", "001"], ["kospi200", "KOSPI 200", "101"], ["kosdaq", "KOSDAQ", "301"]]) {
      const benchmark = identity("kr", id, label, `candle-store/index/krx/${frame}/${code}.csv`);
      const selected = benchmarkSeriesForResult(asResult({ interval: frame, assumptions: { market: "kr" }, benchmark_curve: curve, benchmark }));
      assert.equal(selected?.label, label, `${frame}/${id}`);
      // A minute result never accepts the daily file, nor another frame's file.
      assert.equal(benchmarkSeriesForResult(asResult({ interval: frame, assumptions: { market: "kr" }, benchmark_curve: curve,
        benchmark: { ...benchmark, source: `candle-store/index/krx/D/${code}.csv` } })), null);
    }
  }
});

test("US minute benchmark is only an explicit NASDAQ Composite; S&P 500 minutes stay hidden", () => {
  const comp = identity("us", "comp", "NASDAQ Composite", "candle-store/index/us/5m/NAS@IXIC.csv");
  const result = { interval: "5m", assumptions: { market: "us" }, benchmark_curve: curve, benchmark: comp };
  assert.equal(benchmarkSeriesForResult(asResult(result))?.label, "NASDAQ Composite");
  const spx = identity("us", "spx", "S&P 500", "candle-store/index/us/5m/SPI@SPX.csv");
  assert.equal(benchmarkSeriesForResult(asResult({ ...result, benchmark: spx })), null);
  // Daily keeps the S&P 500 default, and saved daily results without an interval still show.
  const daily = identity("us", "spx", "S&P 500", "candle-store/index/us/D/SPI@SPX.csv");
  assert.equal(benchmarkSeriesForResult(asResult({ ...result, interval: "1d", benchmark: daily }))?.label, "S&P 500");
  assert.equal(benchmarkSeriesForResult(asResult({ ...result, interval: undefined, benchmark: daily }))?.label, "S&P 500");
});

test("minute results with a benchmark are not labelled 분봉 벤치마크 없음; selector omits auto", () => {
  const source = fs.readFileSync(new URL("../../app/backtest/page.tsx", import.meta.url), "utf8");
  assert.match(source, /const intradayNoBenchmark = Boolean\(result\) && !isDailyBacktestInterval\(result\?\.interval\) && !hasBenchmark;/);
  assert.match(source, /benchmarkTarget === "auto" \? \{\} : \{ benchmark_target: benchmarkTarget \}/);
  assert.match(source, /<option value="comp">NASDAQ Composite<\/option>/);
});
