import assert from "node:assert/strict";
import test from "node:test";

import { DEFAULT_RISK_MANAGEMENT, type BuilderState } from "./builder-types";
import { createInitialAlgorithmState } from "./algorithmGraph";

import { normalizeStopLossBasis, parseYamlToBuilderState } from "./yamlImporter";
import { buildYamlStrategy, buildYamlString } from "./yamlSerializer";

function makeState(): BuilderState {
  const base: Omit<BuilderState, "algorithm"> = {
    metadata: {
      id: "round_trip_intraday",
      name: "Round Trip Intraday",
      description: "Tests YAML serializer round-trip",
      category: "intraday",
      tags: ["intraday", "roundtrip"],
      author: "Codex",
    },
    indicators: [
      {
        id: "recent_extrema_band_1",
        indicatorId: "recent_extrema_band",
        alias: "extrema_1",
        params: {
          lookback: 20,
          anchor_side: "high",
          anchor_percent: 10,
          other_side_mode: "ratio",
          other_side_value: 0.5,
        },
        output: "rebound_level",
      },
      {
        id: "macd_1",
        indicatorId: "macd",
        alias: "macd_1",
        params: {
          fast_period: 12,
          slow_period: 26,
          signal_period: 9,
        },
        output: "macd",
      },
    ],
    entry: {
      logic: "AND" as const,
      conditions: [
        {
          id: "entry_1",
          left: { type: "indicator" as const, indicatorAlias: "extrema_1", indicatorOutput: "rebound_level" },
          operator: "greater_than" as const,
          right: { type: "value" as const, value: 3.5 },
        },
      ],
    },
    exit: {
      logic: "AND" as const,
      conditions: [
        {
          id: "exit_1",
          left: { type: "indicator" as const, indicatorAlias: "macd_1", indicatorOutput: "macd" },
          operator: "cross_below" as const,
          right: { type: "indicator" as const, indicatorAlias: "macd_1", indicatorOutput: "signal" },
        },
      ],
    },
    risk: {
      ...DEFAULT_RISK_MANAGEMENT,
      timeStop: { enabled: true, forceExitAtHhmm: "15:17" },
      entryWindow: {
        enabled: true,
        allowEntryAfterHhmm: "09:12",
        allowEntryBeforeHhmm: "14:18",
        allowOvernight: false,
      },
      trailingStop: { enabled: true, percent: 5, bullPercent: 9, activationProfitPct: 2 },
      profitProtect: { enabled: true, activationProfitPct: 4.5, protectProfitPct: 1.8 },
      regimeGuard: {
        enabled: true,
        bullFloor: 58,
        regimeLookback: 10,
        rsiPeriod: 14,
        trendPeriod: 20,
        bullSellFraction: 0.5,
      },
      maxDailyBuysPerSymbol: 3,
    },
  };

  const algorithm = createInitialAlgorithmState(base);
  algorithm.paramGroups = [
    { id: "trend_shared", title: "추세 공통 입력" },
    { id: "reentry_group", title: "재진입 그룹" },
  ];
  algorithm.runtimeParams = [
    {
      id: "pullback_pct",
      name: "pullback_pct",
      title: "최고가 대비 하락 %",
      type: "number",
      defaultValue: 3,
      runtimeInput: true,
      groupId: "trend_shared",
      min: 0.5,
      max: 20,
      step: 0.5,
    },
    {
      id: "reentry_note",
      name: "reentry_note",
      title: "재진입 노트",
      type: "string",
      defaultValue: "watch rebound",
      runtimeInput: false,
      groupId: "reentry_group",
    },
  ];

  return {
    ...base,
    algorithm,
  };
}

