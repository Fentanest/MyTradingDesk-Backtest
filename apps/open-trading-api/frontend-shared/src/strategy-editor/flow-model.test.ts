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
  parseYamlToBuilderState,
  removeElseIfBranch,
  removeGraphNode,
  removeStateVariableWrite,
  summarizeFlowIntent,
  upsertElseIfBranch,
  upsertStateVariableWrite,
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
