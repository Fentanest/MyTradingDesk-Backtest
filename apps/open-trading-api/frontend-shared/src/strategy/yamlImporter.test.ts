import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import yaml from "js-yaml";

import { builderYamlErrorText, parseYamlToBuilderState } from "./yamlImporter";

const CURRENT_DIR = path.dirname(fileURLToPath(import.meta.url));
const BACKTESTER_TEMPLATES_DIR = [
  path.resolve(process.cwd(), "../templates"),
  path.resolve(process.cwd(), "../../backtester/templates"),
].find((dir) => fs.existsSync(dir)) ?? path.resolve(process.cwd(), "../templates");

test("parseYamlToBuilderState preserves strategy param references and extended risk fields", () => {
  const yaml = `
version: "1.0"
metadata:
  name: "Intraday Import Test"
  description: "Tests string/number param import and explicit risk fields"
  author: "Codex"
  tags: ["intraday", "test"]
strategy:
  id: "intraday_import_test"
  category: "intraday"
  params:
    lookback:
      type: int
      default: 20
    anchor_side:
      type: string
      default: high
    entry_threshold:
      type: float
      default: 3.5
  indicators:
    - id: recent_extrema_band
      alias: extrema
      params:
        lookback: $lookback
        anchor_side: $anchor_side
        anchor_percent: 10
        other_side_mode: ratio
        other_side_value: 0.5
      output: rebound_level
  entry:
    logic: AND
    conditions:
      - indicator: extrema
        output: rebound_level
        operator: greater_than
        compare_to: $entry_threshold
  exit:
    logic: AND
    conditions:
      - indicator: close
        operator: less_than
        compare_to: open
risk:
  time_stop:
    enabled: true
    force_exit_at_hhmm: "15:15"
  entry_window:
    enabled: true
    allow_entry_after_hhmm: "09:05"
    allow_entry_before_hhmm: "14:20"
    allow_overnight: false
  trailing_stop:
    enabled: true
    percent: 4
    bull_percent: 7
  profit_protect:
    enabled: true
    activation_profit_pct: 5
    protect_profit_pct: 2
  regime_guard:
    enabled: true
    bull_floor: 60
    regime_lookback: 5
    rsi_period: 9
    trend_period: 21
  max_daily_buys_per_symbol: 2
`;

  const { state, warnings } = parseYamlToBuilderState(yaml);

  assert.deepEqual(warnings, []);
  assert.equal(state.indicators.length, 1);
  assert.equal(state.indicators[0]?.params.lookback, "$lookback");
  assert.equal(state.indicators[0]?.params.anchor_side, "$anchor_side");
  assert.equal(state.entry.conditions[0]?.right.type, "value");
  assert.equal(state.entry.conditions[0]?.right.value, "$entry_threshold");
  assert.equal(state.exit.conditions[0]?.left.type, "price");
  assert.equal(state.exit.conditions[0]?.right.type, "price");
  assert.equal(state.risk.timeStop.enabled, true);
  assert.equal(state.risk.timeStop.forceExitAtHhmm, "15:15");
  assert.equal(state.risk.entryWindow.enabled, true);
  assert.equal(state.risk.entryWindow.allowEntryAfterHhmm, "09:05");
  assert.equal(state.risk.entryWindow.allowEntryBeforeHhmm, "14:20");
  assert.equal(state.risk.entryWindow.allowOvernight, false);
  assert.deepEqual(state.risk.trailingStop, { basis: undefined, enabled: true, percent: 4, bullPercent: 7, activationProfitPct: null });
  assert.deepEqual(state.risk.profitProtect, { enabled: true, activationProfitPct: 5, protectProfitPct: 2 });
  assert.deepEqual(state.risk.regimeGuard, {
    enabled: true, bullFloor: 60, regimeLookback: 5, rsiPeriod: 9, trendPeriod: 21, bullSellFraction: null,
  });
  assert.equal(state.risk.maxDailyBuysPerSymbol, 2);
});