test("buildYamlStrategy emits extended risk schema and preserves string params", () => {
  const yaml = buildYamlStrategy(makeState());

  assert.equal(yaml.strategy.indicators[0]?.params.anchor_side, "high");
  assert.equal(yaml.strategy.indicators[0]?.params.other_side_mode, "ratio");
  assert.equal(yaml.strategy.version, undefined); // U1: do not invent the internal strategy version.
  assert.equal(yaml.strategy.builder_mode, "stage_builder");
  assert.equal(Array.isArray(yaml.strategy.param_groups), true);
  assert.equal(yaml.strategy.graph?.entrypoints?.[0]?.trigger, "bar_close");
  assert.equal(yaml.strategy.params?.pullback_pct?.default, 3);
  assert.equal(yaml.strategy.state?.variables.length, 3);
  assert.equal(yaml.strategy.entry.conditions[0]?.compare_to, 3.5);
  assert.equal(yaml.strategy.trading, undefined);
  assert.equal(yaml.strategy.exit.conditions[0]?.compare_output, "signal");
  assert.equal(yaml.risk.time_stop?.force_exit_at_hhmm, "15:17");
  assert.equal(yaml.risk.entry_window?.allow_entry_after_hhmm, "09:12");
  assert.equal(yaml.risk.entry_window?.allow_overnight, false);
  assert.equal(yaml.version, "1.2");
  assert.deepEqual(yaml.risk.trailing_stop, { enabled: true, percent: 5, bull_percent: 9, activation_profit_pct: 2 });
  assert.deepEqual(yaml.risk.profit_protect, { enabled: true, activation_profit_pct: 4.5, protect_profit_pct: 1.8 });
  assert.deepEqual(yaml.risk.regime_guard, {
    enabled: true, bull_floor: 58, regime_lookback: 10, rsi_period: 14, trend_period: 20, bull_sell_fraction: 0.5,
  });
  assert.equal(yaml.risk.max_daily_buys_per_symbol, 3);
  assert.equal(yaml.ui?.canvas?.zoom, 0.92);
});

test("buildYamlString round-trips extended risk schema through importer", () => {
  const yamlString = buildYamlString(makeState());
  const { state, warnings } = parseYamlToBuilderState(yamlString);

  assert.deepEqual(warnings, []);
  assert.equal(state.indicators[0]?.params.anchor_side, "high");
  assert.equal(state.indicators[0]?.params.other_side_mode, "ratio");
  assert.equal(state.algorithm.paramGroups.length, 2);
  assert.equal(state.algorithm.runtimeParams.length, 2);
  assert.ok(state.algorithm.graph.nodes.length > 0);
  assert.equal(state.trading?.conditions.length ?? 0, 0);
  assert.equal(
    state.algorithm.graph.nodes.some((node) => node.id === "condition_trading_group"),
    false,
  );
  assert.equal(state.algorithm.canvas.zoom, 0.92);
  assert.equal(state.entry.conditions[0]?.right.type, "value");
  assert.equal(state.entry.conditions[0]?.right.value, 3.5);
  assert.equal(state.exit.conditions[0]?.right.type, "indicator");
  assert.equal(state.exit.conditions[0]?.right.indicatorAlias, "macd_1");
  assert.equal(state.exit.conditions[0]?.right.indicatorOutput, "signal");
  assert.equal(state.risk.timeStop.enabled, true);
  assert.equal(state.risk.timeStop.forceExitAtHhmm, "15:17");
  assert.equal(state.risk.entryWindow.enabled, true);
  assert.equal(state.risk.entryWindow.allowEntryAfterHhmm, "09:12");
  assert.equal(state.risk.entryWindow.allowEntryBeforeHhmm, "14:18");
  assert.equal(state.risk.entryWindow.allowOvernight, false);
  const original = makeState().risk;
  assert.deepEqual(
    [state.risk.trailingStop, state.risk.profitProtect, state.risk.regimeGuard, state.risk.maxDailyBuysPerSymbol],
    [{ ...original.trailingStop, basis: undefined }, original.profitProtect, original.regimeGuard, original.maxDailyBuysPerSymbol],
  );
});

test("beta benchmark target survives the YAML round trip", () => {
  const original = makeState();
  original.indicators.push({
    id: "beta_1",
    indicatorId: "beta",
    alias: "beta_1",
    params: { period: 30 },
    output: "value",
    benchmarkTarget: "kospi200",
  });

  const yamlString = buildYamlString(original);
  const { state, warnings } = parseYamlToBuilderState(yamlString);

  assert.deepEqual(warnings, []);
  assert.match(yamlString, /benchmark_target: kospi200/);
  assert.equal(
    state.indicators.find((indicator) => indicator.alias === "beta_1")?.benchmarkTarget,
    "kospi200",
  );
});

test("평가 시점 6종 중 복수 선택이 YAML 저장·가져오기에서 순서대로 보존된다", () => {
  const state = makeState();
  state.algorithm.graph.entryTrigger = "bar_close";
  state.algorithm.graph.entrypoints = [
    { id: "trigger_bar_close", trigger: "bar_close" },
    { id: "trigger_order_fill", trigger: "order_fill" },
    { id: "trigger_position_closed", trigger: "position_closed" },
  ];
  state.algorithm.graph.nodes.push(
    {
      id: "trigger_order_fill",
      kind: "trigger",
      title: "Order Fill",
      position: { x: 60, y: 360 },
      data: { trigger: "order_fill" },
    },
    {
      id: "trigger_position_closed",
      kind: "trigger",
      title: "Position Closed",
      position: { x: 60, y: 470 },
      data: { trigger: "position_closed" },
    },
  );

  const restored = parseYamlToBuilderState(buildYamlString(state)).state;
  assert.deepEqual(restored.algorithm.graph.entrypoints, state.algorithm.graph.entrypoints);
  assert.equal(restored.algorithm.graph.entryTrigger, "bar_close");
});

