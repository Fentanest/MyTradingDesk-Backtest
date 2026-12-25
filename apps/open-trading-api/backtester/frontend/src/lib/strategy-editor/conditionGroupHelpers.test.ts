import assert from "node:assert/strict";
import test from "node:test";

import yaml from "js-yaml";

import type { BuilderCondition, BuilderConditionGroup } from "@/generated/frontend-shared/strategy/builder-types";
import { parseYamlToBuilderState } from "@/generated/frontend-shared/strategy/yamlImporter";
import { buildYamlString } from "@/generated/frontend-shared/strategy/yamlSerializer";
import { builderReducer } from "@/hooks/useStrategyBuilder";
import {
  MAX_GROUP_DEPTH,
  addChildGroup,
  addConditionAt,
  applyConditionUpdate,
  barsProblem,
  canAddChildGroup,
  canUseStageAction,
  hasAnyCondition,
  parseBarsInput,
  removeChildGroup,
  setConditionTemporal,
  setGroupNegate,
  stripNestedStageActions,
  updateConditionAt,
} from "./conditionGroupHelpers";

const cond = (id: string, extra: Partial<BuilderCondition> = {}): BuilderCondition => ({
  id,
  left: { type: "indicator", indicatorAlias: "rsi_1", indicatorOutput: "value" },
  operator: "greater_than",
  right: { type: "value", value: 30 },
  ...extra,
});
const empty = (): BuilderConditionGroup => ({ logic: "AND", conditions: [] });

const BASE = `
version: "1.2"
metadata: { name: s1c2, description: d, tags: [] }
strategy:
  id: s1c2
  category: custom
  indicators:
    - { id: rsi, alias: rsi_1, params: { period: 14 } }
  params:
    n: { default: 3 }
  entry:
    logic: AND
    conditions:
      - { indicator: rsi_1, operator: greater_than, compare_to: 1 }
  exit: { logic: OR, conditions: [ { indicator: rsi_1, operator: less_than, compare_to: 1 } ] }
`;

test("그룹 깊이 1→4 생성은 허용하고 5단계는 막는다", () => {
  let root = empty();
  const path: number[] = [];
  for (let depth = 1; depth < MAX_GROUP_DEPTH; depth++) {
    assert.ok(canAddChildGroup(path));
    root = addChildGroup(root, path);
    path.push(0);
  }
  assert.equal(path.length + 1, MAX_GROUP_DEPTH);
  assert.equal(canAddChildGroup(path), false);
  assert.deepEqual(addChildGroup(root, path), root);
});

test("하위 그룹 삭제는 빈 groups 키를 남기지 않는다", () => {
  const root = addChildGroup(empty(), []);
  const removed = removeChildGroup(root, [0]);
  assert.equal("groups" in removed, false);
});

test("trading 중첩 그룹은 stageAction 을 둘 수 없고 값은 걷어낸다", () => {
  assert.equal(canUseStageAction("trading", []), true);
  assert.equal(canUseStageAction("trading", [0]), false);
  assert.equal(canUseStageAction("entry", []), false);
  const stageAction = { type: "scale_in" as const, sizingBasis: "strategy_default" as const, value: 1 };
  const root: BuilderConditionGroup = { logic: "AND", conditions: [cond("top", { stageAction })], groups: [{ logic: "OR", conditions: [cond("nested", { stageAction })] }] };
  const out = stripNestedStageActions(root);
  assert.ok(out.conditions[0].stageAction);
  assert.equal(out.groups![0].conditions[0].stageAction, undefined);
  const reduced = builderReducer(
    { entry: empty(), exit: empty(), indicators: [] } as never,
    { type: "SET_TRADING_GROUP", payload: root },
  );
  assert.equal(reduced.trading!.groups![0].conditions[0].stageAction, undefined);
});

test("연산자 전환은 불필요한 필드를 정리한다", () => {
  const between = applyConditionUpdate(cond("a", { compareOperation: "mul", compareScalar: 2 }), { operator: "between" });
  assert.equal(between.compareScalar, undefined);
  assert.equal(between.compareOperation, undefined);
  assert.deepEqual(between.low, { type: "value", value: 0 });
  assert.deepEqual(between.high, { type: "value", value: 100 });
  const back = applyConditionUpdate(between, { operator: "greater_than" });
  assert.equal("low" in back, false);
  assert.equal("high" in back, false);
  const rising = applyConditionUpdate(back, { operator: "rising" });
  assert.equal(rising.lookbackBars, 3);
  const afterRising = applyConditionUpdate(rising, { operator: "greater_than" });
  assert.equal("lookbackBars" in afterRising, false);
  const trendWithSlope = applyConditionUpdate(cond("s", { slopeBars: 4 }), { operator: "falling" });
  assert.equal("slopeBars" in trendWithSlope, false);
});

