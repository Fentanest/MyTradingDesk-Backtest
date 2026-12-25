import assert from "node:assert/strict";
import test from "node:test";

import type { BuilderCondition, BuilderConditionGroup } from "./builder-types";
import {
  flattenConditionGroup,
  groupHasContent,
  hasAnyCondition,
  walkConditionGroup,
} from "./condition-group";

const condition = (id: string): BuilderCondition => ({
  id,
  left: { type: "price", priceField: "close" },
  operator: "greater_than",
  right: { type: "value", value: 0 },
});

test("hasAnyCondition rejects nested empty groups and accepts deeply nested conditions", () => {
  const nestedEmpty: BuilderConditionGroup = {
    logic: "AND",
    conditions: [],
    groups: [{ logic: "OR", conditions: [], groups: [{ logic: "AND", conditions: [] }] }],
  };
  assert.equal(hasAnyCondition(nestedEmpty), false);
  assert.equal(groupHasContent(nestedEmpty), false);
  assert.equal(hasAnyCondition(undefined), false);

  const deeplyNested: BuilderConditionGroup = {
    logic: "AND",
    conditions: [],
    groups: [{ logic: "OR", conditions: [], groups: [{ logic: "AND", conditions: [condition("c1")] }] }],
  };
  assert.equal(hasAnyCondition(deeplyNested), true);
  assert.equal(groupHasContent(deeplyNested), true);
});

test("flattenConditionGroup and walkConditionGroup traverse nested groups", () => {
  const root: BuilderConditionGroup = {
    logic: "AND",
    conditions: [condition("a")],
    groups: [{ logic: "OR", conditions: [condition("b")] }],
  };
  const rows = flattenConditionGroup(root);
  assert.deepEqual(rows.map((row) => row.condition.id), ["a", "b"]);
  assert.equal(rows[1].groupLogic, "OR");

  const ids: string[] = [];
  const paths: number[][] = [];
  walkConditionGroup(root, (item, _group, path) => {
    ids.push(item.id);
    paths.push(path);
  });
  assert.deepEqual(ids, ["a", "b"]);
  assert.deepEqual(paths, [[], [0]]);
});
