import assert from "node:assert/strict";
import test from "node:test";

import { ensureAlgorithmState } from "./algorithmGraph";
import type { BuilderIndicator } from "./builder-types";

const TEST_INDICATORS: BuilderIndicator[] = [
  {
    id: "ema_1",
    indicatorId: "ema",
    alias: "trend_ema",
    params: { period: 20 },
    output: "value",
  },
];

test("ensureAlgorithmState regenerates an empty algorithm graph from legacy strategy meaning", () => {
  const restored = ensureAlgorithmState(
    {
      metadata: {
        id: "legacy_intraday",
        name: "Legacy Intraday",
        description: "legacy builder save",
        category: "intraday",
        tags: ["legacy"],
        author: "Codex",
      },
      indicators: TEST_INDICATORS,
      entry: {
        logic: "AND",
        conditions: [
          {
            id: "entry_1",
            left: { type: "price", priceField: "close" },
            operator: "greater_than",
            right: { type: "indicator", indicatorAlias: "trend_ema", indicatorOutput: "value" },
          },
        ],
      },
      exit: {
        logic: "AND",
        conditions: [
          {
            id: "exit_1",
            left: { type: "price", priceField: "close" },
            operator: "less_than",
            right: { type: "indicator", indicatorAlias: "trend_ema", indicatorOutput: "value" },
          },
        ],
      },
      risk: {
        stopLoss: { enabled: true, percent: 3, basis: "entry_pct" },
        takeProfit: { enabled: false, percent: 8 },
        trailingStop: { enabled: false, percent: 2, bullPercent: null, activationProfitPct: null },
    breakEven: { enabled: false, percent: 1.5 },
        timeStop: { enabled: false, forceExitAtHhmm: "15:10" },
        entryWindow: {
          enabled: false,
          allowEntryAfterHhmm: "09:00",
          allowEntryBeforeHhmm: "15:00",
          allowOvernight: false,
        },
        profitProtect: { enabled: false, activationProfitPct: 5, protectProfitPct: 1 },
        regimeGuard: {
          enabled: false,
          bullFloor: 40,
          regimeLookback: 10,
          rsiPeriod: 14,
          trendPeriod: 20,
          bullSellFraction: null,
        },
        maxDailyBuysPerSymbol: null,
        maxOpenPositions: null,
        dailyLossLimitPct: null,
        maxDrawdownLimitPct: null,
        minCashReservePct: null,
        volatilityTarget: { enabled: false, targetAnnualPct: 15, lookbackBars: 20, maxScale: 1 },
      },
    },
    {
      graph: {
        entryTrigger: "bar_close",
        entrypoints: [],
        nodes: [],
        edges: [],
      },
      canvas: {
        x: 999,
        y: -999,
        zoom: 2,
      },
    },
  );

  assert.ok(restored.graph.nodes.length > 0);
  assert.ok(restored.graph.nodes.some((node) => node.kind === "indicator"));
  assert.ok(restored.graph.nodes.some((node) => node.kind === "condition"));
  assert.equal(restored.canvas.zoom, 0.92);
});
