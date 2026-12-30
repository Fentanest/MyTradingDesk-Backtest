import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import assert from "node:assert/strict";
import yaml from "js-yaml";
import {
  DEFAULT_RISK_MANAGEMENT,
  type BuilderCondition,
  type ConditionOperand,
  type ConditionOperator,
} from "../strategy/builder-types";
import { CANDLESTICK_IDS, INDICATORS } from "../strategy/constants";
import { canonicalizeHhmm, humanizeServerValidationError, humanizeYamlBuildError, isValidOrEmptyHhmm } from "../strategy/yamlNormalization";
import { stageActionNodeData } from "../strategy/algorithmGraph";
import { buildYamlStrategy } from "../strategy/yamlSerializer";
import { riskManagementErrors } from "../strategy/riskValidation";
import { applyOperatorChange } from "./boolean-brackets";
import { setStopLossBasis, setTakeProfitBasis, setTrailingBasis, toggleVolatilityTarget } from "./risk-sizing-helpers";
import {
  addExpressionConditionNode,
  addStateVariable,
  buildYamlString,
  cloneStrategyWithNewId,
  createIndicatorInstance,
  createStarterState,
  detectFlowFeatures,
  editFlowDocument,
  findIngredientUsages,
  hasUnmergeableForeignGraph,
  isIntegerIndicatorParam,
  parseYamlToBuilderState,
  removeElseIfBranch,
  removeGraphNode,
  removeIngredientWithUsages,
  removeStateVariableWrite,
  sanitizeStateVariableName,
  setTriggerSelection,
  summarizeFlowIntent,
  syncBuilderModeAndGraph,
  upsertElseIfBranch,
  upsertStateVariableWrite,
  validateGraphIntegrity,
} from "./flow-model";

test("auto serialization upgrades to algorithm_graph and downgrades cleanly when graph-only features are removed", () => {
  let state = createStarterState("trend", []);
  assert.equal(state.algorithm.builderMode, "stage_builder");

  // Adding state variable write upgrades automatically
  state = addStateVariable(state, "streak", "number", 0);
  state = upsertStateVariableWrite(state, "entry", "streak", "1");
  assert.equal(state.algorithm.builderMode, "algorithm_graph");
  assert.equal(detectFlowFeatures(state).requiresGraphMode, true);

  // Adding ELSE IF & expression node keeps algorithm_graph
  state = upsertElseIfBranch(state, "entry", "b1", "rsi14 < 30", "buy");
  state = addExpressionConditionNode(state, "exit", "position.pnl_pct >= 10");
  assert.equal(detectFlowFeatures(state).elseIfNodes.length, 1);
  assert.equal(detectFlowFeatures(state).expressionNodes.length, 1);

  // Every node's data keys MUST stay within Rust parser_normalization.rs allowlist
  const allowlist: Record<string, Set<string>> = {
    trigger: new Set(["mode", "trigger", "open", "close"]),
    indicator: new Set(["mode", "alias", "indicator_id", "params", "output", "benchmark_target", "series_target", "series_timeframe", "candle_reference", "candle_offset_bars", "param_group"]),
    condition: new Set(["mode", "expression", "operator", "compare_scalar", "compare_operation", "logic", "condition_count", "series_target", "series_timeframe", "candle_reference", "candle_offset_bars", "left_type", "left_value", "left_price_field", "left_indicator_alias", "left_output", "left_fundamental_field", "left_session_field", "left_event_field", "left_series_target", "left_series_timeframe", "right_type", "right_value", "right_price_field", "right_indicator_alias", "right_output", "right_fundamental_field", "right_session_field", "right_event_field", "right_series_target", "right_series_timeframe", "left_calendar_field", "right_calendar_field", "low_type", "low_value", "low_price_field", "low_indicator_alias", "low_output", "low_fundamental_field", "low_session_field", "low_event_field", "low_series_target", "low_series_timeframe", "low_calendar_field", "high_type", "high_value", "high_price_field", "high_indicator_alias", "high_output", "high_fundamental_field", "high_session_field", "high_event_field", "high_series_target", "high_series_timeframe", "high_calendar_field", "negate", "temporal_kind", "temporal_bars", "lookback_bars", "slope_bars"]),
    state: new Set(["state_action", "variable", "write_expression", "write_mode", "state"]),
    action: new Set(["mode", "action", "size_mode", "size_value", "sizing_basis", "sizing_value"]),
    risk: new Set(["rule", "anchor", "max_bars", "after", "before"]),
    flow: new Set(["flow", "position_states", "position_state", "bars"]),
  };
  for (const node of state.algorithm.graph.nodes) {
    const allowed = allowlist[node.kind];
    assert.ok(allowed, `unexpected kind ${node.kind}`);
    for (const key of Object.keys(node.data ?? {})) {
      assert.ok(allowed.has(key), `node ${node.id} (${node.kind}) has disallowed data key ${key}`);
    }
  }
  const elseNode = state.algorithm.graph.nodes.find((n) => n.id.startsWith("else_cond_"));
  assert.equal(elseNode?.kind, "condition");
  assert.equal(elseNode?.data?.expression, "rsi14 < 30");
  assert.ok(state.algorithm.graph.nodes.some((n) => n.id.startsWith("else_act_")));

  // Removing all graph-only constructs downgrades back to stage_builder
  const features = detectFlowFeatures(state);
  for (const n of features.stateUpdateNodes) state = removeStateVariableWrite(state, n.id);
  for (const n of features.elseIfNodes) state = removeElseIfBranch(state, n.id);
  for (const n of features.expressionNodes) state = removeGraphNode(state, n.id);
  assert.equal(state.algorithm.builderMode, "stage_builder");
  assert.equal(state.algorithm.graph.nodes.some((n) => n.id.startsWith("else_act_")), false);
});

test("starter YAML round-trips and editFlowDocument preserves ui.canvas metadata", () => {
  const starter = createStarterState("mean_reversion", []);
  const seedDoc = yaml.load(buildYamlString(starter)) as Record<string, unknown>;
  seedDoc.ui = { canvas: { x: 42, y: 88, zoom: 1.25 } };
  const original = yaml.dump(seedDoc, { noRefs: true, lineWidth: -1 });
  const parsed = parseYamlToBuilderState(original);
  assert.deepEqual(parsed.validationErrors, []);

  const updated = {
    ...parsed.state,
    metadata: { ...parsed.state.metadata, name: "캔버스 보존 수정" },
  };
  const nextYaml = editFlowDocument(original, parsed.state, updated);
  const reloaded = yaml.load(nextYaml) as { metadata: { name: string }; ui: { canvas: { x: number; y: number; zoom: number } } };
  assert.equal(reloaded.metadata.name, "캔버스 보존 수정");
  assert.deepEqual(reloaded.ui.canvas, { x: 42, y: 88, zoom: 1.25 });

  // Starter clone generates unique ID and Korean copy name
  const trend = createStarterState("trend", []);
  const copy = cloneStrategyWithNewId(trend, [trend.metadata.id]);
  assert.notEqual(copy.metadata.id, trend.metadata.id);
  assert.ok(copy.metadata.name.includes("복사본"));
  assert.ok(buildYamlString(copy).includes(copy.metadata.id));
  assert.ok(summarizeFlowIntent(trend).includes("매수"));
});