test("parseYamlToBuilderState restores watch_bot time window fallbacks", () => {
  const yaml = `
version: "1.0"
metadata:
  name: "Intraday Watch Bot Fallback Test"
  description: "Tests watch_bot and indicator-driven risk restoration"
  author: "Codex"
  tags: ["intraday", "watch-bot", "fallback"]
strategy:
  id: "intraday_watchbot_fallback_test"
  category: "intraday"
  indicators:
    - id: time_window_guard
      alias: session_gate
      params:
        allow_entry_after_hhmm: 930
        allow_entry_before_hhmm: 1400
        force_exit_at_hhmm: 1510
        allow_overnight: 0
      output: allow_entry
    - id: adaptive_exit
      alias: adaptive
      params:
        activation_profit_pct: 4.2
        base_trail_pct: 1.8
        bull_trail_pct: 3.1
        bull_floor: 57
        overheat_rsi: 78
      output: trail_level
  entry:
    logic: AND
    conditions:
      - indicator: session_gate
        output: allow_entry
        operator: equals
        compare_to: 1
  exit:
    logic: AND
    conditions:
      - indicator: adaptive
        output: allow_exit
        operator: equals
        compare_to: 1
watch_bot:
  signal_timeframe: "15m"
  time_window:
    allow_entry_after_hhmm: "09:10"
    allow_entry_before_hhmm: "14:10"
    force_exit_at_hhmm: "15:18"
    allow_overnight: false
  note: "Fallback restoration"
`;

  const { state, warnings } = parseYamlToBuilderState(yaml);

  assert.deepEqual(warnings, []);
  assert.equal(state.risk.timeStop.enabled, false);
  assert.equal(state.risk.timeStop.forceExitAtHhmm, "15:18");
  assert.equal(state.risk.entryWindow.enabled, false);
  assert.equal(state.risk.entryWindow.allowEntryAfterHhmm, "09:10");
  assert.equal(state.risk.entryWindow.allowEntryBeforeHhmm, "14:10");
  assert.equal(state.risk.entryWindow.allowOvernight, false);
  // adaptive_exit 지표 매개변수(bull_floor 57)는 위험 카드로 새지 않는다(계획 R1, 검수 N1).
  assert.equal(state.risk.regimeGuard.enabled, false);
  assert.equal(state.risk.regimeGuard.bullFloor, 42);
});

test("parseYamlToBuilderState accepts doc-style param_groups map, $params references, entrypoints, and ui.canvas.positions", () => {
  const yaml = `
version: "1.0"
metadata:
  name: "Doc Shape Import"
  description: "Doc-compatible graph yaml import"
  author: "Codex"
  tags: ["graph", "doc"]
strategy:
  id: "doc_shape_import"
  category: "intraday"
  param_groups:
    trend_shared:
      title: 추세 공통 입력
      description: 공통 추세 파라미터
  params:
    ema_period:
      type: number
      default: 20
      runtime_input: true
      group: trend_shared
  graph:
    entrypoints:
      - id: on_bar_close
        trigger: bar_close
    nodes:
      - id: on_bar_close
        kind: trigger
        title: On Bar Close
        position: { x: 0, y: 0 }
        data:
          mode: trigger
          trigger: bar_close
      - id: trend_ema
        kind: indicator
        title: Trend EMA
        position: { x: 10, y: 20 }
        data:
          mode: indicator
          indicator_id: ema
          alias: trend_ema
          params:
            period: "$params.ema_period"
          output: value
    edges: []
  indicators:
    - id: ema
      alias: trend_ema
      params:
        period: "$params.ema_period"
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: trend_ema
  trading:
    logic: OR
    conditions:
      - indicator: trend_ema
        operator: greater_than
        compare_to: 0
  exit:
    logic: AND
    conditions:
      - indicator: close
        operator: less_than
        compare_to: trend_ema
ui:
  canvas:
    x: 14
    y: -8
    zoom: 0.77
    positions:
      trend_ema: { x: 320, y: 180 }
`;

  const { state, warnings } = parseYamlToBuilderState(yaml);

  assert.deepEqual(warnings, []);
  assert.equal(state.algorithm.paramGroups.length, 1);
  assert.equal(state.algorithm.paramGroups[0]?.id, "trend_shared");
  assert.equal(state.algorithm.runtimeParams[0]?.groupId, "trend_shared");
  assert.equal(state.indicators[0]?.params.period, "$params.ema_period");
  assert.equal(state.trading?.logic, "OR");
  assert.equal(state.trading?.conditions.length, 1);
  assert.equal(state.algorithm.graph.entryTrigger, "bar_close");
  assert.equal(state.algorithm.graph.nodes.find((node) => node.id === "trend_ema")?.position.x, 320);
  assert.equal(state.algorithm.graph.nodes.some((node) => node.id === "condition_trading_group"), false); // U1: imported graph declarations are not synthesized.
  assert.equal(state.algorithm.canvas.zoom, 0.77);
});

