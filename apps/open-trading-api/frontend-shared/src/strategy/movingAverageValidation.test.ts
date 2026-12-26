import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { DAILY_MOVING_AVERAGE_LIMIT_REASON } from "./constants";
import { dailyMovingAveragePeriodError, movingAveragePeriodMax, movingAverageValidationErrors } from "./movingAverageValidation";
import { movingAverageRuntimeParamLimits, parseYamlToBuilderState } from "./yamlImporter";
import { buildYamlString } from "./yamlSerializer";

function source(period: number, timeframe = "context"): string {
  return `version: '1.0'
metadata:
  name: Period limit
strategy:
  id: period_limit
  indicators:
    - id: sma
      alias: average
      params:
        period: ${period}
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: average
        series_timeframe: ${timeframe}
  exit:
    logic: AND
    conditions:
      - indicator: average
        operator: less_than
        compare_to: 0
        series_timeframe: ${timeframe}
`;
}

const scopeCounterexample = readFileSync(new URL("./fixtures/scope-counterexample.yaml", import.meta.url), "utf8");

test("server YAML skips omitted timeframe with other metadata but rejects explicit context conflicts", () => {
  const omitted = parseYamlToBuilderState(scopeCounterexample.replace(
    "        compare_to: average\n", "        compare_to: average\n        series_target: self\n",
  )).state;
  assert.equal(omitted.entry.conditions[0].candleScope?.timeframe, "context");
  assert.equal(omitted.entry.conditions[0].sourceSeriesTimeframe, "");
  assert.deepEqual(movingAverageValidationErrors(omitted, "1d", {}, "server_yaml"), []);
  const explicit = parseYamlToBuilderState(scopeCounterexample.replace(
    "        compare_to: average\n", "        compare_to: average\n        series_timeframe: context\n",
  )).state;
  assert.throws(() => movingAverageValidationErrors(explicit, "1d", {}, "server_yaml"),
    /conflicting series_timeframe: `context` vs `15m`/);
});

test("D38: stage graph admits 241 of 265 actual bars and rejects 241 of 240", () => {
  const state = parseYamlToBuilderState(source(241, "15m")).state;
  const node = state.algorithm.graph.nodes.find((node) => node.kind === "indicator")!;
  const counts = { [node.id]: 265 };
  assert.equal(movingAveragePeriodMax(state.indicators[0], state, "1d", "builder_state", counts), 265);
  assert.deepEqual(movingAverageValidationErrors(state, "1d", {}, "builder_state", counts), []);
  counts[node.id] = 240;
  assert.match(movingAverageValidationErrors(state, "1d", {}, "builder_state", counts)[0], /봉 부족\(확보 240봉\)/);
  assert.equal(movingAveragePeriodMax(state.indicators[0], state, "1d"), undefined);
});

test("D38: unverified count differs from zero; retry uses only the new snapshot", () => {
  const state = parseYamlToBuilderState(source(241)).state;
  const node = state.algorithm.graph.nodes.find((node) => node.kind === "indicator")!;
  assert.deepEqual(movingAverageValidationErrors(state), []);
  assert.match(movingAverageValidationErrors(state, "1d", {}, "builder_state", {})[0], /봉 수를 불러오지 못했습니다/);
  assert.match(movingAverageValidationErrors(state, "1d", {}, "builder_state", { [node.id]: 0 })[0], /봉 부족\(확보 0봉\)/);
  assert.deepEqual(movingAverageValidationErrors(state, "1d", {}, "builder_state", { [node.id]: 241 }), []);
  assert.equal(dailyMovingAveragePeriodError(0), "기간은 1 이상의 정수여야 합니다");
  assert.equal(dailyMovingAveragePeriodError(265, 265), undefined);
  assert.equal(dailyMovingAveragePeriodError(266, 265), "봉 부족(확보 265봉)");
  assert.equal(DAILY_MOVING_AVERAGE_LIMIT_REASON, "실행 시 확보 봉 수로 판정");
  delete (node.data!.params as Record<string, unknown>).period;
  assert.match(movingAverageValidationErrors(state, "1d", {}, "builder_state", { [node.id]: 19 })[0], /봉 부족\(확보 19봉\)/);
});