test("BLOCKING-1/2/3/4: graph sync wires risks, sequential ELSE IF, post-action state writes, all 6 triggers, and delete-then-edit", () => {
  let state = createStarterState("trend", []);
  state.risk = {
    ...state.risk,
    stopLoss: { enabled: true, percent: 5, basis: "entry_pct" },
    takeProfit: { enabled: true, percent: 12, basis: "entry_pct" },
    trailingStop: { enabled: true, percent: 4, bullPercent: null, activationProfitPct: null },
    breakEven: { enabled: true, percent: 3 },
    timeStop: { enabled: true, forceExitAtHhmm: "", maxBars: 10 },
  };
  state = addStateVariable(state, "my flag", "number", 0);
  state = upsertStateVariableWrite(state, "entry", "my flag", "1");
  state = upsertElseIfBranch(state, "entry", "b1", "close > 10", "wait");
  state = upsertElseIfBranch(state, "entry", "b2", "close > 50", "buy");
  state = syncBuilderModeAndGraph(state);

  assert.equal(state.algorithm.builderMode, "algorithm_graph");
  assert.deepEqual(validateGraphIntegrity(state.algorithm.graph), []);

  const edges = state.algorithm.graph.edges;
  // No indicator -> condition bypass edges
  assert.equal(
    edges.some((e) => e.source.startsWith("indicator_") && e.target.includes("condition")),
    false,
  );
  // Active protection rules wired trading_window --(true)--> risk_* --(true)--> action_sell
  for (const riskId of ["risk_stop_loss", "risk_take_profit", "risk_trailing_stop", "risk_break_even", "risk_time_stop"]) {
    assert.ok(edges.some((e) => e.source === "trading_window" && e.target === riskId && e.branch === "true"), `missing window->${riskId}`);
    assert.ok(edges.some((e) => e.source === riskId && e.target === "action_sell" && e.branch === "true"), `missing ${riskId}->sell`);
  }
  // Trailing stop with activationProfitPct omits risk_trailing_stop so it won't bypass activation threshold
  const activated = syncBuilderModeAndGraph({
    ...state,
    risk: { ...state.risk, trailingStop: { enabled: true, percent: 4, bullPercent: null, activationProfitPct: 5 } },
  });
  assert.equal(activated.algorithm.graph.nodes.some((n) => n.id === "risk_trailing_stop"), false);
  // Trailing stop with basis: "atr" also omits risk_trailing_stop (executed via protection.trail)
  const atrTrailing = syncBuilderModeAndGraph({
    ...state,
    risk: {
      ...state.risk,
      trailingStop: { enabled: true, percent: 0, bullPercent: null, activationProfitPct: null, basis: "atr", atrPeriod: 14, atrMultiplier: 2 },
    },
  });
  assert.equal(atrTrailing.algorithm.graph.nodes.some((n) => n.id === "risk_trailing_stop"), false);
  // Indicator series_target / series_timeframe metadata propagates onto indicator_<alias>.data
  const indAlias = state.indicators[0].alias;
  const scoped = syncBuilderModeAndGraph({
    ...state,
    entry: {
      logic: "AND",
      conditions: [
        {
          id: "c_scoped",
          left: {
            type: "indicator",
            indicatorAlias: indAlias,
            indicatorOutput: "value",
            seriesTarget: "kospi",
            seriesTimeframe: "1w",
          },
          operator: "greater_than",
          right: { type: "value", value: 10 },
        },
      ],
    },
  });
  const scopedIndNode = scoped.algorithm.graph.nodes.find((n) => n.id === `indicator_${indAlias}`);
  assert.equal(scopedIndNode?.data?.series_target, "kospi");
  assert.equal(scopedIndNode?.data?.series_timeframe, "1w");
  // Sequential ELSE IF: wait branch does NOT fall through to action_buy; chains false -> b2
  assert.ok(edges.some((e) => e.source === "else_cond_entry_b1" && e.target === "else_cond_entry_b2" && e.branch === "false"));
  assert.equal(edges.some((e) => e.source === "else_cond_entry_b1" && e.target === "else_act_entry_b1"), false);
  assert.ok(edges.some((e) => e.source === "else_cond_entry_b2" && e.target === "else_act_entry_b2" && e.branch === "true"));
  // Post-action state write wired after action_buy
  assert.ok(edges.some((e) => e.source === "action_buy" && e.target.startsWith("state_write_")));
  assert.equal(sanitizeStateVariableName("my flag"), "my_flag");

  // BLOCKING-3: deleting a condition in graph mode and then editing value keeps graph in sync
  const condA = {
    id: "c_a",
    left: { type: "price" as const, priceField: "close" as const },
    operator: "greater_than" as const,
    right: { type: "value" as const, value: 30 },
  };
  const condB = {
    id: "c_b",
    left: { type: "price" as const, priceField: "open" as const },
    operator: "greater_than" as const,
    right: { type: "value" as const, value: 10 },
  };
  let edited = syncBuilderModeAndGraph({
    ...state,
    entry: { logic: "AND", conditions: [condA, condB] },
  });
  edited = syncBuilderModeAndGraph({
    ...edited,
    entry: {
      logic: "AND",
      conditions: [{ ...condA, right: { type: "value", value: 88 } }],
    },
  });
  const condNodes = edited.algorithm.graph.nodes.filter((n) => n.id.startsWith("entry_condition_"));
  assert.equal(condNodes.length, 1);
  assert.equal(condNodes[0].data?.right_value, 88);
  assert.deepEqual(validateGraphIntegrity(edited.algorithm.graph), []);

  // BLOCKING-4: all 6 triggers emit matching trigger node & zero dangling edges
  for (const trigger of ["bar_close", "session_open", "session_close", "quote_tick", "order_fill", "position_closed"] as const) {
    const trigState = setTriggerSelection(createStarterState("trend", []), trigger);
    assert.equal(trigState.algorithm.graph.entryTrigger, trigger);
    assert.ok(trigState.algorithm.graph.nodes.some((n) => n.id === `trigger_${trigger}`));
    assert.deepEqual(validateGraphIntegrity(trigState.algorithm.graph), []);
  }
});

test("MAJOR-8: foreign graph detection and deep ingredient usage cleanup", () => {
  const base = createStarterState("trend", []);
  const foreign = {
    ...base,
    algorithm: {
      ...base.algorithm,
      builderMode: "algorithm_graph" as const,
      graph: {
        ...base.algorithm.graph,
        nodes: [
          ...base.algorithm.graph.nodes,
          { id: "custom_foreign_node", kind: "condition" as const, title: "외부", position: { x: 0, y: 0 }, data: { mode: "expression", expression: "close > 1" } },
        ],
      },
    },
  };
  assert.equal(hasUnmergeableForeignGraph(foreign), true);

  let withDerived = addStateVariable(base, "my flag", "number", 0);
  withDerived = upsertStateVariableWrite(withDerived, "entry", "my flag", "1");
  const indAlias = withDerived.indicators[0].alias;
  withDerived = {
    ...withDerived,
    indicators: [
      ...withDerived.indicators,
      { id: "ema_derived", alias: "ema_d", indicatorId: "ema", params: { period: 5, source: indAlias }, output: "value" },
    ],
  };
  const usages = findIngredientUsages(withDerived, "indicator", indAlias);
  assert.ok(usages.some((u) => u.includes("파생 지표")));
  const cleaned = removeIngredientWithUsages(withDerived, "indicator", indAlias);
  assert.equal(cleaned.indicators.find((i) => i.alias === "ema_d")?.params.source, "close");

  const stateUsages = findIngredientUsages(withDerived, "state", "my_flag");
  assert.ok(stateUsages.length > 0);
  const cleanedState = removeIngredientWithUsages(withDerived, "state", "my_flag");
  assert.equal(cleanedState.algorithm.stateVariables.some((v) => v.name === "my_flag"), false);
  assert.equal(findIngredientUsages(cleanedState, "state", "my_flag").length, 0);
});

test("R2-BLOCKING-1: trading action groups wire common conditions, nested groups, NOT, and separate scale_in/scale_out IDs", () => {
  const mkPriceCond = (
    id: string,
    operator: BuilderCondition["operator"],
    right: BuilderCondition["right"],
    stageAction?: BuilderCondition["stageAction"],
  ): BuilderCondition => ({
    id,
    left: { type: "price", priceField: "close" },
    operator,
    right,
    ...(stageAction ? { stageAction } : {}),
  });

  const makeGraphState = (trading: ReturnType<typeof createStarterState>["trading"]) => {
    let s = createStarterState("trend", []);
    s = { ...s, trading };
    s = addStateVariable(s, "flag", "number", 0);
    s = upsertStateVariableWrite(s, "entry", "flag", "1");
    return s;
  };

  // 1) AND [common false, scale_out] -> both conditions feed condition_trading_scale_out_group -> action_scale_out
  const c1 = makeGraphState({
    logic: "AND",
    conditions: [
      mkPriceCond("common_false", "greater_than", { type: "value", value: 999999 }),
      mkPriceCond(
        "so_1",
        "greater_than",
        { type: "price", priceField: "open" },
        { type: "scale_out", sizingBasis: "holding_quantity_pct", value: 30 },
      ),
    ],
  });
  assert.deepEqual(validateGraphIntegrity(c1.algorithm.graph), []);
  assert.equal(hasUnmergeableForeignGraph(c1), false);
  assert.ok(c1.algorithm.graph.nodes.some((n) => n.id === "condition_trading_scale_out_group"));
  assert.ok(c1.algorithm.graph.nodes.some((n) => n.id === "action_scale_out" && n.data?.size_mode === "holding_fraction" && n.data?.size_value === 0.3));
  assert.ok(c1.algorithm.graph.edges.some((e) => e.source === "trading_scale_out_condition_common_false" && e.target === "condition_trading_scale_out_group"));
  assert.ok(c1.algorithm.graph.edges.some((e) => e.source === "trading_scale_out_condition_so_1" && e.target === "condition_trading_scale_out_group"));
  assert.ok(c1.algorithm.graph.edges.some((e) => e.source === "condition_trading_scale_out_group" && e.target === "action_scale_out" && e.branch === "true"));
  // Must NOT bypass group by wiring condition directly to action_trading_*
  assert.equal(c1.algorithm.graph.nodes.some((n) => n.id.startsWith("action_trading_")), false);

  // 2) AND [child group, scale_out]
  const c2 = makeGraphState({
    logic: "AND",
    conditions: [
      mkPriceCond(
        "so_1",
        "greater_than",
        { type: "price", priceField: "open" },
        { type: "scale_out", sizingBasis: "holding_quantity_pct", value: 30 },
      ),
    ],
    groups: [
      {
        logic: "AND",
        conditions: [mkPriceCond("nested_false", "greater_than", { type: "value", value: 999999 })],
      },
    ],
  });
  assert.deepEqual(validateGraphIntegrity(c2.algorithm.graph), []);
  assert.ok(c2.algorithm.graph.nodes.some((n) => n.id === "condition_trading_scale_out_group_0"));
  assert.ok(c2.algorithm.graph.edges.some((e) => e.source === "condition_trading_scale_out_group_0" && e.target === "condition_trading_scale_out_group"));

  // 3) AND [scale_out 1, scale_out 2]
  const c3 = makeGraphState({
    logic: "AND",
    conditions: [
      mkPriceCond("so_1", "greater_than", { type: "price", priceField: "open" }, { type: "scale_out", sizingBasis: "holding_quantity_pct", value: 30 }),
      mkPriceCond("so_2", "greater_than", { type: "value", value: 105 }, { type: "scale_out", sizingBasis: "holding_quantity_pct", value: 30 }),
    ],
  });
  assert.equal(
    c3.algorithm.graph.edges.filter((e) => e.target === "condition_trading_scale_out_group").length,
    2,
  );

  // 4) NOT [scale_out]
  const c4 = makeGraphState({
    logic: "AND",
    negate: true,
    conditions: [
      mkPriceCond("so_1", "greater_than", { type: "price", priceField: "open" }, { type: "scale_out", sizingBasis: "holding_quantity_pct", value: 30 }),
    ],
  });
  const c4Group = c4.algorithm.graph.nodes.find((n) => n.id === "condition_trading_scale_out_group");
  assert.equal(c4Group?.data?.negate, true);

  // 5) scale_in alone + combined scale_in & scale_out sharing common condition & nested group without ID collision
  const c5 = makeGraphState({
    logic: "AND",
    conditions: [
      mkPriceCond("shared_c", "greater_than", { type: "value", value: 10 }),
      mkPriceCond("si_1", "less_than", { type: "price", priceField: "open" }, { type: "scale_in", sizingBasis: "entry_quantity_pct", value: 50 }),
      mkPriceCond("so_1", "greater_than", { type: "price", priceField: "open" }, { type: "scale_out", sizingBasis: "holding_quantity_pct", value: 30 }),
    ],
    groups: [
      {
        logic: "OR",
        conditions: [mkPriceCond("shared_nested", "greater_than", { type: "value", value: 5 })],
      },
    ],
  });
  assert.deepEqual(validateGraphIntegrity(c5.algorithm.graph), []);
  const ids = c5.algorithm.graph.nodes.map((n) => n.id);
  assert.equal(new Set(ids).size, ids.length, "no duplicate node IDs when scale_in and scale_out share conditions/groups");
  assert.ok(ids.includes("action_scale_in"));
  assert.ok(ids.includes("action_scale_out"));
  assert.ok(ids.includes("trading_scale_in_condition_shared_c"));
  assert.ok(ids.includes("trading_scale_out_condition_shared_c"));
  // Save & reload remains editor-owned (not foreign)
  const reloaded = parseYamlToBuilderState(buildYamlString(c5));
  assert.deepEqual(reloaded.validationErrors, []);
  assert.equal(hasUnmergeableForeignGraph(reloaded.state), false);
});

