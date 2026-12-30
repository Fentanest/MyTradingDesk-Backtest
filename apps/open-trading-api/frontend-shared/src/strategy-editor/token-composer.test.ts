import test from "node:test";
import assert from "node:assert/strict";
import { createStarterState } from "./flow-model";
import {
  detectLiveOnlyFeatures,
  promoteLiteralToRuntimeParam,
  validateExpressionSyntax,
} from "./token-composer";

test("detectLiveOnlyFeatures identifies quote_tick, event.*, and fund.* operands", () => {
  const base = createStarterState("trend", []);
  assert.equal(detectLiveOnlyFeatures(base).hasLiveOnly, false);

  const withFund = {
    ...base,
    entry: {
      logic: "AND" as const,
      conditions: [
        {
          id: "f1",
          left: { type: "fundamental" as const, fundamentalField: "per" as const },
          operator: "less_than" as const,
          right: { type: "value" as const, value: 10 },
        },
      ],
    },
    algorithm: {
      ...base.algorithm,
      graph: {
        ...base.algorithm.graph,
        entryTrigger: "quote_tick" as const,
        entrypoints: [{ id: "trigger_quote_tick", trigger: "quote_tick" as const }],
      },
    },
  };
  const report = detectLiveOnlyFeatures(withFund);
  assert.equal(report.hasLiveOnly, true);
  assert.equal(report.hasFundamental, true);
  assert.deepEqual(report.triggers, ["quote_tick"]);
});

test("promoteLiteralToRuntimeParam creates clean $param reference and validates expressions", () => {
  const promoted = promoteLiteralToRuntimeParam([], 30, "entry_rsi", "진입 RSI");
  assert.equal(promoted.ref, "$entry_rsi");
  assert.equal(promoted.param.defaultValue, 30);
  assert.equal(promoted.param.type, "int");

  const dup = promoteLiteralToRuntimeParam([promoted.param], 35.5, "entry_rsi", "진입 RSI");
  assert.equal(dup.ref, "$entry_rsi_2");
  assert.equal(dup.param.type, "float");

  assert.equal(validateExpressionSyntax("close > high[1] + atr14 * 0.5"), null);
  assert.ok(validateExpressionSyntax("close > (high[1] + 1"));
  assert.ok(validateExpressionSyntax(""));
});

test("MAJOR-6: detectLiveOnlyFeatures scans state write_expression as well as condition expression", () => {
  const base = createStarterState("trend", []);
  const withWriteEvent = {
    ...base,
    algorithm: {
      ...base.algorithm,
      builderMode: "algorithm_graph" as const,
      graph: {
        ...base.algorithm.graph,
        nodes: [
          ...base.algorithm.graph.nodes,
          {
            id: "state_write_entry_test",
            kind: "state" as const,
            title: "write",
            position: { x: 0, y: 0 },
            data: { state_action: "write", variable: "flag", write_expression: "event.fill_price" },
          },
        ],
      },
    },
  };
  const report = detectLiveOnlyFeatures(withWriteEvent);
  assert.equal(report.hasLiveOnly, true);
  assert.equal(report.hasEvent, true);
});
