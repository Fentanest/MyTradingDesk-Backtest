import assert from "node:assert/strict";
import test from "node:test";

import yaml from "js-yaml";

import { createInitialAlgorithmState, deriveAlgorithmGraphFromLegacy, graphToStageBuilder } from "./algorithmGraph";
import { NODE_DATA_KEYS_BY_KIND } from "./yamlNormalization";
import { parseYamlToBuilderState } from "./yamlImporter";
import { buildYamlString } from "./yamlSerializer";

const doc = (entry: string, exit = "{ logic: OR, conditions: [] }") => `
version: "1.2"
metadata: { name: expr, description: d, tags: [] }
strategy:
  id: expr
  category: custom
  indicators:
    - { id: rsi, alias: rsi_1, params: { period: 14 } }
  params:
    n: { default: 3 }
  entry:
${entry}
  exit: ${exit}
`;

const condition = (line: string) => `      - ${line}`;
const wrap = (body: string) => `    logic: AND\n${body}`;
const parse = (entry: string) => parseYamlToBuilderState(doc(entry)).state;
const fails = (entry: string, code: string) => assert.throws(() => parse(entry), new RegExp(`^Error: ${code}|^${code}`));

test("5축 왕복: negate·중첩 groups·between·temporal·rising·slope_bars·weekday 가 무손실이다", () => {
  const entry = wrap(`    negate: true
    conditions:
${condition("{ indicator: rsi_1, operator: between, compare_low: 30, compare_high: 70, negate: true, temporal: { kind: within_bars, bars: $n } }")}
${condition("{ indicator: rsi_1, operator: rising, lookback_bars: 3 }")}
${condition("{ indicator: rsi_1, operator: greater_than, compare_to: 10, slope_bars: 4 }")}
${condition("{ indicator: weekday, operator: not_equal, value: 5 }")}
    groups:
      - logic: OR
        negate: true
        conditions:
${condition("{ indicator: close, operator: between, compare_low: rsi_1, compare_high: 100000 }").replace(/^/gm, "    ")}
        groups: []`);
  const state = parse(entry);
  assert.equal(state.entry.negate, true);
  assert.equal(state.entry.groups?.[0].conditions[0].high?.value, 100000);
  assert.equal(state.entry.conditions[3].left.type, "calendar");
  const out = yaml.load(buildYamlString(state)) as { strategy: { entry: unknown } };
  const expected = (yaml.load(doc(entry)) as { strategy: { entry: Record<string, unknown> } }).strategy.entry;
  assert.deepEqual(out.strategy.entry, expected);
});

test("평탄 conditions 문서는 groups/negate 키 없이 그대로 내보낸다", () => {
  const yamlText = buildYamlString(parse(wrap(`    conditions:\n${condition("{ indicator: rsi_1, operator: greater_than, compare_to: 30 }")}`)));
  assert.ok(!/groups|negate|temporal/.test(yamlText));
});

test("깊이 5 그룹은 CONDITION_GROUP_DEPTH_EXCEEDED 로 거절한다(깊이 4는 허용)", () => {
  const nest = (depth: number): string => depth === 0 ? "{ logic: AND, conditions: [] }" : `{ logic: AND, conditions: [], groups: [${nest(depth - 1)}] }`;
  assert.doesNotThrow(() => parse(`    groups: [${nest(2)}]`));
  assert.throws(() => parse(`    groups: [${nest(3)}]`), /CONDITION_GROUP_DEPTH_EXCEEDED: strategy\.entry\.groups\[0\]\.groups\[0\]\.groups\[0\]\.groups\[0\]/);
});

