import assert from "node:assert/strict";
import test from "node:test";
import yaml from "js-yaml";
import allCases from "./param-ref-cases.json";
import type { ParamValue } from "./file-types";
const cases = allCases.filter(row => !('f10' in row)) as { id: string; location: string; default: ParamValue; status: string; kind: string; left: string; right?: ParamValue; output?: string; noIndicators?: boolean; expectedValue?: ParamValue }[];

import { f10Cases, referenceDocument } from "./param-reference-fixture";
import { resolveParamRef, operandForDisplay } from "./resolveParamRef";
import { deriveAlgorithmGraphFromLegacy } from "./algorithmGraph";
import { movingAverageValidationErrors } from "./movingAverageValidation";
import { movingAverageRuntimeParamLimits } from "./yamlImporter";
import { parseYamlToBuilderState } from "./yamlImporter";
import { buildYamlStrategy } from "./yamlSerializer";

test("SW-P16-F9 shared reference table: pure binding and document round-trip", () => {
  const failures: string[] = [];
  for (const row of cases) {
    try {
      const path = row.location === "id" || row.location.startsWith("params.")
        ? `strategy.indicators[].${row.location}` : `strategy.entry.conditions[].${row.location}`;
      const resolved = resolveParamRef(path, "$r", row.default === null ? [] : [{ name: "r", defaultValue: row.default }],
        { indicatorAliases: [{ alias: "bands" }], textEventField: row.left === "event.order_id" ? "order_id" : undefined });
      assert.equal(resolved.status, row.status, "binding acceptance");
      assert.equal(resolved.kind, row.kind, "binding kind");
      if (row.status === "resolved") assert.equal(resolved.value, row.expectedValue ??
        (["fundamental", "session", "event"].includes(row.kind) ? String(row.default).split(".")[1] : row.default), "binding value");
      const cond: Record<string, unknown> = { indicator: row.left, operator: "equals", compare_to: row.right ?? 20 };
      const ind: Record<string, unknown> = { id: "bollinger", alias: "bands", params: { period: 20, std: 2 }, output: "middle" };
      if (row.location === "id") { ind.id = "$r"; ind.output = "value"; }
      else if (row.location === "params.period") ind.params = { period: "$r", std: 2 };
      else cond[row.location] = "$r";
      if (row.output) cond.compare_output = row.output;
      if (row.location === "candle_offset_bars") cond.candle_reference = "closed_offset";
      const doc = { version: "1.2", metadata: { name: "F9" }, strategy: {
        id: "f9", builder_mode: "stage_builder", params: row.default === null ? {} : { r: { default: row.default } },
        indicators: row.noIndicators ? [] : [ind], entry: { logic: "AND", conditions: [cond] },
      } };
      const { state } = parseYamlToBuilderState(yaml.dump(doc));
      const stored = buildYamlStrategy(state);
      if (row.location === "id" || row.location === "params.period") {
        assert.equal(row.location === "id" ? stored.strategy.indicators[0].id : stored.strategy.indicators[0].params.period, "$r");
      } else {
        const saved = stored.strategy.entry.conditions[0] as unknown as Record<string, unknown>;
        assert.equal(saved[row.location], "$r", "reference preserved");
        if (row.output) assert.equal(saved.compare_output, row.output, "compare_output preserved");
      }
    } catch (error) { failures.push(`${row.id}: ${String(error)}`); }
  }
  assert.deepEqual(failures, []);
});

