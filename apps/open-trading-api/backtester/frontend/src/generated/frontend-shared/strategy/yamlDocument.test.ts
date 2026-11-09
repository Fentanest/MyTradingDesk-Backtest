import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import yaml from "js-yaml";
import { parseYamlToBuilderState } from "./yamlImporter";
import { buildYamlString } from "./yamlSerializer";

type FixtureDocument = {
  metadata?: Record<string, string | Date>;
  strategy: { entry: { conditions: Array<Record<string, unknown> & { operator: string }> } };
  version?: string;
  risk?: unknown;
};

function semanticTree(text: string) {
  const doc = yaml.load(text) as FixtureDocument;
  for (const key of ["created_at", "updated_at"]) {
    const value = doc.metadata?.[key];
    if (value != null) doc.metadata![key] = new Date(value instanceof Date ? value.getTime() : value).toISOString();
  }
  return doc;
}

const fixtures = path.resolve(process.cwd(), "../../../../contracts/strategy/fixtures");
const names = ["F01-basic-roundtrip", "F04-indicator-references", "F08-legacy-stage"];
for (const name of names) test(`document roundtrip ${name}`, () => {
  const original = fs.readFileSync(path.join(fixtures, `${name}.kis.yaml`), "utf8");
  const state = parseYamlToBuilderState(original).state;
  const saved = buildYamlString(state);
  const reloaded = buildYamlString(parseYamlToBuilderState(saved).state);
  assert.deepEqual(semanticTree(saved), semanticTree(reloaded));
  if (name.startsWith("F04")) {
    assert.equal(state.stateScope, "per_symbol"); // 1.2: F04 scope strategy → per_symbol
    assert.equal(state.indicators[0].alias, "sma_1");
    assert.equal(state.exit.conditions[0].left.indicatorOutput, "bear");
    assert.equal(state.algorithm.runtimeParams[0].type, "select");
    assert.deepEqual(state.algorithm.runtimeParams[0].options, [{value: "sma", label: "단순"}, {value: "ema", label: "지수"}]);
  }
  if (process.env.P6_ROUNDTRIP_DIR) {
    fs.writeFileSync(path.join(process.env.P6_ROUNDTRIP_DIR, `builder-${name}.kis.yaml`), saved);
    if (process.env.P6_CROSS_CHECK) for (const source of ["python", "rust"]) {
      const input = fs.readFileSync(path.join(process.env.P6_ROUNDTRIP_DIR, `${source}-${name}.kis.yaml`), "utf8");
      const cross = buildYamlString(parseYamlToBuilderState(input).state);
      const twice = buildYamlString(parseYamlToBuilderState(cross).state);
      assert.deepEqual(semanticTree(cross), semanticTree(twice));
      assert.deepEqual(semanticTree(cross), semanticTree(saved));
    }
  }
});
for (const [extra, code] of [
  [{output: "signal", indicator_output: "histogram"}, "OUTPUT_ALIAS_CONFLICT"],
  [{typo: true}, "UNKNOWN_EXECUTION_KEY"],
  [{operator: "greater_than_or_equal"}, "OPERATOR_UNSUPPORTED"],
] as const) test(`document rejects ${code}`, () => {
  const doc = yaml.load(fs.readFileSync(path.join(fixtures, "F01-basic-roundtrip.kis.yaml"), "utf8")) as FixtureDocument;
  Object.assign(doc.strategy.entry.conditions[0], extra);
  assert.throws(() => parseYamlToBuilderState(yaml.dump(doc)), new RegExp(code));
});

for (const name of ["F02-rhs-operator", "F05-first-cross"]) test(`U2 condition fields survive ${name}`, () => {
  const source = fs.readFileSync(path.join(fixtures, `${name}.kis.yaml`), "utf8");
  const input = semanticTree(source);
  const state = parseYamlToBuilderState(source).state;
  const output = semanticTree(buildYamlString(state));
  for (const [i, condition] of input.strategy.entry.conditions.entries()) {
    const saved = output.strategy.entry.conditions[i];
    for (const key of ["indicator", "compare_to", "value", "compare_scalar", "compare_operation", "candle_reference", "candle_offset_bars"]) {
      if (key in condition) assert.deepEqual(saved[key], condition[key], `${i}.${key}`);
    }
    assert.equal(saved.operator, ["equals", "=="].includes(condition.operator) ? "equal" : condition.operator);
  }
});

// SPL 계약 1.2: F18 builder_import 기대(코드·경로 정확히), F15~F17 risk 왕복.
const readJson = (name: string) => JSON.parse(fs.readFileSync(path.join(fixtures, name), "utf8"));
const f18Documents = new Map<string, unknown>(readJson("F18-scope-write-reject.json").cases.map((c: { id: string; document: unknown }) => [c.id, c.document]));
for (const c of readJson("F18-scope-write-reject.expected.json").cases) test(`F18 builder_import ${c.id}`, () => {
  const source = yaml.dump(f18Documents.get(c.id));
  const expected = c.expected.builder_import;
  if (expected.result === "accepted") {
    parseYamlToBuilderState(source);
    return;
  }
  const first = `${expected.code}: ${expected.path}`; // 「: 상세」는 비교하지 않음(F18 comparison)
  assert.throws(() => parseYamlToBuilderState(source), (error: Error) => error.message === first || error.message.startsWith(`${first}: `));
});

test("F15~F17 1.2 risk survives builder import/export", () => {
  for (const name of ["F15-protect-exit", "F16-daily-buys", "F17-bull-partial-sell"]) {
    for (const c of readJson(`${name}.json`).cases) {
      const saved = yaml.load(buildYamlString(parseYamlToBuilderState(yaml.dump(c.document)).state)) as FixtureDocument;
      assert.equal(saved.version, "1.2");
      assert.deepEqual(saved.risk, c.document.risk, c.id);
    }
  }
});

test("first error order: removed risk key before existing structure checks", () => {
  const doc = { version: "1.2", metadata: {}, strategy: { id: "x" }, risk: { adaptive_exit: { enabled: false } } };
  assert.throws(() => parseYamlToBuilderState(yaml.dump(doc)), (error: Error) => error.message === "RISK_LEGACY_KEY_REMOVED: risk.adaptive_exit");
});

test("structure stage: non-mapping params/risk blocks are rejected with path, after removed risk keys", () => {
  const doc = (extra: object) => yaml.dump({ version: "1.2", metadata: { name: "x" }, strategy: { id: "x" }, ...extra });
  const message = (source: string) => { try { parseYamlToBuilderState(source); return "accepted"; } catch (error) { return (error as Error).message; } };
  assert.equal(message(doc({ strategy: { id: "x", params: "bad" }, risk: { adaptive_exit: { enabled: false } } })), "RISK_LEGACY_KEY_REMOVED: risk.adaptive_exit");
  assert.equal(message(doc({ strategy: { id: "x", params: "bad" } })), "EXECUTION_TYPE_MISMATCH: strategy.params: expected mapping");
  assert.equal(message(doc({ risk: { profit_protect: "oops" } })), "EXECUTION_TYPE_MISMATCH: risk.profit_protect: expected mapping");
});

test("document import/export preserves daily 265 independently of execution target limits", () => {
  const source = fs.readFileSync(path.join(fixtures, "F06-daily-ma-limit.wts.kis.yaml"), "utf8");
  const { state, validationErrors } = parseYamlToBuilderState(source);
  assert.deepEqual(validationErrors, []);
  const saved = yaml.load(buildYamlString(state)) as { strategy: { params: { p: { default: number } } } };
  assert.equal(saved.strategy.params.p.default, 265);
});