test("negate·temporal 은 없음으로 되돌리면 키가 사라진다", () => {
  const withTemporal = setConditionTemporal(cond("t"), "within_bars", 5);
  assert.deepEqual(withTemporal.temporal, { kind: "within_bars", bars: 5 });
  assert.equal("temporal" in setConditionTemporal(withTemporal, ""), false);
  assert.equal("negate" in applyConditionUpdate(cond("n", { negate: true }), { negate: undefined }), false);
  assert.equal("negate" in setGroupNegate({ ...empty(), negate: true }, [], false), false);
});

test("hasAnyCondition 은 중첩 그룹의 조건까지 본다", () => {
  assert.equal(hasAnyCondition(empty()), false);
  assert.equal(hasAnyCondition({ logic: "AND", conditions: [], groups: [empty(), { logic: "OR", conditions: [cond("x")] }] }), true);
  assert.equal(hasAnyCondition({ logic: "AND", conditions: [], groups: [empty(), { logic: "OR", conditions: [], groups: [empty()] }] }), false);
});

test("검증 오류는 루트가 비어도 중첩 그룹에 조건이 있으면 진입 조건 오류를 내지 않는다", () => {
  const base = parseYamlToBuilderState(BASE).state;
  const state = builderReducer(base, { type: "SET_ENTRY_GROUP", payload: { logic: "AND", conditions: [], groups: [{ logic: "OR", conditions: [cond("x")] }] } });
  assert.equal(state.entry.conditions.length, 0);
  assert.equal(hasAnyCondition(state.entry), true);
});

test("봉 수 입력 해석·검사", () => {
  assert.equal(parseBarsInput(""), undefined);
  assert.equal(parseBarsInput("7"), 7);
  assert.equal(parseBarsInput("$n"), "$n");
  assert.equal(barsProblem(2, 2), null);
  assert.equal(barsProblem(1, 2) !== null, true);
  assert.equal(barsProblem(2001, 1) !== null, true);
  assert.equal(barsProblem("$n", 2), null);
  assert.equal(barsProblem("n", 2) !== null, true);
});

test("5축 조합을 헬퍼로 만들어 YAML 로 내보내고 다시 가져와도 같다", () => {
  let root: BuilderConditionGroup = { logic: "AND", conditions: [cond("c1", { negate: true, temporal: { kind: "within_bars", bars: "$n" } })] };
  root = updateConditionAt(root, [], "c1", { operator: "between", low: { type: "value", value: 30 }, high: { type: "indicator", indicatorAlias: "rsi_1", indicatorOutput: "value" } });
  root = addConditionAt(root, [], cond("c2", { operator: "greater_than", slopeBars: 4 }));
  root = addConditionAt(root, [], cond("c3"));
  root = updateConditionAt(root, [], "c3", { operator: "rising", lookbackBars: 3 });
  root = addConditionAt(root, [], cond("c4", { left: { type: "calendar", calendarField: "weekday" }, operator: "not_equal", right: { type: "value", value: 5 } }));
  root = addChildGroup(root, []);
  root = addConditionAt(root, [0], cond("n1", { left: { type: "calendar", calendarField: "weekday" }, operator: "between", low: { type: "value", value: 1 }, high: { type: "value", value: 5 }, right: { type: "value", value: 0 } }));
  root = setGroupNegate(root, [0], true);
  root = setGroupNegate(root, [], true);
  root = addChildGroup(root, [0]);
  root = addConditionAt(root, [0, 0], cond("n2", { negate: true }));

  const base = parseYamlToBuilderState(BASE).state;
  const first = buildYamlString({ ...base, entry: root });
  const parsed = parseYamlToBuilderState(first).state;
  assert.equal(parsed.entry.negate, true);
  assert.equal(parsed.entry.groups?.[0].negate, true);
  assert.equal(parsed.entry.groups?.[0].groups?.[0].conditions[0].negate, true);
  assert.equal(parsed.entry.conditions[1].slopeBars, 4);
  assert.equal(parsed.entry.conditions[2].lookbackBars, 3);
  assert.equal(parsed.entry.conditions[3].left.type, "calendar");
  const second = buildYamlString(parsed);
  assert.deepEqual(yaml.load(second), yaml.load(first));
  const entry = (yaml.load(first) as { strategy: { entry: { groups: unknown[] } } }).strategy.entry;
  assert.equal(entry.groups.length, 1);
});

test("hasAnyCondition은 중첩 빈 그룹을 비어 있다고 보고 깊은 실제 조건은 인식한다", () => {
  const nestedEmpty: BuilderConditionGroup = {
    logic: "AND",
    conditions: [],
    groups: [{ logic: "OR", conditions: [], groups: [{ logic: "AND", conditions: [] }] }],
  };
  assert.equal(hasAnyCondition(nestedEmpty), false);
  const deeplyNested: BuilderConditionGroup = {
    logic: "AND",
    conditions: [],
    groups: [{ logic: "OR", conditions: [], groups: [{ logic: "AND", conditions: [cond("deep")] }] }],
  };
  assert.equal(hasAnyCondition(deeplyNested), true);
});