test("R2-BLOCKING-2: editing all 14 templates (without graph) with ELSE IF + state_write produces complete valid graphs", () => {
  const here = path.dirname(fileURLToPath(import.meta.url));
  const candidates = [
    path.resolve(here, "../../../backtester/templates"),
    path.resolve(here, "../../../../../../backtester/templates"),
  ];
  const templatesDir = candidates.find((dir) => fs.existsSync(dir));
  assert.ok(templatesDir, `templates directory not found in ${candidates.join(", ")}`);
  const files = fs
    .readdirSync(templatesDir)
    .filter((name) => name.endsWith(".kis.yaml"))
    .sort();
  assert.equal(files.length, 14, `expected 14 templates, got ${files.length}`);

  for (const file of files) {
    const original = fs.readFileSync(path.join(templatesDir, file), "utf8");
    const parsed = parseYamlToBuilderState(original);
    assert.deepEqual(parsed.validationErrors, [], `initial parse failed for ${file}`);

    let edited = upsertElseIfBranch(parsed.state, "entry", "b1", "close > 100", "buy");
    edited = addStateVariable(edited, "audit_flag", "number", 0);
    edited = upsertStateVariableWrite(edited, "entry", "audit_flag", "1");

    const patchedYaml = editFlowDocument(original, parsed.state, edited);
    const doc = yaml.load(patchedYaml) as {
      strategy?: {
        builder_mode?: string;
        graph?: {
          entry_trigger?: string;
          entrypoints?: Array<{ id?: string; trigger?: string }>;
          nodes?: Array<{ id?: string; kind?: string }>;
        };
      };
    };
    assert.equal(doc.strategy?.builder_mode, "algorithm_graph", `${file}: builder_mode`);
    assert.ok(doc.strategy?.graph?.entry_trigger, `${file}: entry_trigger missing`);
    assert.ok((doc.strategy?.graph?.entrypoints?.length ?? 0) >= 1, `${file}: entrypoints missing`);
    assert.ok((doc.strategy?.graph?.nodes?.length ?? 0) > 0, `${file}: nodes empty`);
    for (const [idx, node] of (doc.strategy?.graph?.nodes ?? []).entries()) {
      assert.ok(node && typeof node.id === "string" && node.id.length > 0, `${file}: nodes[${idx}].id empty`);
      assert.ok(node && typeof node.kind === "string" && node.kind.length > 0, `${file}: nodes[${idx}].kind empty`);
    }
    const reparsed = parseYamlToBuilderState(patchedYaml);
    assert.deepEqual(reparsed.validationErrors, [], `reparse failed for ${file}`);
    assert.equal(hasUnmergeableForeignGraph(reparsed.state), false, `${file}: reparsed should remain editor-owned`);
  }
});

test("R2-BLOCKING-3: foreign graph detection catches value mismatch (999 vs 100) and multi-trigger graphs", () => {
  const base = createStarterState("trend", []);
  const entryCondId = base.entry.conditions[0].id;
  // 1) Value mismatch on legacy-style algorithm_graph: graph has 999 while strategy.entry has 100
  const mismatchedNodes = base.algorithm.graph.nodes.map((node) =>
    node.id === `entry_condition_${entryCondId}`
      ? {
          ...node,
          data: {
            mode: "condition",
            left_type: "price",
            left_price_field: "close",
            operator: "greater_than",
            right_type: "value",
            right_value: 999,
          },
        }
      : node,
  );
  const valueDiverged = {
    ...base,
    entry: {
      logic: "AND" as const,
      conditions: [
        {
          id: entryCondId,
          left: { type: "price" as const, priceField: "close" as const },
          operator: "greater_than" as const,
          right: { type: "value" as const, value: 100 },
        },
      ],
    },
    algorithm: {
      ...base.algorithm,
      builderMode: "algorithm_graph" as const,
      graph: { ...base.algorithm.graph, nodes: mismatchedNodes },
    },
  };
  assert.equal(hasUnmergeableForeignGraph(valueDiverged), true);
  // Mutators must refuse to overwrite locked foreign graphs
  assert.equal(setTriggerSelection(valueDiverged, "session_open"), valueDiverged);

  // 2) Multi-trigger graph (bar_close + session_open)
  const multiTrigger = {
    ...base,
    algorithm: {
      ...base.algorithm,
      builderMode: "algorithm_graph" as const,
      graph: {
        ...base.algorithm.graph,
        entrypoints: [
          { id: "trigger_bar_close", trigger: "bar_close" as const },
          { id: "trigger_session_open", trigger: "session_open" as const },
        ],
        nodes: [
          ...base.algorithm.graph.nodes,
          {
            id: "trigger_session_open",
            kind: "trigger" as const,
            title: "Session Open",
            position: { x: 60, y: 360 },
            data: { mode: "trigger", trigger: "session_open" },
          },
        ],
      },
    },
  };
  assert.equal(hasUnmergeableForeignGraph(multiTrigger), true);

  // 3) Matching legacy algorithm_graph (same values as stage builder) is NOT locked
  const matchingLegacy = {
    ...base,
    algorithm: { ...base.algorithm, builderMode: "algorithm_graph" as const },
  };
  assert.equal(hasUnmergeableForeignGraph(matchingLegacy), false);
});

test("R2-MINOR-1 & R2-MINOR-3: state writes survive empty conditions and R-multiple take-profit defaults to 2", () => {
  // R2-MINOR-1: exit state write preserved when all exit conditions & risk rules are removed, then re-wired when condition returns
  let state = createStarterState("trend", []);
  state = {
    ...state,
    risk: JSON.parse(JSON.stringify(DEFAULT_RISK_MANAGEMENT)),
  };
  state = addStateVariable(state, "exit_flag", "number", 0);
  state = upsertStateVariableWrite(state, "exit", "exit_flag", "0");
  assert.ok(state.algorithm.graph.nodes.some((n) => n.id === "state_write_exit_exit_flag"));

  // Delete all exit conditions
  const emptied = syncBuilderModeAndGraph({
    ...state,
    exit: { logic: "AND", conditions: [] },
  });
  assert.ok(emptied.algorithm.graph.nodes.some((n) => n.id === "state_write_exit_exit_flag"));
  assert.ok(emptied.algorithm.graph.nodes.some((n) => n.id === "action_sell"));
  assert.ok(emptied.algorithm.graph.edges.some((e) => e.source === "trading_window" && e.target === "action_sell" && e.branch === "loop"));
  assert.ok(emptied.algorithm.graph.edges.some((e) => e.source === "action_sell" && e.target === "state_write_exit_exit_flag"));
  assert.deepEqual(validateGraphIntegrity(emptied.algorithm.graph), []);

  // Re-add an exit condition -> active edge restored and dormant loop edge removed
  const restored = syncBuilderModeAndGraph({
    ...emptied,
    exit: {
      logic: "AND",
      conditions: [
        {
          id: "c_exit_new",
          left: { type: "price", priceField: "close" },
          operator: "less_than",
          right: { type: "value", value: 90 },
        },
      ],
    },
  });
  assert.ok(restored.algorithm.graph.nodes.some((n) => n.id === "state_write_exit_exit_flag"));
  assert.ok(restored.algorithm.graph.edges.some((e) => e.source === "condition_exit_group" && e.target === "action_sell" && e.branch === "true"));
  assert.equal(restored.algorithm.graph.edges.some((e) => e.target === "action_sell" && e.branch === "loop"), false);
  assert.ok(restored.algorithm.graph.edges.some((e) => e.source === "action_sell" && e.target === "state_write_exit_exit_flag"));

  // R2-MINOR-3: setTakeProfitBasis(..., "r_multiple") fills default rMultiple = 2
  const rMult = setTakeProfitBasis(DEFAULT_RISK_MANAGEMENT.takeProfit, "r_multiple");
  assert.equal(rMult.basis, "r_multiple");
  assert.equal(rMult.rMultiple, 2);
});

