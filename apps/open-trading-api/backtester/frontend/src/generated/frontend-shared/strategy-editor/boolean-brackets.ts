/**
 * Pure math-bracket boolean grouping helpers for BuilderConditionGroup.
 * Supports recursive groups[] up to MAX_GROUP_DEPTH = 4 (schema contract).
 * Bracket presentation maps nesting depth to ( ) -> { } -> [ ] with color tokens.
 */
import type {
  BuilderCondition,
  BuilderConditionGroup,
  ConditionOperand,
  ConditionOperator,
} from "../strategy/builder-types";
import { PARAM_REF } from "../strategy/constants";

export const MAX_GROUP_DEPTH = 4;
export const DEFAULT_TREND_LOOKBACK = 3;

export type GroupPath = number[];

export interface BracketStyleMeta {
  open: string;
  close: string;
  depthClass: string;
  label: string;
}

/**
 * Bracket style following mathematical nesting convention from innermost outward:
 * height 1 (no nested subgroups) -> ( ), height 2 -> { }, height 3+ -> [ ].
 */
export function bracketStyleForDepth(bracketLevel: number): BracketStyleMeta | null {
  if (bracketLevel <= 0) return null;
  if (bracketLevel === 1) return { open: "(", close: ")", depthClass: "sfe-bracket-depth-1", label: "소괄호 그룹" };
  if (bracketLevel === 2) return { open: "{", close: "}", depthClass: "sfe-bracket-depth-2", label: "중괄호 그룹" };
  return { open: "[", close: "]", depthClass: "sfe-bracket-depth-3", label: "대괄호 그룹" };
}

export function groupKeyForPath(path: GroupPath): string {
  return path.length === 0 ? "root" : `g:${path.join(".")}`;
}

export function getGroupAt(root: BuilderConditionGroup, path: GroupPath): BuilderConditionGroup | undefined {
  let node: BuilderConditionGroup | undefined = root;
  for (const index of path) {
    node = node?.groups?.[index];
  }
  return node;
}

export function updateGroupAt(
  root: BuilderConditionGroup,
  path: GroupPath,
  updater: (group: BuilderConditionGroup) => BuilderConditionGroup,
): BuilderConditionGroup {
  if (path.length === 0) return updater(root);
  const [head, ...rest] = path;
  const children = root.groups;
  if (!children || head < 0 || head >= children.length) return root;
  return {
    ...root,
    groups: children.map((child, idx) => (idx === head ? updateGroupAt(child, rest, updater) : child)),
  };
}

export function canAddChildGroup(path: GroupPath): boolean {
  return path.length + 1 < MAX_GROUP_DEPTH;
}

export function maxSubtreeDepth(group: BuilderConditionGroup): number {
  const children = group.groups ?? [];
  if (children.length === 0) return 1;
  return 1 + Math.max(...children.map(maxSubtreeDepth));
}

export function toggleGroupLogic(root: BuilderConditionGroup, path: GroupPath): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => ({
    ...group,
    logic: group.logic === "AND" ? "OR" : "AND",
  }));
}

export function setGroupLogic(
  root: BuilderConditionGroup,
  path: GroupPath,
  logic: "AND" | "OR",
): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => ({ ...group, logic }));
}

export function toggleGroupNegate(root: BuilderConditionGroup, path: GroupPath): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => {
    const { negate: _prev, ...rest } = group;
    return group.negate ? rest : { ...rest, negate: true };
  });
}

export function toggleConditionNegate(
  root: BuilderConditionGroup,
  path: GroupPath,
  conditionId: string,
): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => ({
    ...group,
    conditions: group.conditions.map((cond) => {
      if (cond.id !== conditionId) return cond;
      if (cond.negate) {
        const next = { ...cond };
        delete next.negate;
        return next;
      }
      return { ...cond, negate: true };
    }),
  }));
}

export interface WrapSelectionResult {
  group: BuilderConditionGroup;
  error?: string;
}

