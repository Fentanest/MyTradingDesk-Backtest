import assert from "node:assert/strict";
import test from "node:test";

import yaml from "js-yaml";

import {
  createInitialAlgorithmState,
  deriveAlgorithmGraphFromLegacy,
  ensureAlgorithmState,
  graphToStageBuilder,
} from "./algorithmGraph";
import {
  DEFAULT_RISK_MANAGEMENT,
  type BuilderAlgorithmGraph,
  type BuilderCondition,
  type BuilderConditionGroup,
  type BuilderIndicator,
  type BuilderState,
} from "./builder-types";
import { NODE_DATA_KEYS_BY_KIND, normalizeDocument } from "./yamlNormalization";
import { buildYamlString } from "./yamlSerializer";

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

function makeRoundTripState(
  entry: BuilderConditionGroup,
  trading: BuilderConditionGroup | undefined,
  exit: BuilderConditionGroup,
): BuilderState {
  const base = {
    metadata: {
      id: "p1_12_roundtrip",
      name: "P1-12 Roundtrip",
      description: "stage graph roundtrip",
      category: "intraday",
      tags: [],
      author: "DeepSeek",
    },
    indicators: TEST_INDICATORS,
    entry,
    ...(trading ? { trading } : {}),
    exit,
    risk: { ...DEFAULT_RISK_MANAGEMENT },
  };
  return {
    ...base,
    algorithm: { ...createInitialAlgorithmState(base), builderMode: "stage_builder" },
  };
}

function roundTripThroughGraph(state: BuilderState): {
  graph: BuilderAlgorithmGraph;
  restored: BuilderState;
} {
  const graph = deriveAlgorithmGraphFromLegacy(state);
  const algorithm = { ...createInitialAlgorithmState(state), graph };
  const blank: BuilderConditionGroup = { logic: "AND", conditions: [] };
  const result = graphToStageBuilder({
    ...state,
    indicators: [],
    entry: blank,
    trading: undefined,
    exit: blank,
    algorithm,
  });
  assert.equal(result.ok, true, result.ok ? "" : JSON.stringify(result.reasons));
  if (!result.ok) throw new Error("graphToStageBuilder rejected the derived graph");
  const restored: BuilderState = {
    ...state,
    indicators: result.indicators,
    entry: result.entry,
    ...(result.trading ? { trading: result.trading } : { trading: undefined }),
    exit: result.exit,
    algorithm,
  };
  return { graph, restored };
}

function assertNodeDataKeysAllowed(graph: BuilderAlgorithmGraph): void {
  for (const node of graph.nodes) {
    const allowed = new Set((NODE_DATA_KEYS_BY_KIND[node.kind] ?? "").split(" "));
    for (const key of Object.keys(node.data ?? {})) {
      assert.ok(allowed.has(key), `${node.id}.${key} is not allowed for kind=${node.kind}`);
    }
  }
}

function assertNormalizedYamlPasses(state: BuilderState): void {
  const doc = yaml.load(buildYamlString(state)) as Parameters<typeof normalizeDocument>[0];
  assert.doesNotThrow(() => normalizeDocument(doc));
}

const plainEntry: BuilderConditionGroup = {
  logic: "AND",
  conditions: [
    {
      id: "entry_1",
      left: { type: "price", priceField: "close" },
      operator: "greater_than",
      right: { type: "indicator", indicatorAlias: "trend_ema", indicatorOutput: "value" },
    },
  ],
};

const plainExit: BuilderConditionGroup = {
  logic: "OR",
  conditions: [
    {
      id: "exit_1",
      left: { type: "price", priceField: "close" },
      operator: "less_than",
      right: { type: "indicator", indicatorAlias: "trend_ema", indicatorOutput: "value" },
    },
  ],
};