test("R3-BLOCKING-2: exhaustive operator × indicator × operand × graph mode matrix never falsely locks as foreign", () => {
  const ALL_OPERATORS: readonly ConditionOperator[] = [
    "greater_than",
    "less_than",
    "greater_equal",
    "less_equal",
    "cross_above",
    "cross_below",
    "equals",
    "not_equal",
    "breaks",
    "between",
    "rising",
    "falling",
  ];

  const applyGraphMode = (
    base: ReturnType<typeof createStarterState>,
    mode: "else_if" | "state_write" | "expr" | "session_open",
  ) => {
    if (mode === "else_if") return upsertElseIfBranch(base, "entry", "b1", "close > 100", "buy");
    if (mode === "state_write") {
      const withVar = addStateVariable(base, "flag", "number", 0);
      return upsertStateVariableWrite(withVar, "entry", "flag", "1");
    }
    if (mode === "expr") return addExpressionConditionNode(base, "entry", "close > open");
    return setTriggerSelection(base, "session_open");
  };

  const assertRoundTripNotForeign = (
    state: ReturnType<typeof createStarterState>,
    label: string,
    baseline?: { yaml: string; state: ReturnType<typeof createStarterState> },
  ) => {
    const builtYaml = buildYamlString(state);
    const reloaded = parseYamlToBuilderState(builtYaml);
    assert.deepEqual(reloaded.validationErrors, [], `${label} (buildYamlString): validation errors`);
    assert.equal(hasUnmergeableForeignGraph(reloaded.state), false, `${label} (buildYamlString): falsely locked as foreign`);

    if (baseline) {
      const editedYaml = editFlowDocument(baseline.yaml, baseline.state, state);
      const reloadedEdited = parseYamlToBuilderState(editedYaml);
      assert.deepEqual(reloadedEdited.validationErrors, [], `${label} (editFlowDocument): validation errors`);
      assert.equal(hasUnmergeableForeignGraph(reloadedEdited.state), false, `${label} (editFlowDocument): falsely locked as foreign`);
    }
  };

  // 1) All 12 ConditionOperators (including mutating an indicator-RHS condition to equals/between/rising/falling) × all 4 graph modes
  const modes = ["else_if", "state_write", "expr", "session_open"] as const;
  for (const mode of modes) {
    const starter = createStarterState("trend", []);
    const baselineYaml = buildYamlString(starter);
    const baselineParsed = parseYamlToBuilderState(baselineYaml).state;

    for (const op of ALL_OPERATORS) {
      const mutatedCond = applyOperatorChange(starter.entry.conditions[0], op);
      const next = applyGraphMode(
        {
          ...starter,
          entry: { logic: "AND", conditions: [mutatedCond] },
        },
        mode,
      );
      assertRoundTripNotForeign(next, `op=${op}, mode=${mode}`, { yaml: baselineYaml, state: baselineParsed });
    }
  }

  // 2) All 112+ indicators in INDICATORS (including beta, alpha, multi-output, and candlesticks) in graph mode
  assert.ok(INDICATORS.length >= 112, `expected >= 112 indicators, got ${INDICATORS.length}`);
  const blankBase = createStarterState("blank", []);
  const blankYaml = buildYamlString(blankBase);
  const blankParsed = parseYamlToBuilderState(blankYaml).state;

  for (const def of INDICATORS) {
    const inst = createIndicatorInstance(def.id, []);
    assert.ok(inst, `createIndicatorInstance(${def.id}) returned null`);
    const isCandle = CANDLESTICK_IDS.has(def.id);
    const cond: BuilderCondition = isCandle
      ? {
          id: "c_ind",
          left: { type: "indicator", indicatorAlias: inst.alias, indicatorOutput: "value" },
          operator: "equals",
          right: { type: "value", value: 1 },
          isCandlestick: true,
          candlestickAlias: inst.alias,
          candlestickSignal: "bullish",
        }
      : {
          id: "c_ind",
          left: { type: "indicator", indicatorAlias: inst.alias, indicatorOutput: inst.output },
          operator: "equals",
          right: { type: "value", value: 1 },
        };
    const next = applyGraphMode(
      {
        ...blankBase,
        indicators: [inst],
        entry: { logic: "AND", conditions: [cond] },
      },
      "else_if",
    );
    assertRoundTripNotForeign(next, `indicator=${def.id}`, { yaml: blankYaml, state: blankParsed });

    // Also test every secondary output for multi-output indicators
    if (!isCandle && def.outputs.length > 1) {
      for (const out of def.outputs) {
        if (out.name === inst.output) continue;
        const multiCond: BuilderCondition = {
          id: `c_ind_${out.name}`,
          left: { type: "indicator", indicatorAlias: inst.alias, indicatorOutput: out.name },
          operator: "greater_than",
          right: { type: "value", value: 0 },
        };
        const multiNext = applyGraphMode(
          {
            ...blankBase,
            indicators: [inst],
            entry: { logic: "AND", conditions: [multiCond] },
          },
          "else_if",
        );
        assertRoundTripNotForeign(multiNext, `indicator=${def.id}.${out.name}`);
      }
    }
  }

  // 3) All 7 operand types (indicator, price, value, fundamental, session, event, calendar) in graph mode
  const starterWithInd = createStarterState("trend", []);
  const indAlias = starterWithInd.indicators[0].alias;
  const operandPairs: Array<{ label: string; left: ConditionOperand; right: ConditionOperand; op: ConditionOperator }> = [
    { label: "indicator vs value", left: { type: "indicator", indicatorAlias: indAlias, indicatorOutput: "value" }, right: { type: "value", value: 42 }, op: "equals" },
    { label: "price vs indicator", left: { type: "price", priceField: "close" }, right: { type: "indicator", indicatorAlias: indAlias, indicatorOutput: "value" }, op: "greater_than" },
    { label: "price vs price", left: { type: "price", priceField: "high" }, right: { type: "price", priceField: "low" }, op: "greater_equal" },
    { label: "fundamental vs value", left: { type: "fundamental", fundamentalField: "per" }, right: { type: "value", value: 15 }, op: "less_than" },
    { label: "session vs price", left: { type: "session", sessionField: "high" }, right: { type: "price", priceField: "close" }, op: "less_equal" },
    { label: "event vs value", left: { type: "event", eventField: "side" }, right: { type: "value", value: "buy" }, op: "equals" },
    { label: "calendar vs value", left: { type: "calendar", calendarField: "weekday" }, right: { type: "value", value: 1 }, op: "equals" },
    { label: "price vs session", left: { type: "price", priceField: "close" }, right: { type: "session", sessionField: "open" }, op: "greater_than" },
    { label: "price vs fundamental", left: { type: "fundamental", fundamentalField: "pbr" }, right: { type: "fundamental", fundamentalField: "per" }, op: "less_than" },
    { label: "calendar between", left: { type: "calendar", calendarField: "weekday" }, right: { type: "value", value: 0 }, op: "between" },
  ];
  for (const pair of operandPairs) {
    const cond: BuilderCondition =
      pair.op === "between"
        ? {
            id: "c_op",
            left: pair.left,
            operator: "between",
            right: { type: "value", value: 0 },
            low: { type: "value", value: 1 },
            high: { type: "value", value: 5 },
          }
        : {
            id: "c_op",
            left: pair.left,
            operator: pair.op,
            right: pair.right,
          };
    const next = applyGraphMode(
      {
        ...starterWithInd,
        entry: { logic: "AND", conditions: [cond] },
      },
      "else_if",
    );
    assertRoundTripNotForeign(next, `operand=${pair.label}`);
  }

  // 4) All starter cards (including volatility_trailing which uses indicator alias highest -> maximum) in graph mode
  for (const kind of ["trend", "pullback", "volatility_trailing", "mean_reversion"] as const) {
    let s = createStarterState(kind, []);
    s = upsertElseIfBranch(s, "entry", "b1", "close > open", "buy");
    const c0 = applyOperatorChange(s.entry.conditions[0], "equals");
    s = syncBuilderModeAndGraph({ ...s, entry: { ...s.entry, conditions: [c0] } });
    assertRoundTripNotForeign(s, `starter=${kind}`);
  }
});