/**
 * Wraps 2+ selected sibling items inside the group at `parentPath` into a new
 * nested subgroup with `logic`. Selection tokens are:
 * - `"cond:<id>"` for a direct condition in `parentPath`
 * - `"grp:<index>"` for a direct child group in `parentPath`
 */
export function wrapSelectedInGroup(
  root: BuilderConditionGroup,
  parentPath: GroupPath,
  selectedKeys: readonly string[],
  logic: "AND" | "OR",
): WrapSelectionResult {
  const parent = getGroupAt(root, parentPath);
  if (!parent) return { group: root, error: "대상 조건 그룹을 찾을 수 없습니다." };

  const condIds = new Set<string>();
  const groupIndices = new Set<number>();
  for (const key of selectedKeys) {
    if (key.startsWith("cond:")) condIds.add(key.slice(5));
    else if (key.startsWith("grp:")) {
      const idx = Number.parseInt(key.slice(4), 10);
      if (Number.isInteger(idx) && idx >= 0 && idx < (parent.groups?.length ?? 0)) {
        groupIndices.add(idx);
      }
    }
  }

  const pickedConds = parent.conditions.filter((c) => condIds.has(c.id));
  const pickedGroups = (parent.groups ?? []).filter((_, idx) => groupIndices.has(idx));
  if (pickedConds.length + pickedGroups.length < 2) {
    return { group: root, error: "괄호로 묶으려면 같은 단계에서 2개 이상 선택해 주세요." };
  }

  const childHeight = pickedGroups.length > 0 ? Math.max(...pickedGroups.map(maxSubtreeDepth)) : 0;
  // parent depth is parentPath.length + 1; wrapped group adds 1 level above picked subtree
  const newDepth = parentPath.length + 2 + childHeight;
  if (newDepth > MAX_GROUP_DEPTH) {
    return { group: root, error: `괄호 중첩은 최대 ${MAX_GROUP_DEPTH}단계까지 가능합니다.` };
  }

  const wrapped: BuilderConditionGroup = {
    logic,
    conditions: pickedConds.map((c) => {
      // Trading nested groups cannot hold stageAction per contract
      const { stageAction: _sa, ...rest } = c;
      void _sa;
      return rest;
    }),
    ...(pickedGroups.length > 0 ? { groups: pickedGroups } : {}),
  };

  const next = updateGroupAt(root, parentPath, (group) => {
    const remainingConds = group.conditions.filter((c) => !condIds.has(c.id));
    const remainingGroups = (group.groups ?? []).filter((_, idx) => !groupIndices.has(idx));
    return {
      ...group,
      conditions: remainingConds,
      groups: [...remainingGroups, wrapped],
    };
  });
  return { group: next };
}

export interface UnwrapCheckResult {
  ok: boolean;
  reason?: string;
}

/**
 * Checks whether dissolving the subgroup at `path` preserves boolean semantics.
 * Negated groups or multi-item groups whose operator differs from their parent
 * cannot be unwrapped without silently changing meaning.
 */
export function canUnwrapGroup(root: BuilderConditionGroup, path: GroupPath): UnwrapCheckResult {
  if (path.length === 0) return { ok: false, reason: "최상위 그룹은 풀 수 없습니다." };
  const target = getGroupAt(root, path);
  const parent = getGroupAt(root, path.slice(0, -1));
  if (!target || !parent) return { ok: false, reason: "대상 그룹을 찾을 수 없습니다." };
  if (target.negate) {
    return { ok: false, reason: "NOT 반전이 켜진 괄호는 풀면 조건 의미가 바뀌므로 먼저 NOT을 끈 뒤 풀어 주세요." };
  }
  const itemCount = target.conditions.length + (target.groups?.length ?? 0);
  if (itemCount > 1 && target.logic !== parent.logic) {
    return {
      ok: false,
      reason: `상위 그룹(${parent.logic})과 논리(${target.logic})가 다른 괄호는 풀면 의미가 바뀝니다. 논리를 맞춘 뒤 풀어 주세요.`,
    };
  }
  return { ok: true };
}

