import test from "node:test";
import assert from "node:assert/strict";
import yaml from "js-yaml";
import {
  addExpressionConditionNode,
  addStateVariable,
  buildYamlString,
  cloneStrategyWithNewId,
  createStarterState,
  detectFlowFeatures,
  editFlowDocument,
  findIngredientUsages,
  hasUnmergeableForeignGraph,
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
    trailingStop: { enabled: true, percent: 4 },
    breakEven: { enabled: true, percent: 3 },
    timeStop: { enabled: true, maxBars: 10 },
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
    risk: { ...state.risk, trailingStop: { enabled: true, percent: 4, activationProfitPct: 5 } },
  });
  assert.equal(activated.algorithm.graph.nodes.some((n) => n.id === "risk_trailing_stop"), false);
  // Trailing stop with basis: "atr" also omits risk_trailing_stop (executed via protection.trail)
  const atrTrailing = syncBuilderModeAndGraph({
    ...state,
    risk: {
      ...state.risk,
      trailingStop: { enabled: true, percent: 0, basis: "atr", atrPeriod: 14, atrMultiplier: 2 },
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
  assert.equal(cleanedState.algorithm.state?.variables?.length ?? 0, 0);
});