test("체결 사건 조건의 숫자·문자 필드가 일반 빌더 YAML을 왕복한다", () => {
  const state = makeState();
  state.algorithm.graph.entrypoints = [
    { id: "trigger_order_fill", trigger: "order_fill" },
  ];
  state.algorithm.graph.entryTrigger = "order_fill";
  state.entry.conditions = [
    {
      id: "sell_fill",
      left: { type: "event", eventField: "side" },
      operator: "equals",
      right: { type: "value", value: "SELL" },
    },
    {
      id: "fill_qty",
      left: { type: "event", eventField: "fill_qty" },
      operator: "greater_equal",
      right: { type: "value", value: 2 },
    },
  ];

  const yamlObject = buildYamlStrategy(state);
  assert.equal(yamlObject.strategy.entry.conditions[0]?.indicator, "event.side");
  assert.equal(yamlObject.strategy.entry.conditions[0]?.compare_to, "SELL");
  assert.equal(yamlObject.strategy.entry.conditions[1]?.indicator, "event.fill_qty");

  const restored = parseYamlToBuilderState(buildYamlString(state)).state;
  assert.deepEqual(restored.entry.conditions[0]?.left, {
    type: "event",
    eventField: "side",
  });
  assert.deepEqual(restored.entry.conditions[0]?.right, {
    type: "value",
    value: "SELL",
  });
  assert.deepEqual(restored.entry.conditions[1]?.left, {
    type: "event",
    eventField: "fill_qty",
  });
});

// ============================================================
// 진입 크기 · 손절 기준 왕복
//
// 여기서 잡는 회귀는 **조용한 유실**이다. 임포터가 필드를 안 읽으면 사용자가
// 만든 설정이 "열었다 저장" 한 번에 사라진다 — 화면상으로는 아무 일도 없다.
// ============================================================

test("진입 크기: 비율 설정이 YAML 을 왕복해도 살아남는다", () => {
  const state = makeState();
  state.positionSizing = {
    enabled: true,
    basis: "cash_pct",
    value: 40,
    fixedCash: null,
  };
  const yamlObject = buildYamlStrategy(state);
  assert.equal(yamlObject.strategy.position_sizing?.basis, "cash_pct");
  assert.equal(yamlObject.strategy.position_sizing?.value, 40);

  const back = parseYamlToBuilderState(buildYamlString(state));
  assert.equal(back.state.positionSizing?.enabled, true);
  assert.equal(back.state.positionSizing?.basis, "cash_pct");
  assert.equal(back.state.positionSizing?.value, 40);
});

test("진입 크기: 금액이 비율을 이기고, 왕복 후에도 금액으로 남는다", () => {
  const state = makeState();
  state.positionSizing = {
    enabled: true,
    basis: "equity_pct",
    value: 30,
    fixedCash: 2_000_000,
  };
  const yamlObject = buildYamlStrategy(state);
  // 두 엔진 중 한쪽이 필드 하나를 못 읽어도 같은 수량이 나오도록 둘 다 적는다.
  assert.equal(yamlObject.strategy.position_sizing?.basis, "fixed_cash");
  assert.equal(yamlObject.strategy.position_sizing?.value, 2_000_000);
  assert.equal(yamlObject.strategy.position_sizing?.fixed_cash, 2_000_000);

  const back = parseYamlToBuilderState(buildYamlString(state));
  assert.equal(back.state.positionSizing?.fixedCash, 2_000_000);
});

test("진입 크기: 꺼져 있으면 YAML 에 키가 아예 없다", () => {
  const state = makeState();
  state.positionSizing = {
    enabled: false,
    basis: "equity_pct",
    value: 30,
    fixedCash: null,
  };
  assert.equal(buildYamlStrategy(state).strategy.position_sizing, undefined);
});

test("손절 기준: entry_pct 는 키를 안 적는다(기존 파일과 바이트 동일)", () => {
  const state = makeState();
  state.risk.stopLoss = { enabled: true, percent: 5, basis: "entry_pct" };
  const stopLoss = buildYamlStrategy(state).risk?.stop_loss;
  assert.equal(stopLoss?.percent, 5);
  assert.equal(stopLoss?.basis, undefined);
});