export function tryUnwrapGroup(root: BuilderConditionGroup, path: GroupPath): WrapSelectionResult {
  const check = canUnwrapGroup(root, path);
  if (!check.ok) return { group: root, error: check.reason };
  const target = getGroupAt(root, path)!;
  const parentPath = path.slice(0, -1);
  const index = path[path.length - 1];
  const next = updateGroupAt(root, parentPath, (parent) => {
    const otherGroups = (parent.groups ?? []).filter((_, idx) => idx !== index);
    const mergedGroups = [...otherGroups, ...(target.groups ?? [])];
    const updated: BuilderConditionGroup = {
      ...parent,
      conditions: [...parent.conditions, ...target.conditions],
    };
    if (mergedGroups.length > 0) updated.groups = mergedGroups;
    else delete updated.groups;
    return updated;
  });
  return { group: next };
}

/** Dissolves the subgroup at `path` only when doing so preserves boolean semantics. */
export function unwrapGroup(root: BuilderConditionGroup, path: GroupPath): BuilderConditionGroup {
  return tryUnwrapGroup(root, path).group;
}

export function addChildGroup(
  root: BuilderConditionGroup,
  path: GroupPath,
  logic?: "AND" | "OR",
): BuilderConditionGroup {
  const target = getGroupAt(root, path);
  if (!canAddChildGroup(path) || !target) return root;
  return updateGroupAt(root, path, (group) => ({
    ...group,
    groups: [
      ...(group.groups ?? []),
      { logic: logic ?? (group.logic === "AND" ? "OR" : "AND"), conditions: [] },
    ],
  }));
}

export function removeChildGroup(root: BuilderConditionGroup, path: GroupPath): BuilderConditionGroup {
  if (path.length === 0) return root;
  const parentPath = path.slice(0, -1);
  const index = path[path.length - 1];
  return updateGroupAt(root, parentPath, (group) => {
    const next = (group.groups ?? []).filter((_, idx) => idx !== index);
    const { groups: _old, ...rest } = group;
    void _old;
    return next.length > 0 ? { ...rest, groups: next } : rest;
  });
}

export function addConditionAt(
  root: BuilderConditionGroup,
  path: GroupPath,
  condition: BuilderCondition,
): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => ({
    ...group,
    conditions: [...group.conditions, condition],
  }));
}

export function removeConditionAt(
  root: BuilderConditionGroup,
  path: GroupPath,
  conditionId: string,
): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => ({
    ...group,
    conditions: group.conditions.filter((c) => c.id !== conditionId),
  }));
}

function omitKeys(condition: BuilderCondition, keys: Array<keyof BuilderCondition>): BuilderCondition {
  const next = { ...condition };
  for (const key of keys) delete next[key];
  return next;
}

export function applyOperatorChange(
  condition: BuilderCondition,
  operator: ConditionOperator,
): BuilderCondition {
  const next: BuilderCondition = { ...condition, operator };
  if (operator === "between") {
    const isCalendar = condition.left.type === "calendar" || condition.right.type === "calendar";
    const cleaned = omitKeys(next, ["compareScalar", "compareOperation", "lookbackBars"]);
    return {
      ...cleaned,
      right: { type: "value", value: 0 },
      low: next.low ?? ({ type: "value", value: isCalendar ? 1 : 0 } as ConditionOperand),
      high: next.high ?? ({ type: "value", value: isCalendar ? 5 : 100 } as ConditionOperand),
    };
  }
  if (operator === "rising" || operator === "falling") {
    return {
      ...omitKeys(next, ["low", "high", "compareScalar", "compareOperation", "slopeBars"]),
      right: { type: "value", value: 0 },
      lookbackBars: next.lookbackBars ?? DEFAULT_TREND_LOOKBACK,
    };
  }
  return omitKeys(next, ["low", "high", "lookbackBars"]);
}

export function updateConditionAt(
  root: BuilderConditionGroup,
  path: GroupPath,
  conditionId: string,
  updates: Partial<BuilderCondition>,
): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => ({
    ...group,
    conditions: group.conditions.map((cond) => {
      if (cond.id !== conditionId) return cond;
      const merged = { ...cond, ...updates };
      const result =
        updates.operator !== undefined && updates.operator !== cond.operator
          ? applyOperatorChange(merged, updates.operator)
          : merged;
      for (const key of Object.keys(updates) as Array<keyof BuilderCondition>) {
        if (updates[key] === undefined) delete result[key];
      }
      return result;
    }),
  }));
}

