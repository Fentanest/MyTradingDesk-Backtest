import assert from "node:assert/strict";
import test from "node:test";

import { DEFAULT_RISK_MANAGEMENT, type BuilderState, type BuilderCandleScope } from "@/types/builder";
import { createInitialAlgorithmState } from "@/lib/builder/algorithmGraph";

import { parseYamlToBuilderState } from "./yamlImporter";
import { buildYamlStrategy, buildYamlString } from "./yamlSerializer";

const scope = (
  seriesTarget: string,
  timeframe: BuilderCandleScope["timeframe"],
): BuilderCandleScope => ({
  seriesTarget,
  timeframe,
  reference: "last_closed",
  offsetBars: 1,
});

// 사장님 예시: 한 전략 안에서 조건마다 캔들+이평선의 대상을 자유롭게(코스피/종목/코스닥).
// 진입="코스피 일봉이 20이평 위", 트레이딩="종목 15분봉 20이평 돌파", 청산="코스닥 일봉 이탈".
function makeMixedSeriesState(): BuilderState {
  const base: Omit<BuilderState, "algorithm"> = {
    metadata: {
      id: "mixed_series_demo",
      name: "Mixed Series Demo",
      description: "조건별 대상(코스피/종목/코스닥) 캔들+이평선 자유 선택",
      category: "intraday",
      tags: ["demo", "series_target"],
      author: "Codex",
    },
    indicators: [
      { id: "sma_1", indicatorId: "sma", alias: "ma20", params: { period: 20 }, output: "value" },
    ],
    entry: {
      logic: "AND",
      conditions: [
        {
          id: "entry_1",
          left: { type: "price", priceField: "close" },
          operator: "greater_than",
          right: { type: "indicator", indicatorAlias: "ma20", indicatorOutput: "value" },
          candleScope: scope("kospi", "1d"), // 코스피 일봉 close vs 코스피 일봉 MA20
        },
      ],
    },
    trading: {
      logic: "AND",
      conditions: [
        {
          id: "trade_1",
          left: { type: "price", priceField: "close" },
          operator: "cross_above",
          right: { type: "indicator", indicatorAlias: "ma20", indicatorOutput: "value" },
          candleScope: scope("self", "15m"), // 개별 종목 15분봉
        },
      ],
    },
    exit: {
      logic: "OR",
      conditions: [
        {
          id: "exit_1",
          left: { type: "price", priceField: "close" },
          operator: "cross_below",
          right: { type: "indicator", indicatorAlias: "ma20", indicatorOutput: "value" },
          candleScope: scope("kosdaq", "1d"), // 코스닥 일봉
        },
      ],
    },
    risk: { ...DEFAULT_RISK_MANAGEMENT },
  };
  return { ...base, algorithm: createInitialAlgorithmState(base) };
}

test("per-condition series target (kospi/self/kosdaq) serializes candle+MA onto each series", () => {
  const yaml = buildYamlStrategy(makeMixedSeriesState());

  const entry = yaml.strategy.entry!.conditions[0] as Record<string, unknown>;
  assert.equal(entry.series_target, "kospi");
  assert.equal(entry.series_timeframe, "1d");

  const trading = yaml.strategy.trading!.conditions[0] as Record<string, unknown>;
  assert.equal(trading.series_target, "self");
  assert.equal(trading.series_timeframe, "15m");

  const exit = yaml.strategy.exit!.conditions[0] as Record<string, unknown>;
  assert.equal(exit.series_target, "kosdaq");
  assert.equal(exit.series_timeframe, "1d");
});

test("series target round-trips through YAML string -> importer", () => {
  const yamlStr = buildYamlString(makeMixedSeriesState());
  // 사람이 보는 YAML에도 그대로 찍힘
  assert.ok(yamlStr.includes("series_target: kospi"));
  assert.ok(yamlStr.includes("series_target: self"));
  assert.ok(yamlStr.includes("series_target: kosdaq"));

  const restored = parseYamlToBuilderState(yamlStr).state;
  assert.equal(restored.entry.conditions[0]?.candleScope?.seriesTarget, "kospi");
  assert.equal(restored.trading?.conditions[0]?.candleScope?.seriesTarget, "self");
  assert.equal(restored.exit.conditions[0]?.candleScope?.seriesTarget, "kosdaq");
});