test("P1-12: 비캔들 조건의 candleScope(보조계열·MTF·closed_offset·literal/$param)가 그래프→단계→YAML 왕복에서 무손실이다", () => {
  const state = makeRoundTripState(
    {
      logic: "AND",
      conditions: [
        {
          id: "entry_scope_literal",
          left: { type: "price", priceField: "close" },
          operator: "greater_than",
          right: { type: "indicator", indicatorAlias: "trend_ema", indicatorOutput: "value" },
          candleScope: {
            seriesTarget: "kospi",
            timeframe: "1d",
            reference: "closed_offset",
            offsetBars: 2,
          },
        },
      ],
    },
    {
      logic: "AND",
      conditions: [
        {
          id: "trade_scope_param",
          left: { type: "price", priceField: "close" },
          operator: "cross_above",
          right: { type: "indicator", indicatorAlias: "trend_ema", indicatorOutput: "value" },
          candleScope: {
            seriesTarget: "kosdaq",
            timeframe: "15m",
            reference: "closed_offset",
            offsetBars: "$offset",
          },
        },
      ],
    },
    {
      logic: "OR",
      conditions: [
        {
          id: "exit_scope_forming",
          left: { type: "price", priceField: "close" },
          operator: "less_than",
          right: { type: "indicator", indicatorAlias: "trend_ema", indicatorOutput: "value" },
          candleScope: {
            seriesTarget: "self",
            timeframe: "1w",
            reference: "forming",
          },
        },
      ],
    },
  );

  const { graph, restored } = roundTripThroughGraph(state);
  const entryNode = graph.nodes.find((node) => node.id === "entry_condition_entry_scope_literal");
  const tradingNode = graph.nodes.find((node) => node.id === "trading_condition_trade_scope_param");
  const exitNode = graph.nodes.find((node) => node.id === "exit_condition_exit_scope_forming");
  assert.equal(entryNode?.data?.series_target, "kospi");
  assert.equal(entryNode?.data?.series_timeframe, "1d");
  assert.equal(entryNode?.data?.candle_reference, "closed_offset");
  assert.equal(entryNode?.data?.candle_offset_bars, 2);
  assert.equal(tradingNode?.data?.series_target, "kosdaq");
  assert.equal(tradingNode?.data?.series_timeframe, "15m");
  assert.equal(tradingNode?.data?.candle_reference, "closed_offset");
  assert.equal(tradingNode?.data?.candle_offset_bars, "$offset");
  assert.equal(exitNode?.data?.series_target, "self");
  assert.equal(exitNode?.data?.series_timeframe, "1w");
  assert.equal(exitNode?.data?.candle_reference, "forming");
  assert.ok(!Object.prototype.hasOwnProperty.call(exitNode?.data ?? {}, "candle_offset_bars"));

  assert.deepEqual(restored.entry.conditions[0].candleScope, state.entry.conditions[0].candleScope);
  assert.deepEqual(restored.trading?.conditions[0].candleScope, state.trading?.conditions[0].candleScope);
  assert.deepEqual(restored.exit.conditions[0].candleScope, state.exit.conditions[0].candleScope);
  assert.equal(buildYamlString(restored), buildYamlString(state));
  assertNodeDataKeysAllowed(graph);
  assertNormalizedYamlPasses(restored);
});

test("P1-12: trading 조건 stageAction(scale_in/out·모든 sizingBasis)이 그래프→단계→YAML 왕복에서 무손실이다", () => {
  const tradingCondition = (id: string, stageAction: NonNullable<BuilderCondition["stageAction"]>): BuilderCondition => ({
    id,
    left: { type: "indicator", indicatorAlias: "trend_ema", indicatorOutput: "value" },
    operator: "greater_than",
    right: { type: "value", value: 0 },
    stageAction,
  });
  const tradingConditions: BuilderCondition[] = [
    tradingCondition("scope_fixed_qty", { type: "scale_in", sizingBasis: "fixed_quantity", value: 3.6 }),
    tradingCondition("scope_holding_pct", { type: "scale_out", sizingBasis: "holding_quantity_pct", value: 25 }),
    tradingCondition("scope_entry_pct", { type: "scale_in", sizingBasis: "entry_quantity_pct", value: 10 }),
    tradingCondition("scope_cash_pct", { type: "scale_out", sizingBasis: "available_cash_pct", value: 50 }),
    tradingCondition("scope_default", { type: "scale_in", sizingBasis: "strategy_default", value: 1 }),
  ];
  const state = makeRoundTripState(
    plainEntry,
    { logic: "AND", conditions: tradingConditions },
    plainExit,
  );

  const { graph, restored } = roundTripThroughGraph(state);
  const actionNode = (id: string) => graph.nodes.find((node) => node.id === id);
  const fixedQty = actionNode("action_trading_scope_fixed_qty");
  assert.equal(fixedQty?.kind, "action");
  assert.equal(fixedQty?.title, "Scale In");
  assert.deepEqual(fixedQty?.data, {
    mode: "action",
    action: "scale_in",
    sizing_basis: "fixed_quantity",
    sizing_value: 3.6,
    size_mode: "quantity",
    size_value: 4,
  });

  const holdingPct = actionNode("action_trading_scope_holding_pct");
  assert.equal(holdingPct?.title, "Scale Out");
  assert.equal(holdingPct?.data?.action, "scale_out");
  assert.equal(holdingPct?.data?.size_mode, "holding_fraction");
  assert.equal(holdingPct?.data?.size_value, 0.25);

  const entryPct = actionNode("action_trading_scope_entry_pct");
  assert.equal(entryPct?.data?.action, "scale_in");
  assert.equal(entryPct?.data?.size_mode, "fraction");
  assert.equal(entryPct?.data?.size_value, 0.1);

  const cashPct = actionNode("action_trading_scope_cash_pct");
  assert.equal(cashPct?.data?.action, "scale_out");
  assert.equal(cashPct?.data?.sizing_basis, "available_cash_pct");
  assert.equal(cashPct?.data?.sizing_value, 50);
  assert.equal(cashPct?.data?.size_mode, undefined);
  assert.equal(cashPct?.data?.size_value, undefined);

  const strategyDefault = actionNode("action_trading_scope_default");
  assert.equal(strategyDefault?.data?.sizing_basis, "strategy_default");
  assert.equal(strategyDefault?.data?.size_mode, undefined);

  assert.ok(graph.edges.some((edge) =>
    edge.id === "edge_trading_condition_scope_fixed_qty_action_trading_scope_fixed_qty" &&
    edge.source === "trading_condition_scope_fixed_qty" &&
    edge.target === "action_trading_scope_fixed_qty" &&
    edge.label === "scale_in" &&
    edge.branch === "true"));
  assert.ok(graph.edges.some((edge) =>
    edge.id === "edge_action_trading_scope_fixed_qty_state" &&
    edge.source === "action_trading_scope_fixed_qty" &&
    edge.target === "state_position" &&
    edge.label === "keep managing" &&
    edge.branch === "default"));
  assert.ok(!graph.edges.some((edge) =>
    edge.branch === "loop" && edge.source.startsWith("action_trading_scope_")));

  assert.deepEqual(restored.trading?.conditions, tradingConditions);
  assert.equal(buildYamlString(restored), buildYamlString(state));
  assertNodeDataKeysAllowed(graph);
  assertNormalizedYamlPasses(restored);
});

