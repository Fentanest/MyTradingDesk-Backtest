import type {
  BuilderCondition,
  BuilderConditionGroup,
} from "./builder-types";

/** True when a condition group (including nested groups) holds any condition. */
export function hasAnyCondition(group: BuilderConditionGroup | undefined | null): boolean {
  if (!group) return false;
  return group.conditions.length > 0 || (group.groups ?? []).some(hasAnyCondition);
}

/** Back-compat alias used by YAML/graph code. */
export const groupHasContent = hasAnyCondition;

/** Depth-first condition visitor with the owning group and group index path. */
export function walkConditionGroup(
  group: BuilderConditionGroup | undefined | null,
  visit: (condition: BuilderCondition, group: BuilderConditionGroup, path: number[]) => void,
  path: number[] = [],
): void {
  if (!group) return;
  for (const condition of group.conditions) visit(condition, group, path);
  (group.groups ?? []).forEach((child, index) =>
    walkConditionGroup(child, visit, [...path, index]));
}

export interface FlattenedCondition {
  condition: BuilderCondition;
  groupLogic: "AND" | "OR";
  negated: boolean;
}

/** Flatten a nested condition tree preserving effective logic/negation context. */
export function flattenConditionGroup(
  group: BuilderConditionGroup | undefined,
  parentLogic: "AND" | "OR" = group?.logic ?? "AND",
  negated = false,
): FlattenedCondition[] {
  if (!group) return [];
  const rows: FlattenedCondition[] = [];
  const groupNegated = negated || Boolean(group.negate);
  for (const condition of group.conditions) {
    rows.push({ condition, groupLogic: group.logic, negated: groupNegated });
  }
  for (const child of group.groups ?? []) {
    rows.push(...flattenConditionGroup(child, child.logic, groupNegated || child.logic !== parentLogic));
  }
  return rows;
}