test("R3-BLOCKING-2 & R3-BLOCKING-3: time_stop (maxBars/maxDays/forceExit) + ELSE IF round-trips and true foreign graphs stay locked", () => {
  const cases: Array<{ label: string; timeStop: ReturnType<typeof createStarterState>["risk"]["timeStop"]; expectRiskNode: boolean }> = [
    { label: "maxBars=5 enabled=true", timeStop: { enabled: true, forceExitAtHhmm: "", maxBars: 5, maxDays: null }, expectRiskNode: true },
    { label: "maxBars=5 enabled=false", timeStop: { enabled: false, forceExitAtHhmm: "", maxBars: 5, maxDays: null }, expectRiskNode: true },
    { label: "maxDays=3 enabled=true", timeStop: { enabled: true, forceExitAtHhmm: "", maxBars: null, maxDays: 3 }, expectRiskNode: true },
    { label: "maxDays=3 enabled=false", timeStop: { enabled: false, forceExitAtHhmm: "", maxBars: null, maxDays: 3 }, expectRiskNode: true },
    { label: "forceExitAtHhmm only", timeStop: { enabled: true, forceExitAtHhmm: "1515", maxBars: null, maxDays: null }, expectRiskNode: false },
  ];

  for (const tc of cases) {
    let state = createStarterState("trend", []);
    state = {
      ...state,
      risk: {
        ...state.risk,
        timeStop: tc.timeStop,
      },
    };
    state = upsertElseIfBranch(state, "entry", "b1", "close > 100", "buy");
    const riskNode = state.algorithm.graph.nodes.find((n) => n.id === "risk_time_stop");
    assert.equal(Boolean(riskNode), tc.expectRiskNode, `${tc.label}: risk_time_stop presence`);
    if (riskNode) {
      assert.equal("max_days" in (riskNode.data ?? {}), false, `${tc.label}: max_days must NEVER appear in risk node.data`);
      if (tc.timeStop.maxBars) {
        assert.equal(riskNode.data?.max_bars, tc.timeStop.maxBars, `${tc.label}: max_bars in node.data`);
      }
    }

    const dumped = buildYamlString(state);
    const reloaded = parseYamlToBuilderState(dumped);
    assert.deepEqual(reloaded.validationErrors, [], `${tc.label}: validation errors on reload`);
    assert.equal(hasUnmergeableForeignGraph(reloaded.state), false, `${tc.label}: must not be locked as foreign`);
  }

  // True foreign graph check: hand-edited risk_time_stop.data.max_bars = 99 vs risk.time_stop.max_bars = 5
  let foreignRisk = createStarterState("trend", []);
  foreignRisk = {
    ...foreignRisk,
    risk: {
      ...foreignRisk.risk,
      timeStop: { enabled: true, forceExitAtHhmm: "", maxBars: 5, maxDays: null },
    },
  };
  foreignRisk = upsertElseIfBranch(foreignRisk, "entry", "b1", "close > 100", "buy");
  const tamperedRisk = {
    ...foreignRisk,
    algorithm: {
      ...foreignRisk.algorithm,
      graph: {
        ...foreignRisk.algorithm.graph,
        nodes: foreignRisk.algorithm.graph.nodes.map((n) =>
          n.id === "risk_time_stop" ? { ...n, data: { rule: "time_stop", max_bars: 99 } } : n,
        ),
      },
    },
  };
  assert.equal(hasUnmergeableForeignGraph(tamperedRisk), true, "hand-edited risk_time_stop max_bars mismatch must remain locked as foreign");
});

test("R4-MINOR-1: external graphs with missing required operand values MUST lock as foreign", () => {
  const makeEntryGraph = (cond: BuilderCondition, stripKey: string, extraIndicators = false) => {
    let base = createStarterState("blank", []);
    if (extraIndicators) {
      const sma = createIndicatorInstance("sma", []);
      assert.ok(sma);
      base = { ...base, indicators: [sma] };
    }
    base = {
      ...base,
      entry: { logic: "AND", conditions: [cond] },
    };
    const withElse = upsertElseIfBranch(base, "entry", "b1", "close > 100", "buy");
    const entryNode = withElse.algorithm.graph.nodes.find((n) => n.id.startsWith("entry_condition_"));
    assert.ok(entryNode, "expected entry condition node");
    const strippedData = { ...(entryNode.data ?? {}) };
    delete strippedData[stripKey];
    return {
      ...withElse,
      algorithm: {
        ...withElse.algorithm,
        graph: {
          ...withElse.algorithm.graph,
          nodes: withElse.algorithm.graph.nodes.map((n) =>
            n.id === entryNode.id ? { ...n, data: strippedData } : n,
          ),
        },
      },
    };
  };

  // 1) Missing low_value on between
  const betweenCond: BuilderCondition = {
    id: "c_between",
    left: { type: "price", priceField: "close" },
    operator: "between",
    right: { type: "value", value: 0 },
    low: { type: "value", value: 0 },
    high: { type: "value", value: 100 },
  };
  assert.equal(hasUnmergeableForeignGraph(makeEntryGraph(betweenCond, "low_value")), true, "missing low_value must lock");
  assert.equal(hasUnmergeableForeignGraph(makeEntryGraph(betweenCond, "high_value")), true, "missing high_value must lock");

  // 2) Missing right_value even when strategy.entry has value: 0
  const zeroValCond: BuilderCondition = {
    id: "c_zero",
    left: { type: "price", priceField: "close" },
    operator: "greater_than",
    right: { type: "value", value: 0 },
  };
  assert.equal(hasUnmergeableForeignGraph(makeEntryGraph(zeroValCond, "right_value")), true, "missing right_value (vs 0) must lock");

  // 3) Missing left_calendar_field
  const calCond: BuilderCondition = {
    id: "c_cal",
    left: { type: "calendar", calendarField: "weekday" },
    operator: "equals",
    right: { type: "value", value: 1 },
  };
  assert.equal(hasUnmergeableForeignGraph(makeEntryGraph(calCond, "left_calendar_field")), true, "missing left_calendar_field must lock");

  // 4) Missing left_fundamental_field
  const fundCond: BuilderCondition = {
    id: "c_fund",
    left: { type: "fundamental", fundamentalField: "per" },
    operator: "less_than",
    right: { type: "value", value: 15 },
  };
  assert.equal(hasUnmergeableForeignGraph(makeEntryGraph(fundCond, "left_fundamental_field")), true, "missing left_fundamental_field must lock");

  // 5) Missing left_session_field
  const sessCond: BuilderCondition = {
    id: "c_sess",
    left: { type: "session", sessionField: "high" },
    operator: "greater_than",
    right: { type: "price", priceField: "close" },
  };
  assert.equal(hasUnmergeableForeignGraph(makeEntryGraph(sessCond, "left_session_field")), true, "missing left_session_field must lock");

  // 6) Missing left_event_field
  const evtCond: BuilderCondition = {
    id: "c_evt",
    left: { type: "event", eventField: "side" },
    operator: "equals",
    right: { type: "value", value: "buy" },
  };
  assert.equal(hasUnmergeableForeignGraph(makeEntryGraph(evtCond, "left_event_field")), true, "missing left_event_field must lock");

  // 7) Missing left_indicator_alias
  const indCond: BuilderCondition = {
    id: "c_ind",
    left: { type: "indicator", indicatorAlias: "sma", indicatorOutput: "value" },
    operator: "greater_than",
    right: { type: "value", value: 100 },
  };
  assert.equal(hasUnmergeableForeignGraph(makeEntryGraph(indCond, "left_indicator_alias", true)), true, "missing left_indicator_alias must lock");
});