test("parseYamlToBuilderState restores legacy value fields, indicator_output, and empty graph saves", () => {
  const yaml = `
version: "1.0"
metadata:
  name: "Legacy Compatible Import"
  description: "Restores older strategy-builder saves without splitting strategy meaning"
  author: "Codex"
  tags: ["legacy", "compat"]
strategy:
  id: "legacy_compatible_import"
  category: "intraday"
  version: 2
  builder_mode: algorithm_graph
  graph:
    entry_trigger: bar_close
    nodes: []
    edges: []
  indicators:
    - id: time_window_guard
      alias: session_gate
      params:
        allow_entry_after_hhmm: 915
        allow_entry_before_hhmm: 1420
        force_exit_at_hhmm: 1510
        allow_overnight: 0
      output: allow_entry
    - id: ema
      alias: trend_ema
      params:
        period: 20
  entry:
    logic: AND
    conditions:
      - indicator: session_gate
        indicator_output: allow_entry
        operator: greater_than
        value: 0.5
      - indicator: close
        operator: greater_than
        compare_to: trend_ema
  exit:
    logic: AND
    conditions:
      - indicator: session_gate
        indicator_output: force_exit
        operator: greater_than
        value: 0.5
`;

  const { state, warnings } = parseYamlToBuilderState(yaml);

  assert.deepEqual(warnings, []);
  assert.equal(state.entry.conditions[0]?.left.indicatorOutput, "allow_entry");
  assert.equal(state.entry.conditions[0]?.right.type, "value");
  assert.equal(state.entry.conditions[0]?.right.value, 0.5);
  assert.equal(state.exit.conditions[0]?.left.indicatorOutput, "force_exit");
  assert.ok(state.algorithm.graph.nodes.length > 0);
  assert.ok(state.algorithm.graph.nodes.some((node) => node.kind === "indicator"));
  assert.ok(state.algorithm.graph.nodes.some((node) => node.kind === "condition"));
});

test("original open-trading-api presets restore stage values when selected", () => {
  const readPreset = (name: string) =>
    parseYamlToBuilderState(
      fs.readFileSync(
        path.join(BACKTESTER_TEMPLATES_DIR, `${name}.kis.yaml`),
        "utf-8",
      ),
    ).state;

  const momentum = readPreset("momentum");
  assert.equal(momentum.entry.conditions[0]?.right.type, "value");
  assert.equal(momentum.entry.conditions[0]?.right.value, "$threshold");
  assert.equal(momentum.exit.conditions[0]?.right.type, "value");
  assert.equal(momentum.exit.conditions[0]?.right.value, 0);

  const strongClose = readPreset("strong_close");
  assert.equal(strongClose.entry.conditions[0]?.right.type, "value");
  assert.equal(strongClose.entry.conditions[0]?.right.value, "$min_close_ratio");
  assert.equal(strongClose.exit.conditions[0]?.right.value, 0.2);

  const trendFilter = readPreset("trend_filter_signal");
  assert.equal(trendFilter.entry.conditions.length, 2);
  assert.equal(trendFilter.entry.conditions[0]?.right.type, "indicator");
  assert.equal(trendFilter.entry.conditions[0]?.right.indicatorAlias, "trend");
  assert.equal(trendFilter.entry.conditions[1]?.right.type, "value");
  assert.equal(trendFilter.entry.conditions[1]?.right.value, 0);
});