export function setConditionTemporal(
  condition: BuilderCondition,
  kind: "within_bars" | "consecutive_bars" | "",
  bars?: number | string,
): BuilderCondition {
  if (!kind) return omitKeys(condition, ["temporal"]);
  return { ...condition, temporal: { kind, bars: bars ?? condition.temporal?.bars ?? 3 } };
}

export function parseBarsInput(text: string): number | string | undefined {
  const trimmed = text.trim();
  if (!trimmed) return undefined;
  if (/^\d+$/.test(trimmed)) return Number(trimmed);
  return trimmed;
}

export function barsProblem(value: number | string | undefined, min = 1): string | null {
  if (value === undefined) return null;
  if (typeof value === "string") {
    return PARAM_REF.test(value) ? null : `${min}~2000 사이 정수나 $매개변수를 입력하세요.`;
  }
  return Number.isInteger(value) && value >= min && value <= 2000
    ? null
    : `${min}~2000 사이 정수를 입력하세요.`;
}

export interface FormulaToken {
  text: string;
  groupKey?: string;
  isBracket?: boolean;
  depth?: number;
}

/**
 * Generates color-coded math-bracket tokens for a condition tree:
 * e.g. `(A OR B) AND {(C AND D) OR (E AND F)}`.
 */
export function formatBooleanFormulaTokens(
  group: BuilderConditionGroup,
  labelCondition: (condition: BuilderCondition, indexLabel: string) => string,
  path: GroupPath = [],
  counter: { n: number } = { n: 0 },
): FormulaToken[] {
  const items: FormulaToken[][] = [];
  for (const cond of group.conditions) {
    counter.n += 1;
    const code = cond.negate ? `NOT(${labelCondition(cond, `C${counter.n}`)})` : labelCondition(cond, `C${counter.n}`);
    items.push([{ text: code }]);
  }
  (group.groups ?? []).forEach((child, idx) => {
    const childPath = [...path, idx];
    const childTokens = formatBooleanFormulaTokens(child, labelCondition, childPath, counter);
    if (childTokens.length === 0) return;
    const childHeight = maxSubtreeDepth(child);
    const meta = bracketStyleForDepth(childHeight) ?? { open: "(", close: ")", depthClass: "", label: "" };
    const gk = groupKeyForPath(childPath);
    items.push([
      ...(child.negate ? [{ text: "NOT " }] : []),
      { text: meta.open, groupKey: gk, isBracket: true, depth: childHeight },
      ...childTokens,
      { text: meta.close, groupKey: gk, isBracket: true, depth: childHeight },
    ]);
  });

  if (items.length === 0) return [];
  const joiner = group.logic === "OR" ? " OR " : " AND ";
  const out: FormulaToken[] = [];
  items.forEach((part, idx) => {
    if (idx > 0) out.push({ text: joiner });
    out.push(...part);
  });
  return out;
}

export function formatBooleanFormulaPreview(
  group: BuilderConditionGroup,
  labelCondition?: (condition: BuilderCondition, indexLabel: string) => string,
): string {
  const tokens = formatBooleanFormulaTokens(
    group,
    labelCondition ?? ((_c, fallback) => fallback),
  );
  return tokens.map((t) => t.text).join("");
}

export function filterConditionsDeep(
  group: BuilderConditionGroup,
  keep: (condition: BuilderCondition) => boolean,
): BuilderConditionGroup {
  return {
    ...group,
    conditions: group.conditions.filter(keep),
    ...(group.groups ? { groups: group.groups.map((child) => filterConditionsDeep(child, keep)) } : {}),
  };
}

export function countConditionsDeep(group: BuilderConditionGroup | undefined | null): number {
  if (!group) return 0;
  return (
    group.conditions.length +
    (group.groups ?? []).reduce((sum, child) => sum + countConditionsDeep(child), 0)
  );
}