test("R4-MAJOR-2: HHMM canonicalization, empty omission, riskDeclaredKeys clearing, and invalid preservation", () => {
  assert.equal(canonicalizeHhmm("1515"), "15:15");
  assert.equal(canonicalizeHhmm("0905"), "09:05");
  assert.equal(canonicalizeHhmm("15:00"), "15:00");
  assert.equal(canonicalizeHhmm(""), undefined);
  assert.equal(canonicalizeHhmm("   "), undefined);
  assert.equal(canonicalizeHhmm(null), undefined);
  assert.equal(canonicalizeHhmm(undefined), undefined);
  // Invalid values preserved so backend schema rejects them
  assert.equal(canonicalizeHhmm("2599"), "2599");
  assert.equal(canonicalizeHhmm("25:99"), "25:99");
  assert.equal(canonicalizeHhmm("abc"), "abc");

  assert.equal(isValidOrEmptyHhmm(""), true);
  assert.equal(isValidOrEmptyHhmm("1515"), true);
  assert.equal(isValidOrEmptyHhmm("15:15"), true);
  assert.equal(isValidOrEmptyHhmm("00:00"), true);
  assert.equal(isValidOrEmptyHhmm("23:59"), true);
  assert.equal(isValidOrEmptyHhmm("2599"), false);
  assert.equal(isValidOrEmptyHhmm("25:99"), false);
  assert.equal(isValidOrEmptyHhmm("99"), false);
  assert.equal(isValidOrEmptyHhmm("abc"), false);

  // 1) Compact HHMM normalizes to HH:MM on serialize
  let state = createStarterState("trend", []);
  state = {
    ...state,
    risk: {
      ...state.risk,
      timeStop: { enabled: true, forceExitAtHhmm: "1515", maxBars: 5, maxDays: null },
      entryWindow: { enabled: true, allowEntryAfterHhmm: "0905", allowEntryBeforeHhmm: "1500", allowOvernight: true },
    },
  };
  const yamlCompact = buildYamlString(state);
  const parsedCompact = yaml.load(yamlCompact) as Record<string, any>;
  assert.equal(parsedCompact.risk.time_stop.force_exit_at_hhmm, "15:15");
  assert.equal(parsedCompact.risk.entry_window.allow_entry_after_hhmm, "09:05");
  assert.equal(parsedCompact.risk.entry_window.allow_entry_before_hhmm, "15:00");

  // 2) Clearing force_exit_at_hhmm to "" omits it even when riskDeclaredKeys previously contained force_exit_at_hhmm
  const loadedWithDeclared = parseYamlToBuilderState(yamlCompact).state;
  assert.ok(loadedWithDeclared.riskDeclaredKeys?.time_stop?.includes("force_exit_at_hhmm"));
  const clearedState = {
    ...loadedWithDeclared,
    risk: {
      ...loadedWithDeclared.risk,
      timeStop: { ...loadedWithDeclared.risk.timeStop, forceExitAtHhmm: "" },
      entryWindow: { ...loadedWithDeclared.risk.entryWindow, allowEntryBeforeHhmm: "" },
    },
  };
  const yamlCleared = buildYamlString(clearedState);
  const parsedCleared = yaml.load(yamlCleared) as Record<string, any>;
  assert.equal("force_exit_at_hhmm" in parsedCleared.risk.time_stop, false, "empty force_exit_at_hhmm must be omitted");
  assert.equal(parsedCleared.risk.time_stop.max_bars, 5);
  assert.equal("allow_entry_before_hhmm" in parsedCleared.risk.entry_window, false, "empty allow_entry_before_hhmm must be omitted");
  assert.equal(parsedCleared.risk.entry_window.allow_entry_after_hhmm, "09:05");

  // 3) Reopening cleared YAML preserves "" without re-injecting defaults ("15:10" / "15:00")
  const reopenedCleared = parseYamlToBuilderState(yamlCleared).state;
  assert.equal(reopenedCleared.risk.timeStop.forceExitAtHhmm, "");
  assert.equal(reopenedCleared.risk.timeStop.maxBars, 5);
  assert.equal(reopenedCleared.risk.entryWindow.allowEntryAfterHhmm, "09:05");
  assert.equal(reopenedCleared.risk.entryWindow.allowEntryBeforeHhmm, "");

  // 4) Legacy WTS YAML with "1515" and "" cleans on import AND editFlowDocument
  const legacyWtsYaml = `version: "1.2"
metadata:
  name: Legacy WTS HHMM
strategy:
  id: legacy_wts_hhmm
  builder_mode: stage_builder
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
risk:
  time_stop:
    enabled: true
    force_exit_at_hhmm: "1515"
    max_bars: 5
  entry_window:
    enabled: true
    allow_entry_after_hhmm: "0905"
    allow_entry_before_hhmm: ""
    allow_overnight: true
watch_bot:
  time_window:
    force_exit_at_hhmm: ""
    allow_entry_after_hhmm: "0905"
`;
  const legacyParsed = parseYamlToBuilderState(legacyWtsYaml).state;
  assert.equal(legacyParsed.risk.timeStop.forceExitAtHhmm, "15:15");
  assert.equal(legacyParsed.risk.entryWindow.allowEntryAfterHhmm, "09:05");
  assert.equal(legacyParsed.risk.entryWindow.allowEntryBeforeHhmm, "");
  const cleanedDoc = yaml.load(editFlowDocument(legacyWtsYaml, legacyParsed, legacyParsed)) as Record<string, any>;
  assert.equal(cleanedDoc.risk.time_stop.force_exit_at_hhmm, "15:15");
  assert.equal(cleanedDoc.risk.entry_window.allow_entry_after_hhmm, "09:05");
  assert.equal("allow_entry_before_hhmm" in cleanedDoc.risk.entry_window, false);
  assert.equal(cleanedDoc.watch_bot.time_window.allow_entry_after_hhmm, "09:05");
  assert.equal("force_exit_at_hhmm" in cleanedDoc.watch_bot.time_window, false);

  // 5) Invalid HHMM preserved in YAML so backend validation rejects it
  const invalidState = {
    ...state,
    risk: {
      ...state.risk,
      timeStop: { enabled: true, forceExitAtHhmm: "25:99", maxBars: 5, maxDays: null },
    },
  };
  const parsedInvalid = yaml.load(buildYamlString(invalidState)) as Record<string, any>;
  assert.equal(parsedInvalid.risk.time_stop.force_exit_at_hhmm, "25:99");
});

test("R5-BLOCKING-1: humanizeYamlBuildError maps all intermediate condition errors to Korean guidance without crashing", () => {
  const safeBuild = (mutator: (c: BuilderCondition) => BuilderCondition): { ok: boolean; error: string | null } => {
    const base = createStarterState("mean_reversion", []);
    const next = {
      ...base,
      entry: {
        ...base.entry,
        conditions: [mutator(base.entry.conditions[0])],
      },
    };
    try {
      buildYamlString(next);
      return { ok: true, error: null };
    } catch (err) {
      return { ok: false, error: humanizeYamlBuildError(err) };
    }
  };

  // 1) between 30 ~ 7 (typing '7' before '0') & 150 ~ 100
  const b30to7 = safeBuild((c) => ({
    ...c,
    operator: "between",
    low: { type: "value", value: 30 },
    high: { type: "value", value: 7 },
  }));
  assert.equal(b30to7.ok, false);
  assert.equal(b30to7.error, "범위(사이) 조건의 하한은 상한 이하의 값이어야 합니다.");

  const b150to100 = safeBuild((c) => ({
    ...c,
    operator: "between",
    low: { type: "value", value: 150 },
    high: { type: "value", value: 100 },
  }));
  assert.equal(b150to100.ok, false);
  assert.equal(b150to100.error, "범위(사이) 조건의 하한은 상한 이하의 값이어야 합니다.");

  // between with cleared upper bound ("")
  const bMissing = safeBuild((c) => ({
    ...c,
    operator: "between",
    low: { type: "value", value: 30 },
    high: { type: "value", value: "" },
  }));
  assert.equal(bMissing.ok, false);
  assert.equal(bMissing.error, "범위(사이) 조건의 하한과 상한을 모두 입력해 주세요.");

  // 2) rising lookbackBars: 1 and undefined
  const r1 = safeBuild((c) => ({ ...applyOperatorChange(c, "rising"), lookbackBars: 1 }));
  assert.equal(r1.ok, false);
  assert.equal(r1.error, "연속 상승·하락 봉 수는 2~2000 사이의 정수 또는 $매개변수여야 합니다.");

  const rEmpty = safeBuild((c) => ({ ...applyOperatorChange(c, "rising"), lookbackBars: undefined }));
  assert.equal(rEmpty.ok, false);
  assert.equal(rEmpty.error, "연속 상승·하락 봉 수는 2~2000 사이의 정수 또는 $매개변수여야 합니다.");

  // 3) slopeBars: 1
  const s1 = safeBuild((c) => ({ ...c, slopeBars: 1 }));
  assert.equal(s1.ok, false);
  assert.equal(s1.error, "좌변 기울기 봉 수는 2~2000 사이의 정수 또는 $매개변수여야 합니다.");

  // 4) compareOperation: "div" with compareScalar: 0 and NaN
  const div0 = safeBuild((c) => ({ ...c, compareOperation: "div", compareScalar: 0 }));
  assert.equal(div0.ok, false);
  assert.equal(div0.error, "나누기(÷) 보정값에는 0을 사용할 수 없습니다.");

  const divNaN = safeBuild((c) => ({ ...c, compareOperation: "div", compareScalar: Number.NaN }));
  assert.equal(divNaN.ok, false);
  assert.equal(divNaN.error, "우변 보정값을 유효한 숫자로 입력해 주세요.");

  // 5) temporal bars: 0
  const temp0 = safeBuild((c) => ({ ...c, temporal: { kind: "within_bars", bars: 0 } }));
  assert.equal(temp0.ok, false);
  assert.equal(temp0.error, "시간 조건(연속·이내) 봉 수는 1~2000 사이의 정수 또는 $매개변수여야 합니다.");

  // 6) RHS cleared ("")
  const rhsEmpty = safeBuild((c) => ({ ...c, right: { type: "value", value: "" } }));
  assert.equal(rhsEmpty.ok, false);
  assert.equal(rhsEmpty.error, "비교할 기준값(우변)을 입력해 주세요.");

  // 7) Direct code mapping for TIMEFRAME_UNSUPPORTED, required-field English messages & fallback
  assert.equal(
    humanizeYamlBuildError(new Error("TIMEFRAME_UNSUPPORTED: bad")),
    "봉 주기 형식을 확인해 주세요(예: 1m, 5m, 1d).",
  );
  assert.equal(
    humanizeYamlBuildError(new Error("metadata.name is required")),
    "전략 이름(metadata.name)을 입력해 주세요.",
  );
  assert.equal(
    humanizeYamlBuildError(new Error("at least one of strategy.entry, strategy.trading, strategy.exit, or strategy.graph.nodes is required")),
    "매수·분할·매도 조건 또는 그래프 노드를 하나 이상 추가해 주세요.",
  );
  assert.equal(humanizeYamlBuildError(new Error("UNKNOWN_SOMETHING")), "입력 중인 조건 값을 확인해 주세요.");

  // Valid completion succeeds
  assert.equal(
    safeBuild((c) => ({
      ...c,
      operator: "between",
      low: { type: "value", value: 30 },
      high: { type: "value", value: 70 },
    })).ok,
    true,
  );
});