test("잘못된 between·temporal·trend·negate 는 정해진 코드로 거절한다", () => {
  const one = (c: string) => wrap(`    conditions:\n${condition(c)}`);
  const base = "indicator: rsi_1";
  const cases: Array<[string, string]> = [
    [`{ ${base}, operator: between, compare_low: 1 }`, "BETWEEN_BOUNDS_MISSING: strategy.entry.conditions[0]"],
    [`{ ${base}, operator: between, compare_low: 1, compare_high: 2, value: 3 }`, "RHS_AMBIGUOUS"],
    [`{ ${base}, operator: between, compare_low: 1, compare_high: 2, compare_scalar: 2 }`, "BETWEEN_SCALAR_UNSUPPORTED"],
    [`{ ${base}, operator: between, compare_low: 9, compare_high: 2 }`, "BETWEEN_BOUNDS_INVALID"],
    [`{ ${base}, operator: greater_than, compare_to: 1, compare_low: 1 }`, "BETWEEN_BOUNDS_UNEXPECTED"],
    [`{ ${base}, operator: greater_than, compare_to: 1, temporal: { kind: sometimes, bars: 2 } }`, "TEMPORAL_INVALID"],
    [`{ ${base}, operator: greater_than, compare_to: 1, temporal: { kind: within_bars, bars: 0 } }`, "TEMPORAL_INVALID"],
    [`{ ${base}, operator: rising, lookback_bars: 1 }`, "TREND_LOOKBACK_INVALID"],
    [`{ ${base}, operator: rising }`, "TREND_LOOKBACK_INVALID"],
    [`{ ${base}, operator: greater_than, compare_to: 1, lookback_bars: 3 }`, "TREND_LOOKBACK_UNEXPECTED"],
    [`{ ${base}, operator: greater_than, compare_to: 1, slope_bars: 1 }`, "SLOPE_BARS_INVALID"],
    [`{ ${base}, operator: falling, lookback_bars: 3, compare_to: 1 }`, "RHS_UNEXPECTED"],
    [`{ ${base}, operator: greater_than, compare_to: 1, negate: "yes" }`, "EXECUTION_TYPE_MISMATCH: strategy.entry.conditions[0].negate: expected boolean"],
  ];
  for (const [c, code] of cases) assert.throws(() => parse(one(c)), (e: Error) => e.message.startsWith(code), c);
  void fails;
});

test("그래프 노드는 5축 필드와 weekday 달력 피연산자를 담고 NODE_DATA_KEYS 에 모두 허용된다", () => {
  const state = parse(wrap(`    conditions:
${condition("{ indicator: weekday, operator: between, compare_low: 1, compare_high: 5, negate: true, temporal: { kind: consecutive_bars, bars: 2 } }")}`));
  const graph = deriveAlgorithmGraphFromLegacy({ ...state, entry: state.entry });
  const node = graph.nodes.find((n) => n.id.startsWith("entry_condition_"))!;
  assert.equal(node.data?.left_type, "calendar");
  assert.equal(node.data?.left_calendar_field, "weekday");
  assert.equal(node.data?.low_value, 1);
  assert.equal(node.data?.temporal_kind, "consecutive_bars");
  const allowed = new Set(NODE_DATA_KEYS_BY_KIND.condition.split(" "));
  for (const key of Object.keys(JSON.parse(JSON.stringify(node.data)))) assert.ok(allowed.has(key), key);
});

// ---- S1-D: graphToStageBuilder 무손실 역변환 ----
const roundTrip = (entry: string, exit?: string) => {
  const state = parseYamlToBuilderState(doc(entry, exit)).state;
  const algorithm = { ...state.algorithm, graph: createInitialAlgorithmState(state).graph };
  // 원본 단계 모델을 비워 그래프만으로 복원되는지 본다(원본 재사용 경로 배제).
  const blank = { logic: "AND" as const, conditions: [] };
  const result = graphToStageBuilder({ ...state, indicators: [], entry: blank, trading: undefined, exit: blank, algorithm });
  return { state, algorithm, result };
};