test("P1-12: stageAction 없는 기존 조건은 그래프에 action 노드·간선을 추가하지 않는다", () => {
  const state = makeRoundTripState(
    plainEntry,
    {
      logic: "AND",
      conditions: [
        {
          id: "trade_plain",
          left: { type: "price", priceField: "close" },
          operator: "cross_above",
          right: { type: "indicator", indicatorAlias: "trend_ema", indicatorOutput: "value" },
        },
      ],
    },
    plainExit,
  );
  const graph = deriveAlgorithmGraphFromLegacy(state);
  assert.deepEqual(
    graph.nodes.filter((node) => node.kind === "action").map((node) => node.id).sort(),
    ["action_buy", "action_manage", "action_sell"],
  );
  assert.ok(!graph.edges.some((edge) =>
    /^(entry|trading|exit)_condition_/.test(edge.source) && edge.target.startsWith("action_")));
});

test("P1-12: graphToStageBuilder는 원본 모델이 있어도 그래프 action 노드의 stageAction 수정·삭제를 우선 반영한다", () => {
  const condition: BuilderCondition = {
    id: "trade_stage",
    left: { type: "indicator", indicatorAlias: "trend_ema", indicatorOutput: "value" },
    operator: "greater_than",
    right: { type: "value", value: 0 },
    stageAction: { type: "scale_in", sizingBasis: "fixed_quantity", value: 3 },
  };
  const state = makeRoundTripState(
    plainEntry,
    { logic: "AND", conditions: [condition] },
    plainExit,
  );
  const algorithm = createInitialAlgorithmState(state);
  const cloneGraph = (): BuilderAlgorithmGraph => JSON.parse(JSON.stringify(algorithm.graph)) as BuilderAlgorithmGraph;

  const modifiedGraph = cloneGraph();
  const modifiedAction = modifiedGraph.nodes.find((node) => node.id === "action_trading_trade_stage");
  assert.ok(modifiedAction);
  modifiedAction.data = {
    mode: "action",
    action: "scale_out",
    sizing_basis: "holding_quantity_pct",
    sizing_value: 20,
    size_mode: "holding_fraction",
    size_value: 0.2,
  };
  const modified = graphToStageBuilder({
    ...state,
    indicators: [],
    entry: { logic: "AND", conditions: [] },
    trading: undefined,
    exit: { logic: "OR", conditions: [] },
    algorithm: { ...algorithm, graph: modifiedGraph },
  });
  assert.equal(modified.ok, true, modified.ok ? "" : JSON.stringify(modified.reasons));
  if (modified.ok) {
    assert.deepEqual(modified.trading?.conditions[0].stageAction, {
      type: "scale_out",
      sizingBasis: "holding_quantity_pct",
      value: 20,
    });
  }

  const deletedGraph = cloneGraph();
  deletedGraph.nodes = deletedGraph.nodes.filter((node) => node.id !== "action_trading_trade_stage");
  deletedGraph.edges = deletedGraph.edges.filter((edge) => !edge.id.includes("action_trading_trade_stage"));
  const deleted = graphToStageBuilder({
    ...state,
    indicators: [],
    entry: { logic: "AND", conditions: [] },
    trading: undefined,
    exit: { logic: "OR", conditions: [] },
    algorithm: { ...algorithm, graph: deletedGraph },
  });
  assert.equal(deleted.ok, true, deleted.ok ? "" : JSON.stringify(deleted.reasons));
  if (deleted.ok) {
    assert.equal(deleted.trading?.conditions[0].stageAction, undefined);
  }
});