test("R6-MINOR-3: humanizeYamlBuildError translates YAML syntax, missing strategy, and all schema/semantic error codes to Korean", () => {
  // 1) js-yaml YAMLException with mark.line
  let syntaxErr: unknown;
  try {
    yaml.load("version: '1.2'\nstrategy:\n  id: [unclosed");
  } catch (e) {
    syntaxErr = e;
  }
  const syntaxMsg = humanizeYamlBuildError(syntaxErr);
  assert.match(syntaxMsg, /YAML 문법 오류입니다 \(\d+행\)/);
  assert.equal(/[A-Z]{3,}_[A-Z]{3,}/.test(syntaxMsg), false);

  // 2) Missing strategy section (Korean error from parseYamlToBuilderState preserved directly)
  let missingStratErr: unknown;
  try {
    parseYamlToBuilderState("version: '1.2'\nmetadata:\n  name: NoStrategy\n");
  } catch (e) {
    missingStratErr = e;
  }
  const missingStratMsg = humanizeYamlBuildError(missingStratErr);
  assert.equal(missingStratMsg, "strategy 섹션이 필요합니다");

  // 3) All document error codes map to Korean without raw English codes
  const codeCases: Array<[string, string]> = [
    ["BETWEEN_BOUNDS_INVALID: strategy.entry.conditions[0]", "하한은 상한 이하"],
    ["SCHEMA_VERSION_UNSUPPORTED: version=\"9.9\"", "전략 파일 버전"],
    ["RISK_LEGACY_KEY_REMOVED: risk.adaptive_exit", "이전 버전 위험 관리"],
    ["RISK_FIELD_INVALID: risk.stop_loss.percent", "위험 관리 설정값"],
    ["RISK_NODE_CONFIG_MISSING: strategy.graph.nodes.r1", "보호 규칙 설정"],
    ["POSITION_SIZING_INVALID: strategy.position_sizing.value", "진입 비중·수량"],
    ["ORDER_FIELD_INVALID: strategy.order.offset_pct", "주문 방식"],
    ["STATE_SEMANTICS_UNRESOLVED: strategy.state.scope", "상태 변수 범위"],
    ["UNKNOWN_EXECUTION_KEY: strategy.foo", "알 수 없는 전략 설정 키"],
    ["OPERATOR_UNSUPPORTED: strategy.entry.conditions[0].operator", "비교 연산자"],
    ["EXECUTION_TYPE_MISMATCH: strategy.params", "자료형"],
    ["REFERENCE_AMBIGUOUS: strategy.indicators[1].alias", "지표 별칭"],
    ["CONDITION_GROUP_DEPTH_EXCEEDED: strategy.entry.groups[0]", "중첩 깊이"],
    ["OUTPUT_ALIAS_CONFLICT: strategy.entry.conditions[0]", "지표 출력"],
  ];
  for (const [raw, expectedSubstring] of codeCases) {
    const out = humanizeYamlBuildError(new Error(raw));
    assert.ok(out.includes(expectedSubstring), `${raw} -> got "${out}", expected to include "${expectedSubstring}"`);
    assert.equal(/[A-Z]{2,}_[A-Z]{2,}/.test(out), false, `${raw} -> raw code leaked in "${out}"`);
  }
});

test("R8: isIntegerIndicatorParam, toggleVolatilityTarget disable sanitization, disabled NaN omission, and summarizeFlowIntent missing/NaN formatting", () => {
  // 1) isIntegerIndicatorParam distinguishes integer bar-count params from float/option params
  assert.equal(isIntegerIndicatorParam({ name: "period", type: "number", default: 14, min: 1 }), true);
  assert.equal(isIntegerIndicatorParam({ name: "fast", type: "number", default: 12, min: 1 }), true);
  assert.equal(isIntegerIndicatorParam({ name: "slow", type: "number", default: 26, min: 1 }), true);
  assert.equal(isIntegerIndicatorParam({ name: "signal", type: "number", default: 9, min: 1 }), true);
  assert.equal(isIntegerIndicatorParam({ name: "tenkan", type: "number", default: 9, min: 1 }), true);
  assert.equal(isIntegerIndicatorParam({ name: "lookback_bars", type: "number", default: 20, min: 1 }), true);
  assert.equal(isIntegerIndicatorParam({ name: "std", type: "number", default: 2, min: 0.1, step: 0.1 }), false);
  assert.equal(isIntegerIndicatorParam({ name: "multiplier", type: "number", default: 2, min: 0.1 }), false);
  assert.equal(isIntegerIndicatorParam({ name: "period", type: "number", default: 14, step: 0.5 }), false);
  assert.equal(
    isIntegerIndicatorParam({
      name: "source",
      type: "string",
      default: "close",
      options: [{ value: "close", label: "종가" }],
    }),
    false,
  );

  // 2) toggleVolatilityTarget sanitizes NaN/invalid values when disabling while preserving valid custom values
  const invalidEnabled = { enabled: true, targetAnnualPct: Number.NaN, lookbackBars: Number.NaN, maxScale: 0 };
  assert.deepEqual(toggleVolatilityTarget(invalidEnabled), {
    enabled: false,
    targetAnnualPct: DEFAULT_RISK_MANAGEMENT.volatilityTarget.targetAnnualPct,
    lookbackBars: DEFAULT_RISK_MANAGEMENT.volatilityTarget.lookbackBars,
    maxScale: DEFAULT_RISK_MANAGEMENT.volatilityTarget.maxScale,
  });
  const validCustomEnabled = { enabled: true, targetAnnualPct: 8, lookbackBars: 30, maxScale: 0.5 };
  assert.deepEqual(toggleVolatilityTarget(validCustomEnabled), {
    enabled: false,
    targetAnnualPct: 8,
    lookbackBars: 30,
    maxScale: 0.5,
  });

  // 3) yamlSerializer omits NaN from disabled rules even when riskDeclaredKeys listed them, but flags enabled rules with NaN
  const base = createStarterState("trend", []);
  const disabledWithDeclared = {
    ...base,
    riskDeclaredKeys: { stop_loss: ["enabled", "percent"], regime_guard: ["enabled", "rsi_period"] },
    risk: {
      ...base.risk,
      stopLoss: { ...base.risk.stopLoss, enabled: false, percent: Number.NaN },
      regimeGuard: { ...base.risk.regimeGuard, enabled: false, rsiPeriod: Number.NaN },
    },
  };
  const disabledBuilt = buildYamlStrategy(disabledWithDeclared);
  const disabledYaml = buildYamlString(disabledWithDeclared);
  assert.equal(disabledYaml.includes(".nan"), false);
  assert.equal(disabledYaml.includes("NaN"), false);
  assert.deepEqual(riskManagementErrors(disabledWithDeclared.risk, disabledBuilt.risk), []);

  const enabledWithNaN = {
    ...base,
    risk: {
      ...base.risk,
      stopLoss: { ...base.risk.stopLoss, enabled: true, percent: Number.NaN },
    },
  };
  const enabledBuilt = buildYamlStrategy(enabledWithNaN);
  assert.ok(riskManagementErrors(enabledWithNaN.risk, enabledBuilt.risk).length > 0);

  // 4) summarizeFlowIntent formats missing/NaN risk numbers as "?" (never "NaN" or fake defaults)
  const missingAtr = {
    ...base,
    risk: {
      ...base.risk,
      stopLoss: { enabled: true, basis: "atr" as const, percent: 5, atrPeriod: undefined, atrMultiplier: undefined },
      trailingStop: { enabled: true, percent: Number.NaN, bullPercent: null, activationProfitPct: null },
      takeProfit: { enabled: true, basis: "r_multiple" as const, percent: 10, rMultiple: undefined },
      timeStop: { enabled: true, forceExitAtHhmm: "", maxBars: Number.NaN, maxDays: null },
    },
  };
  const summary = summarizeFlowIntent(missingAtr);
  assert.equal(summary.includes("NaN"), false, `summary must not include NaN: ${summary}`);
  assert.ok(summary.includes("손절 ATR×?"), `expected 손절 ATR×?, got: ${summary}`);
  assert.ok(summary.includes("추적 ?%"), `expected 추적 ?%, got: ${summary}`);
  assert.ok(summary.includes("익절 ?R"), `expected 익절 ?R, got: ${summary}`);
  assert.equal(summary.includes("ATR×2"), false, `must not fabricate default ATR×2: ${summary}`);
});