test("SW-P16-F10 pure reference preservation", () => {
  const failures: string[] = [];
  for (const row of f10Cases) {
    try {
      const doc = referenceDocument(row);
      const text = yaml.dump(doc);
      const { state } = parseYamlToBuilderState(text);
      const stage = row.stage ?? "entry";
      const group = state[stage]!;
      const stored = buildYamlStrategy(state);
      const saved = stored.strategy[stage]!.conditions[0] as unknown as Record<string, unknown>;
      if (row.location === "indicator_output") assert.equal(stored.strategy.indicators[0].output, row.raw);
      else if (row.location === "id" || row.location.startsWith("params.")) {
        assert.deepEqual(row.location === "id" ? stored.strategy.indicators[0].id : stored.strategy.indicators[0].params[row.location.slice(7)], row.raw, "raw indicator binding preserved");
      } else assert.deepEqual(saved[row.location], row.raw, "raw condition value preserved");
      for (const key of row.omitKeys ?? []) assert.equal(saved[key], undefined, `${key} not inserted`);
      const path = row.location === "id" || row.location.startsWith("params.") ? `strategy.indicators[].${row.location}` : `strategy.${stage}.conditions[].${row.location}`;
      if (!["output", "compare_output", "indicator_output"].includes(row.location)) {
        const result = resolveParamRef(path, row.raw, state.algorithm.runtimeParams, {
          indicatorAliases: state.indicators, textEventField: row.condition?.indicator === "event.side" ? "side" : undefined,
        });
        assert.equal(result.status, row.status, "engine acceptance");
        assert.equal(result.kind, row.kind, "engine kind");
        if (row.expectedValue !== undefined) assert.equal(result.value, row.expectedValue, "engine value");
      }
      if (row.id === "f10-hidden-offset") {
        const graph = deriveAlgorithmGraphFromLegacy({ ...state, entry: { ...state.entry, conditions: [{ ...group.conditions[0], isCandlestick: true, candlestickAlias: "doji" }] } });
        assert.equal(graph.nodes.find(n => n.kind === "condition" && n.data?.mode === "condition")?.data?.candle_offset_bars, "$r", "candlestick graph preserves rejected offset binding");
      }
      if (row.validation) {
        // P17 계약: 해석 불가·거부된 기간은 건너뛰지 않고 사전 거부한다(표시는 별개).
        assert.match(movingAverageValidationErrors(state, "1d")[0] ?? "", /기간은 1 이상의 정수/, "graph MA validation rejects the invalid binding");
        assert.match(movingAverageValidationErrors(state, "1d", {}, "server_yaml")[0] ?? "", /기간은 1 이상의 정수/, "invalid period rejected for server yaml");
        assert.deepEqual(movingAverageRuntimeParamLimits(text, {}, "1d"), {}, "invalid binding not offered an MA limit");
      }
    } catch (error) { failures.push(`${row.id}: ${String(error)}`); }
  }
  assert.deepEqual(failures, []);
});

test("calendar weekday operands resolve for display and indicator aliases keep priority", () => {
  const calendar = operandForDisplay({ type: "calendar", calendarField: "weekday" }, [], [], "strategy.entry.conditions[].indicator");
  assert.equal(calendar.result.status, "resolved");
  assert.equal(calendar.result.kind, "calendar");
  assert.equal(calendar.operand.type, "calendar");
  assert.equal(calendar.result.label, undefined);

  const viaString = operandForDisplay({ type: "value", value: "weekday" }, [], [], "strategy.entry.conditions[].value");
  assert.equal(viaString.result.status, "resolved");
  assert.equal(viaString.result.kind, "calendar");
  assert.equal(viaString.operand.type, "calendar");

  const aliased = resolveParamRef("strategy.entry.conditions[].indicator", "weekday", [], { indicatorAliases: [{ alias: "weekday" }] });
  assert.equal(aliased.status, "resolved");
  assert.equal(aliased.kind, "indicator");
  assert.equal(aliased.value, "weekday");
});

test("between comparator bounds compare_low and compare_high accept literals and references", () => {
  for (const location of ["strategy.entry.conditions[].compare_low", "strategy.entry.conditions[].compare_high"]) {
    const literal = resolveParamRef(location, 3, []);
    assert.equal(literal.status, "resolved", `${location} literal status`);
    assert.equal(literal.kind, "number", `${location} literal kind`);
    assert.equal(literal.value, 3, `${location} literal value`);

    const reference = resolveParamRef(location, "$r", [{ name: "r", defaultValue: 2 }]);
    assert.equal(reference.status, "resolved", `${location} ref status`);
    assert.equal(reference.kind, "number", `${location} ref kind`);
    assert.equal(reference.value, 2, `${location} ref value`);
  }
});