test("daily conditions do not block a minute indicator graph (500 retained)", () => {
  const state = parseYamlToBuilderState(source(241, "1d")).state;
  const node = state.algorithm.graph.nodes.find((node) => node.kind === "indicator")!;
  node.data!.series_timeframe = "15m";
  assert.equal(movingAveragePeriodMax(state.indicators[0], state, "1d"), 500);
  assert.deepEqual(movingAverageValidationErrors(state, "1d"), []);
});

test("YAML import defers availability without reducing the original period", () => {
  const result = parseYamlToBuilderState(source(241));
  assert.equal(result.state.indicators[0].params.period, 241);
  assert.deepEqual(result.validationErrors, []);
});

test("YAML above the former daily limit round-trips byte for byte", () => {
  const state = parseYamlToBuilderState(source(265)).state;
  // Full graph YAML retains its stable node IDs/positions on import. Legacy
  // stage YAML rebuilds those UI details independently of period validation.
  state.algorithm.builderMode = "algorithm_graph";
  const original = buildYamlString(state);
  const restored = parseYamlToBuilderState(original);
  assert.deepEqual(restored.validationErrors, []);
  assert.equal(buildYamlString(restored.state), original);
});

test("B4: server YAML merges omitted scope with explicit 15m and allows SMA241", () => {
  const state = parseYamlToBuilderState(scopeCounterexample).state;
  assert.equal(state.entry.conditions[0].candleScope, undefined);
  assert.equal(state.exit.conditions[0].candleScope?.timeframe, "15m");
  assert.equal(movingAveragePeriodMax(state.indicators[0], state, "1d", "server_yaml"), 500);
  assert.deepEqual(movingAverageValidationErrors(state, "1d", {}, "server_yaml"), []);
  // The imported local graph still has a context indicator (r1 B1).
  const node = state.algorithm.graph.nodes.find((node) => node.kind === "indicator")!;
  assert.match(movingAverageValidationErrors(state, "1d", {}, "builder_state", { [node.id]: 240 })[0], /봉 부족\(확보 240봉\)/);
});

test("B2: P6 rejects noncanonical daily alias", () => {
  assert.throws(() => parseYamlToBuilderState(source(241, "d")), /TIMEFRAME_UNSUPPORTED/);
});

test("P6 preserves MA references and validates overrides against actual bars", () => {
  const yaml = source(20).replace("  indicators:", "  params:\n    kind: {default: sma}\n    period: {default: 20}\n  indicators:")
    .replace("id: sma", "id: $kind").replace("period: 20", "period: $period");
  const params = { period: 241 };
  const { state } = parseYamlToBuilderState(yaml, params);
  assert.equal(state.indicators[0].indicatorId, "$kind");
  assert.equal(state.indicators[0].params.period, "$period");
  assert.deepEqual(movingAverageRuntimeParamLimits(yaml, params, "1d"), {});
  assert.deepEqual(movingAverageRuntimeParamLimits(yaml, params, "1d", { average: 265 }), { period: 265 });
  assert.deepEqual(movingAverageRuntimeParamLimits(yaml, params, "1d", { average: 0 }), { period: 0 });
  assert.deepEqual(movingAverageRuntimeParamLimits(yaml, params, "15m", { average: 265 }), {});
  assert.match(movingAverageValidationErrors(state, "1d", params, "server_yaml", { average: 240 })[0], /봉 부족\(확보 240봉\)/);
  assert.deepEqual(movingAverageValidationErrors(state, "1d", params, "server_yaml", { average: 265 }), []);
});

test("SW-INT1-F2: bogus and unresolved periods are rejected; normal 20 passes", () => {
  for (const period of ['"bogus"', "$missing"]) {
    const { state } = parseYamlToBuilderState(source(20).replace("period: 20", `period: ${period}`));
    assert.match(movingAverageValidationErrors(state, "1d", {}, "server_yaml")[0], /기간은 1 이상의 정수/, period);
  }
  const ok = parseYamlToBuilderState(source(20)).state;
  assert.deepEqual(movingAverageValidationErrors(ok, "1d", {}, "server_yaml"), []);
});
