import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { normalizeDocument } from "./yamlNormalization";
import { parseYamlToBuilderState } from "./yamlImporter";
import { deriveAlgorithmGraphFromLegacy } from "./algorithmGraph";
import { buildYamlString } from "./yamlSerializer";

const fixtures = path.resolve(process.cwd(), "../../../../contracts/strategy/fixtures");

test("U7 importer removes legacy candlestick decorations before validation", () => {
  const document = JSON.parse(fs.readFileSync(path.join(fixtures, "U7-legacy-candlestick-decoration.json"), "utf8")).document;
  const { state } = parseYamlToBuilderState(JSON.stringify(document));
  assert.deepEqual(state.algorithm.graph.nodes.find(node => node.id === "check")!.data, {
    mode: "expression", expression: "state.anchor == 0 && close > 100",
  });
  assert.deepEqual(parseYamlToBuilderState(buildYamlString(state)).state.algorithm.graph.nodes.find(node => node.id === "check")!.data, {
    mode: "expression", expression: "state.anchor == 0 && close > 100",
  });
  document.strategy.graph.nodes[3].data.typo = true;
  assert.throws(() => parseYamlToBuilderState(JSON.stringify(document)), /UNKNOWN_EXECUTION_KEY: strategy.graph.nodes\[3\].data.typo/);
});

test("U7 node data rejects unknown and wrong-kind keys", () => {
  const document = JSON.parse(fs.readFileSync(path.join(fixtures, "F10-state-graph.json"), "utf8")).document;
  normalizeDocument(structuredClone(document));
  for (const key of ["typo", "write_expression"]) {
    const invalid = structuredClone(document);
    invalid.strategy.graph.nodes[0].data[key] = "close";
    assert.throws(() => normalizeDocument(invalid), new RegExp(`UNKNOWN_EXECUTION_KEY: strategy.graph.nodes\\[0\\].data.${key}`));
  }
});

test("U7 actual builder graph and candlestick condition use canonical data", () => {
  const state = parseYamlToBuilderState(fs.readFileSync(path.join(fixtures, "F01-basic-roundtrip.kis.yaml"), "utf8")).state;
  state.algorithm.builderMode = "algorithm_graph";
  state.algorithm.graph = deriveAlgorithmGraphFromLegacy(state);
  const plain = buildYamlString(state);
  assert.doesNotThrow(() => parseYamlToBuilderState(plain));
  if (process.env.U7_BUILDER_OUTPUT) fs.writeFileSync(process.env.U7_BUILDER_OUTPUT, plain);
  state.indicators.push({ id: "pattern", indicatorId: "doji", alias: "pattern", params: {}, output: "value" });
  const condition = state.entry.conditions[0];
  condition.isCandlestick = true;
  condition.candlestickAlias = "pattern";
  condition.candlestickSignal = "detected";
  condition.candleScope = { seriesTarget: "self", timeframe: "1d", reference: "closed_offset", offsetBars: 1 };
  state.algorithm.graph = deriveAlgorithmGraphFromLegacy(state);
  const data = state.algorithm.graph.nodes.find(node => node.id === `entry_condition_${condition.id}`)!.data!;
  assert.deepEqual(data, { mode: "condition", left_type: "indicator", left_indicator_alias: "pattern", left_output: "value", operator: "not_equal", right_type: "value", right_value: 0, series_target: "self", series_timeframe: "1d", candle_reference: "closed_offset", candle_offset_bars: 1 });
  assert.equal(state.algorithm.graph.nodes.find(node => node.id === "indicator_pattern")!.data!.indicator_id, "candle_doji");
  assert.doesNotThrow(() => parseYamlToBuilderState(buildYamlString(state)));
});


test("U7 importer accepts six old presets and two generated saved graphs", () => {
  const spec = JSON.parse(fs.readFileSync(path.join(fixtures, "U7-legacy-builder-decoration.json"), "utf8"));
  assert.equal(spec.cases.length, 8);
  for (const item of spec.cases) {
    const { state } = parseYamlToBuilderState(item.yaml);
    for (const node of state.algorithm.graph.nodes) {
      const expected = item.expected.yaml.plan.nodes[node.id];
      if (expected) {
        // The legacy stage compiler rebuilds its trigger without the document's
        // canonical mode marker; an importer must preserve that marker.
        const data = item.source === "builtin" && node.kind === "trigger"
          ? { ...expected.data, mode: "trigger" } : expected.data;
        assert.deepEqual(node.data, data, `${item.id}/${node.id}`);
      }
    }
    assert.doesNotThrow(() => parseYamlToBuilderState(buildYamlString(state)), item.id);
  }
});