test("all curated preset YAML files import into BuilderState without warnings", () => {
  const templateFiles = fs
    .readdirSync(BACKTESTER_TEMPLATES_DIR, { withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name.endsWith(".kis.yaml"))
    .map((entry) => path.join(BACKTESTER_TEMPLATES_DIR, entry.name));

  assert.ok(templateFiles.length > 0, "curated preset templates should exist");

  for (const filePath of templateFiles) {
    const yamlText = fs.readFileSync(filePath, "utf-8");
    const raw = (yaml.load(yamlText) as Record<string, unknown> | null) ?? {};
    const strategy = (raw.strategy as Record<string, unknown> | undefined) ?? {};
    const watchBot = (raw.watch_bot as Record<string, unknown> | undefined) ?? {};
    const timeWindow = (watchBot.time_window as Record<string, unknown> | undefined) ?? {};
    const rawIndicators = Array.isArray(strategy.indicators) ? strategy.indicators : [];
    const indicatorIds = rawIndicators
      .map((indicator) => ((indicator as Record<string, unknown> | undefined)?.id as string | undefined) ?? "")
      .filter(Boolean);
    const builderMode = typeof strategy.builder_mode === "string" ? strategy.builder_mode : "";

    const { state, warnings } = parseYamlToBuilderState(yamlText);
    const templateName = path.basename(filePath);

    assert.deepEqual(warnings, [], `${templateName}: importer warnings should be empty`);
    assert.ok(state.metadata.id, `${templateName}: metadata.id should exist`);
    assert.ok(state.metadata.name, `${templateName}: metadata.name should exist`);
    assert.ok(
      state.algorithm.graph.nodes.length > 0,
      `${templateName}: algorithm drawing graph should be restorable`,
    );
    if (builderMode === "algorithm_graph") {
      assert.ok(
        state.algorithm.graph.nodes.some((node) => node.kind === "action"),
        `${templateName}: graph preset should contain action nodes`,
      );
    } else {
      assert.ok(state.entry.conditions.length > 0, `${templateName}: entry conditions should exist`);
      // 청산은 명시적 exit 조건 또는 risk 기반(손절/익절/트레일링)이면 유효하다.
      // surge_breakout_breakeven_1m 처럼 breakeven/trailing 스톱이 청산의 전부인
      // 프리셋은 exit 블록이 없는 것이 설계 의도다(임포터는 risk를 그대로 매핑).
      const hasRiskExit =
        state.risk.stopLoss.enabled ||
        state.risk.takeProfit.enabled ||
        state.risk.trailingStop.enabled;
      assert.ok(
        state.exit.conditions.length > 0 || hasRiskExit,
        `${templateName}: exit conditions or a risk-based exit (stop/take-profit/trailing) should exist`,
      );
    }

    if (watchBot.time_window) {
      assert.deepEqual(state.watchBot?.time_window, timeWindow, `${templateName}: watch_bot declaration survives`);
      assert.equal(
        state.risk.entryWindow.allowOvernight,
        Boolean(timeWindow.allow_overnight),
        `${templateName}: allowOvernight should mirror watch_bot.time_window`,
      );
      if (typeof timeWindow.force_exit_at_hhmm === "string" && timeWindow.force_exit_at_hhmm.trim()) {
        assert.equal(state.watchBot?.time_window?.force_exit_at_hhmm, timeWindow.force_exit_at_hhmm);
      }
    }

    if (indicatorIds.includes("time_window_guard")) {
      assert.ok(state.indicators.some((item) => item.indicatorId === "time_window_guard"), `${templateName}: session gate declaration survives`);
    }
    if (indicatorIds.includes("adaptive_exit")) {
      assert.ok(state.indicators.some((item) => item.indicatorId === "adaptive_exit"), `${templateName}: adaptive indicator declaration survives`);
    }
  }
});

test("SW-INT2-F2 N3: YAML 문법 오류는 줄 번호를 남기고 한국어 검사 문구는 그대로 쓴다", () => {
  let thrown: unknown;
  try { parseYamlToBuilderState("metadata:\n  name: a\n strategy: [\n"); } catch (error) { thrown = error; }
  assert.match(builderYamlErrorText(thrown, "YAML 형식 오류"), /^YAML 형식 오류 \(\d+행\)$/);
  assert.equal(builderYamlErrorText(new Error("strategy 섹션이 필요합니다"), "YAML 형식 오류"), "strategy 섹션이 필요합니다");
  assert.equal(builderYamlErrorText(new Error("bad indentation"), "YAML 형식 오류"), "YAML 형식 오류");
});