test("graphToStageBuilder: 5축 전략이 stage_builder → 그래프 → 역변환 → YAML 로 100% 무손실이다", () => {
  const entry = wrap(`    negate: true
    conditions:
${condition("{ indicator: rsi_1, operator: between, compare_low: 30, compare_high: 70, negate: true, temporal: { kind: within_bars, bars: $n } }")}
${condition("{ indicator: rsi_1, operator: rising, lookback_bars: 3 }")}
${condition("{ indicator: rsi_1, operator: greater_than, compare_to: 10, slope_bars: 4 }")}
${condition("{ indicator: weekday, operator: not_equal, compare_to: 5 }")}
    groups:
      - logic: OR
        negate: true
        conditions:
${condition("{ indicator: close, operator: between, compare_low: rsi_1, compare_high: 100000 }").replace(/^/gm, "    ")}`);
  const { state, algorithm, result } = roundTrip(entry);
  assert.equal(result.ok, true);
  if (!result.ok) return;
  const back = { ...state, indicators: result.indicators, entry: result.entry, trading: result.trading, exit: result.exit, algorithm: { ...algorithm, builderMode: "stage_builder" as const } };
  assert.equal(buildYamlString(back), buildYamlString(state));
});

test("graphToStageBuilder: 원본 단계 모델이 있으면 그대로 복귀하고 기본 전략도 무손실이다", () => {
  const entry = wrap(`    conditions:\n${condition("{ indicator: rsi_1, operator: greater_than, compare_to: 30 }")}`);
  const state = parseYamlToBuilderState(doc(entry)).state;
  const algorithm = createInitialAlgorithmState(state);
  const result = graphToStageBuilder({ ...state, algorithm });
  assert.equal(result.ok, true);
  if (result.ok) assert.deepEqual(result.entry, state.entry);
});

test("graphToStageBuilder: 표현식·state 쓰기·loop·비표준 트리거·고아 노드는 구체 사유로 거절한다", () => {
  const entry = wrap(`    conditions:\n${condition("{ indicator: rsi_1, operator: greater_than, compare_to: 30 }")}`);
  const state = parseYamlToBuilderState(doc(entry)).state;
  const algorithm = createInitialAlgorithmState(state);
  const g = algorithm.graph;
  const run = (graph: typeof g) => graphToStageBuilder({ ...state, algorithm: { ...algorithm, graph } });
  const failed = (graph: typeof g) => {
    const r = run(graph);
    assert.equal(r.ok, false);
    return r.ok ? [] : r.reasons;
  };
  assert.equal(run(g).ok, true);

  const pos = { x: 0, y: 0 };
  let reasons = failed({ ...g, nodes: [...g.nodes, { id: "expr1", kind: "condition", title: "e", position: pos, data: { mode: "expression", expression: "close > open" } }] });
  assert.ok(reasons.some((r) => r.nodeId === "expr1" && /표현식/.test(r.message)));

  reasons = failed({ ...g, nodes: [...g.nodes, { id: "w1", kind: "state", title: "w", position: pos, data: { state_action: "write", variable: "x" } }] });
  assert.ok(reasons.some((r) => r.nodeId === "w1" && /상태 변수 쓰기/.test(r.message)));

  reasons = failed({ ...g, edges: [...g.edges, { id: "loop1", source: "action_sell", target: "action_buy", branch: "loop" }] });
  assert.ok(reasons.some((r) => r.edgeId === "loop1" && /loop/.test(r.message)));

  reasons = failed({
    ...g,
    entrypoints: [...g.entrypoints, { id: "trigger_bar_close", trigger: "quote_tick" }],
  });
  assert.ok(reasons.some((r) => /비표준 트리거/.test(r.message)));

  reasons = failed({ ...g, nodes: [...g.nodes, { id: "orphan", kind: "action", title: "o", position: pos, data: { action: "buy" } }] });
  assert.ok(reasons.some((r) => r.nodeId === "orphan"));

  reasons = failed({ ...g, edges: g.edges.filter((e) => e.id !== "edge_buy_state") });
  assert.ok(reasons.some((r) => r.edgeId === "edge_buy_state"));
});