test("손절 기준: equity_pct 는 적히고 왕복한다", () => {
  const state = makeState();
  state.risk.stopLoss = { enabled: true, percent: 2, basis: "equity_pct" };
  const yamlObject = buildYamlStrategy(state);
  assert.equal(yamlObject.risk?.stop_loss?.basis, "equity_pct");

  const back = parseYamlToBuilderState(buildYamlString(state));
  assert.equal(back.state.risk.stopLoss.basis, "equity_pct");
});

test("손절 기준: 별칭은 Rust 와 같게 정규화하고 생략만 기본값, 오타는 거절한다", () => {
  assert.equal(normalizeStopLossBasis("capital_pct"), "equity_pct");
  assert.equal(normalizeStopLossBasis("account_pct"), "equity_pct");
  assert.throws(() => normalizeStopLossBasis("moon_phase"), /RISK_FIELD_INVALID: risk\.stop_loss\.basis/);
  assert.equal(normalizeStopLossBasis(undefined), "entry_pct");
});


test("본전이동: YAML 왕복에서 살아남는다 (종전엔 임포터가 통째로 버렸다)", () => {
  const state = makeState();
  state.risk.breakEven = { enabled: true, percent: 1.5 };
  const yamlObject = buildYamlStrategy(state);
  assert.equal(yamlObject.risk?.break_even?.enabled, true);
  assert.equal(yamlObject.risk?.break_even?.percent, 1.5);

  const back = parseYamlToBuilderState(buildYamlString(state));
  assert.equal(back.state.risk.breakEven.enabled, true);
  assert.equal(back.state.risk.breakEven.percent, 1.5);
});

test("본전이동: 꺼져 있으면 YAML 에 키가 없다", () => {
  const state = makeState();
  state.risk.breakEven = { enabled: false, percent: 1.5 };
  assert.equal(buildYamlStrategy(state).risk?.break_even, undefined);
});

test("연산자 not_equal·breaks 가 YAML 을 왕복한다", () => {
  for (const operator of ["not_equal", "breaks"] as const) {
    const state = makeState();
    state.entry.conditions[0] = { ...state.entry.conditions[0]!, operator };
    const yamlObject = buildYamlStrategy(state);
    assert.equal(yamlObject.strategy.entry.conditions[0]?.operator, operator);
    const back = parseYamlToBuilderState(buildYamlString(state));
    assert.equal(back.state.entry.conditions[0]?.operator, operator);
  }
});

test("오른쪽 값 보정(× ÷ + -)이 YAML 을 왕복하고, 없음이면 키가 없다", () => {
  for (const [compareOperation, compareScalar] of [["mul", 1.5], ["div", 2], ["add", 3], ["sub", 0.5]] as const) {
    const state = makeState();
    state.entry.conditions[0] = { ...state.entry.conditions[0]!, compareOperation, compareScalar };
    const back = parseYamlToBuilderState(buildYamlString(state));
    assert.equal(back.state.entry.conditions[0]?.compareOperation, compareOperation);
    assert.equal(back.state.entry.conditions[0]?.compareScalar, compareScalar);
  }
  const plain = buildYamlStrategy(makeState()).strategy.entry.conditions[0] as Record<string, unknown>;
  assert.equal(plain.compare_operation, undefined);
  assert.equal(plain.compare_scalar, undefined);
});

test("0으로 나누는 보정은 가져오기에서 거부된다", () => {
  const state = makeState();
  state.entry.conditions[0] = { ...state.entry.conditions[0]!, compareOperation: "div", compareScalar: 0 };
  assert.throws(() => parseYamlToBuilderState(buildYamlString(state)), /COMPARE_DIV_ZERO/);
});

test("risk.max_position_size 와 watch_bot 실행 설정이 YAML 을 왕복한다", () => {
  const state = makeState();
  state.maxPositionSize = 0.35;
  state.signalTimeframe = "5m";
  state.watchBot = {
    signal_timeframe: "5m",
    execution_costs: { commission_rate_pct: 0.015, tax_rate_pct: 0.18, slippage_rate_pct: 0.05 },
  };
  const yamlObject = buildYamlStrategy(state);
  assert.equal(yamlObject.risk.max_position_size, 0.35);
  const back = parseYamlToBuilderState(buildYamlString(state));
  assert.equal(back.state.maxPositionSize, 0.35);
  assert.equal(back.state.signalTimeframe, "5m");
  assert.deepEqual(back.state.watchBot?.execution_costs, { commission_rate_pct: 0.015, tax_rate_pct: 0.18, slippage_rate_pct: 0.05 });

  const off = parseYamlToBuilderState(buildYamlString(makeState()));
  assert.equal(off.state.maxPositionSize, undefined);
});