test("R9: R8-MINOR-2 hidden NaN percent, R8-MINOR-3 strategy_default sizing_value, R8-MINOR-4 disabled HH:MM, and expanded integer indicator params", () => {
  const base = createStarterState("trend", []);

  // 1) R8-MINOR-2: riskDeclaredKeys + cleared % switched to atr / r_multiple emits no percent: NaN; switching back restores default finite %
  const slClearedToAtr = {
    ...base,
    riskDeclaredKeys: {
      stop_loss: ["enabled", "percent"],
      take_profit: ["enabled", "percent"],
      trailing_stop: ["enabled", "percent"],
    },
    risk: {
      ...base.risk,
      stopLoss: setStopLossBasis({ ...base.risk.stopLoss, enabled: true, percent: Number.NaN }, "atr"),
      takeProfit: setTakeProfitBasis({ ...base.risk.takeProfit, enabled: true, percent: Number.NaN }, "r_multiple"),
      trailingStop: setTrailingBasis({ ...base.risk.trailingStop, enabled: true, percent: Number.NaN }, "atr"),
    },
  };
  const slBuilt = buildYamlStrategy(slClearedToAtr);
  const slYaml = buildYamlString(slClearedToAtr);
  assert.equal(slYaml.includes(".nan"), false, "no .nan when switched away from %");
  assert.equal("percent" in (slBuilt.risk.stop_loss ?? {}), false, "stop_loss atr must omit hidden percent");
  assert.equal("percent" in (slBuilt.risk.take_profit ?? {}), false, "take_profit r_multiple must omit hidden percent");
  assert.equal("percent" in (slBuilt.risk.trailing_stop ?? {}), false, "trailing_stop atr must omit hidden percent");
  assert.deepEqual(riskManagementErrors(slClearedToAtr.risk, slBuilt.risk), []);

  // Switching back to % restores finite default percent
  const slRestored = setStopLossBasis(slClearedToAtr.risk.stopLoss, "entry_pct");
  assert.equal(slRestored.percent, DEFAULT_RISK_MANAGEMENT.stopLoss.percent);
  const tpRestored = setTakeProfitBasis(slClearedToAtr.risk.takeProfit, "entry_pct");
  assert.equal(tpRestored.percent, DEFAULT_RISK_MANAGEMENT.takeProfit.percent);
  const trRestored = setTrailingBasis(slClearedToAtr.risk.trailingStop, "high_pct");
  assert.equal(trRestored.percent, DEFAULT_RISK_MANAGEMENT.trailingStop.percent);

  // Enabled % basis with cleared percent: NaN still fails riskManagementErrors
  const enabledEmptyPct = {
    ...base,
    riskDeclaredKeys: { stop_loss: ["enabled", "percent"] },
    risk: {
      ...base.risk,
      stopLoss: { ...base.risk.stopLoss, enabled: true, basis: "entry_pct" as const, percent: Number.NaN },
    },
  };
  assert.ok(riskManagementErrors(enabledEmptyPct.risk, buildYamlStrategy(enabledEmptyPct).risk).length > 0);

  // 2) R8-MINOR-3: strategy_default stageAction with NaN emits no sizing_value in YAML or stageActionNodeData,
  // and graph equivalence matches omitted sizing_value vs imported value: 1
  const nodeDataNaN = stageActionNodeData({
    type: "scale_out",
    sizingBasis: "strategy_default",
    value: Number.NaN,
  });
  assert.equal("sizing_value" in nodeDataNaN, false, "stageActionNodeData must omit NaN sizing_value");

  const nodeDataFinite = stageActionNodeData({
    type: "scale_out",
    sizingBasis: "strategy_default",
    value: 1,
  });
  assert.equal(nodeDataFinite.sizing_value, 1, "stageActionNodeData must preserve finite value 1");

  let tradingState = syncBuilderModeAndGraph({
    ...base,
    trading: {
      logic: "AND",
      conditions: [
        {
          id: "c_scale_out",
          left: { type: "price", priceField: "close" },
          operator: "greater_than",
          right: { type: "value", value: 100 },
          stageAction: {
            type: "scale_out",
            sizingBasis: "strategy_default",
            value: Number.NaN,
          },
        },
      ],
    },
  });
  tradingState = upsertElseIfBranch(tradingState, "entry", "b1", "close > 100", "buy");
  const tradingYaml = buildYamlString(tradingState);
  assert.equal(tradingYaml.includes(".nan"), false, "strategy_default YAML must never contain .nan");
  assert.equal(tradingYaml.includes("sizing_value"), false, "strategy_default with NaN must omit sizing_value");
  const reloadedTrading = parseYamlToBuilderState(tradingYaml);
  assert.deepEqual(reloadedTrading.validationErrors, []);
  assert.equal(
    hasUnmergeableForeignGraph(reloadedTrading.state),
    false,
    "re-imported graph-mode strategy with strategy_default (omitted -> 1) must not lock as foreign",
  );

  // 3) R8-MINOR-4: disabled time_stop / entry_window with invalid leftover HH:MM omits it from riskDeclaredKeys output
  const disabledBadHhmm = {
    ...base,
    riskDeclaredKeys: {
      time_stop: ["enabled", "force_exit_at_hhmm"],
      entry_window: ["enabled", "allow_entry_after_hhmm", "allow_entry_before_hhmm"],
    },
    risk: {
      ...base.risk,
      timeStop: { enabled: false, forceExitAtHhmm: "25:99", maxBars: null, maxDays: null },
      entryWindow: { enabled: false, allowEntryAfterHhmm: "99:99", allowEntryBeforeHhmm: "abc", allowOvernight: true },
    },
  };
  const disabledHhmmYaml = buildYamlString(disabledBadHhmm);
  assert.equal(disabledHhmmYaml.includes("25:99"), false, "disabled time_stop must omit invalid force_exit_at_hhmm");
  assert.equal(disabledHhmmYaml.includes("99:99"), false, "disabled entry_window must omit invalid allow_entry_after_hhmm");
  assert.equal(disabledHhmmYaml.includes("abc"), false, "disabled entry_window must omit invalid allow_entry_before_hhmm");

  // 4) Expanded isIntegerIndicatorParam regex
  for (const name of ["period1", "period2", "period3", "regime_lookback", "slope_lookback", "force_exit_at_hhmm"]) {
    assert.equal(
      isIntegerIndicatorParam({ name, type: "number", default: 14, min: 1 }),
      true,
      `expected isIntegerIndicatorParam(${name}) === true`,
    );
  }
});

test("R14: humanizeServerValidationError preserves raw server rejection details while adding Korean guidance", () => {
  // 1) UNKNOWN_POSITION_FIELD direct
  const posDirect = humanizeServerValidationError(new Error("UNKNOWN_POSITION_FIELD: position.profit"));
  assert.ok(posDirect.includes("지원하지 않는 포지션 항목(position.profit)"));
  assert.ok(posDirect.includes("UNKNOWN_POSITION_FIELD: position.profit"));

  // 2) EXPRESSION_INVALID wrapping UNKNOWN_POSITION_FIELD
  const exprPosRaw =
    "EXPRESSION_INVALID: strategy.graph.nodes[0] (expr_1).data.expression: UNKNOWN_POSITION_FIELD: position.profit";
  const exprPos = humanizeServerValidationError(exprPosRaw);
  assert.ok(exprPos.includes("지원하지 않는 포지션 항목(position.profit)"));
  assert.ok(exprPos.includes(exprPosRaw));

  // 3) EXPRESSION_INVALID generic
  const exprGen = humanizeServerValidationError("EXPRESSION_INVALID: unexpected token ')'");
  assert.equal(exprGen, "수식 조건 오류입니다: unexpected token ')'");

  // 4) Graph/state/param unknown reference & duplicate identifier
  const refErr = humanizeServerValidationError("edge e1 references unknown node foo");
  assert.ok(refErr.includes("그래프·상태·매개변수 참조 오류입니다"));
  assert.ok(refErr.includes("edge e1 references unknown node foo"));
  const dupErr = humanizeServerValidationError("duplicate graph node id_1");
  assert.ok(dupErr.includes("중복된 식별자가 있습니다"));
  assert.ok(dupErr.includes("duplicate graph node id_1"));

  // 5) OPERATOR_UNSUPPORTED: bad_op -> Korean guidance + raw preserved
  const opErr = humanizeServerValidationError(new Error("OPERATOR_UNSUPPORTED: bad_op"));
  assert.ok(opErr.includes("지원하지 않는 비교 연산자입니다."));
  assert.ok(opErr.includes("(OPERATOR_UNSUPPORTED: bad_op)"));

  // 6) Unknown server error code -> preserves raw
  assert.equal(
    humanizeServerValidationError("INVALID_WATCH_BOT_RULE"),
    "서버 검증에서 거절되었습니다: INVALID_WATCH_BOT_RULE",
  );

  // 7) Korean error message preserved directly
  assert.equal(
    humanizeServerValidationError("수식 오류: 괄호가 닫히지 않았습니다."),
    "수식 오류: 괄호가 닫히지 않았습니다.",
  );

  // 8) Existing humanizeYamlBuildError contract stays unchanged for local yamlBuild
  assert.equal(
    humanizeYamlBuildError(new Error("UNKNOWN_SOMETHING")),
    "입력 중인 조건 값을 확인해 주세요.",
  );
});
