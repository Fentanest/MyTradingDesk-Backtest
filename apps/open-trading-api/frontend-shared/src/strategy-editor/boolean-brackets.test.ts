import test from "node:test";
import assert from "node:assert/strict";
import type { BuilderCondition, BuilderConditionGroup } from "../strategy/builder-types";
import {
  MAX_GROUP_DEPTH,
  addChildGroup,
  bracketStyleForDepth,
  formatBooleanFormulaPreview,
  toggleConditionNegate,
  toggleGroupLogic,
  toggleGroupNegate,
  tryUnwrapGroup,
  unwrapGroup,
  wrapSelectedInGroup,
} from "./boolean-brackets";

const cond = (id: string): BuilderCondition => ({
  id,
  left: { type: "price", priceField: "close" },
  operator: "greater_than",
  right: { type: "value", value: Number(id.replace(/\D/g, "")) || 10 },
});

test("math-bracket grouping builds (A OR B) AND {(C AND D) OR (E AND F)} and formats cleanly", () => {
  const root: BuilderConditionGroup = {
    logic: "AND",
    conditions: [cond("A1"), cond("B2"), cond("C3"), cond("D4"), cond("E5"), cond("F6")],
  };

  // Wrap A1, B2 with OR -> group[0]
  const step1 = wrapSelectedInGroup(root, [], ["cond:A1", "cond:B2"], "OR");
  assert.equal(step1.error, undefined);

  // Wrap C3, D4 with AND -> group[1]
  const step2 = wrapSelectedInGroup(step1.group, [], ["cond:C3", "cond:D4"], "AND");
  assert.equal(step2.error, undefined);

  // Wrap E5, F6 with AND -> group[2]
  const step3 = wrapSelectedInGroup(step2.group, [], ["cond:E5", "cond:F6"], "AND");
  assert.equal(step3.error, undefined);

  // Wrap group[1] and group[2] with OR -> outer brace group
  const step4 = wrapSelectedInGroup(step3.group, [], ["grp:1", "grp:2"], "OR");
  assert.equal(step4.error, undefined);

  const preview = formatBooleanFormulaPreview(step4.group, (c) => c.id.charAt(0));
  assert.equal(preview, "(A OR B) AND {(C AND D) OR (E AND F)}");

  assert.equal(bracketStyleForDepth(0), null);
  assert.equal(bracketStyleForDepth(1)?.open, "(");
  assert.equal(bracketStyleForDepth(2)?.open, "{");
  assert.equal(bracketStyleForDepth(3)?.open, "[");
});

test("unwrap, toggle AND/OR, toggle NOT, and depth-4 guard behave safely", () => {
  let root: BuilderConditionGroup = {
    logic: "AND",
    conditions: [cond("c1"), cond("c2")],
  };
  root = wrapSelectedInGroup(root, [], ["cond:c1", "cond:c2"], "OR").group;
  assert.equal(root.groups?.length, 1);

  root = toggleGroupLogic(root, [0]);
  assert.equal(root.groups?.[0].logic, "AND");

  root = toggleGroupNegate(root, [0]);
  assert.equal(root.groups?.[0].negate, true);

  root = toggleConditionNegate(root, [0], "c1");
  assert.equal(root.groups?.[0].conditions[0].negate, true);
  assert.equal(formatBooleanFormulaPreview(root, (c) => c.id), "NOT (NOT(c1) AND c2)");

  // MAJOR-9: unwrapping a NOT group or differing multi-item logic group is refused
  const refusedNeg = tryUnwrapGroup(root, [0]);
  assert.ok(refusedNeg.error?.includes("NOT"));
  assert.equal(refusedNeg.group.groups?.length, 1);
  assert.equal(unwrapGroup(root, [0]).groups?.length, 1);

  const orInsideAnd: BuilderConditionGroup = {
    logic: "AND",
    conditions: [cond("c0")],
    groups: [{ logic: "OR", conditions: [cond("c1"), cond("c2")] }],
  };
  const refusedLogic = tryUnwrapGroup(orInsideAnd, [0]);
  assert.ok(refusedLogic.error?.includes("논리"));
  assert.equal(refusedLogic.group.groups?.length, 1);

  // Turning off NOT (logic is already AND, matching parent) lets unwrap succeed cleanly
  const safeRoot = toggleGroupNegate(root, [0]);
  const unwrapped = unwrapGroup(safeRoot, [0]);
  assert.equal(unwrapped.groups, undefined);
  assert.equal(unwrapped.conditions.length, 2);

  // Build max depth 4 tree: root(1) -> g(2) -> g(3) -> g(4)
  let deep: BuilderConditionGroup = { logic: "AND", conditions: [cond("a"), cond("b")] };
  deep = addChildGroup(deep, []);
  deep = addChildGroup(deep, [0]);
  deep = addChildGroup(deep, [0, 0]);
  const rejected = addChildGroup(deep, [0, 0, 0]);
  assert.equal(rejected.groups?.[0].groups?.[0].groups?.[0].groups, undefined);

  // Wrapping a depth-3 subtree inside root would require depth 5 -> blocked
  const wrapDeep = wrapSelectedInGroup(
    { ...deep, conditions: [cond("x")] },
    [],
    ["cond:x", "grp:0"],
    "OR",
  );
  assert.ok(wrapDeep.error?.includes(String(MAX_GROUP_DEPTH)));
});
