/**
 * 조건 그룹(중첩 groups[]·negate)과 조건 연산자 전환의 순수 헬퍼.
 * 저장 형식의 정본은 contracts/strategy 이며, 여기서는 편집 중 상태를 계약과 맞게 유지한다.
 * 그룹 위치는 루트에서 groups[] 인덱스를 따라가는 경로(number[])다. 루트 = [].
 */
import type {
  BuilderCondition,
  BuilderConditionGroup,
  ConditionOperand,
  ConditionOperator,
} from "@/generated/frontend-shared/strategy/builder-types";

/** 루트=깊이 1, 최대 4(contracts: CONDITION_GROUP_DEPTH_EXCEEDED). */
export const MAX_GROUP_DEPTH = 4;
export const DEFAULT_TREND_LOOKBACK = 3;
export const WEEKDAY_LABELS: Record<number, string> = { 1: "월", 2: "화", 3: "수", 4: "목", 5: "금", 6: "토", 7: "일" };
export const WEEKDAY_FULL_LABELS: Record<number, string> = {
  1: "월요일",
  2: "화요일",
  3: "수요일",
  4: "목요일",
  5: "금요일",
  6: "토요일",
  7: "일요일",
};

/** 달력(요일 1=월 … 7=일) 비교에 의미가 있는 연산자만 노출한다. */
export const CALENDAR_OPERATORS: readonly ConditionOperator[] = [
  "equals",
  "not_equal",
  "between",
  "greater_equal",
  "less_equal",
];

export type GroupPath = number[];

export function hasAnyCondition(group: BuilderConditionGroup | undefined | null): boolean {
  if (!group) return false;
  return group.conditions.length > 0 || (group.groups ?? []).some(hasAnyCondition);
}

export function getGroupAt(root: BuilderConditionGroup, path: GroupPath): BuilderConditionGroup | undefined {
  let node: BuilderConditionGroup | undefined = root;
  for (const index of path) node = node?.groups?.[index];
  return node;
}

/** 경로의 그룹을 갱신한 새 루트를 돌려준다. 경로가 없으면 루트를 그대로 돌려준다. */
export function updateGroupAt(
  root: BuilderConditionGroup,
  path: GroupPath,
  updater: (group: BuilderConditionGroup) => BuilderConditionGroup,
): BuilderConditionGroup {
  if (path.length === 0) return updater(root);
  const [head, ...rest] = path;
  const children = root.groups;
  if (!children || head < 0 || head >= children.length) return root;
  return { ...root, groups: children.map((child, i) => (i === head ? updateGroupAt(child, rest, updater) : child)) };
}

/** 깊이(루트=1)가 상한 미만인 그룹에만 하위 그룹을 추가할 수 있다. */
export function canAddChildGroup(path: GroupPath): boolean {
  return path.length + 1 < MAX_GROUP_DEPTH;
}

export function addChildGroup(root: BuilderConditionGroup, path: GroupPath): BuilderConditionGroup {
  if (!canAddChildGroup(path) || !getGroupAt(root, path)) return root;
  return updateGroupAt(root, path, (group) => ({
    ...group,
    groups: [...(group.groups ?? []), { logic: group.logic === "AND" ? "OR" : "AND", conditions: [] }],
  }));
}

export function removeChildGroup(root: BuilderConditionGroup, path: GroupPath): BuilderConditionGroup {
  if (path.length === 0) return root;
  const parentPath = path.slice(0, -1);
  const index = path[path.length - 1];
  return updateGroupAt(root, parentPath, (group) => {
    const next = (group.groups ?? []).filter((_, i) => i !== index);
    const { groups: _removed, ...rest } = group;
    return next.length > 0 ? { ...rest, groups: next } : rest;
  });
}

export function setGroupLogic(root: BuilderConditionGroup, path: GroupPath, logic: "AND" | "OR"): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => ({ ...group, logic }));
}

/** negate 는 켤 때만 true 로 두고, 끌 때는 키를 지운다. */
export function setGroupNegate(root: BuilderConditionGroup, path: GroupPath, negate: boolean): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => {
    const { negate: _old, ...rest } = group;
    return negate ? { ...rest, negate: true } : rest;
  });
}

export function addConditionAt(root: BuilderConditionGroup, path: GroupPath, condition: BuilderCondition): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => ({ ...group, conditions: [...group.conditions, condition] }));
}

export function removeConditionAt(root: BuilderConditionGroup, path: GroupPath, id: string): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => ({ ...group, conditions: group.conditions.filter((c) => c.id !== id) }));
}

export function reorderConditionsAt(root: BuilderConditionGroup, path: GroupPath, conditions: BuilderCondition[]): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => ({ ...group, conditions }));
}

export function updateConditionAt(
  root: BuilderConditionGroup,
  path: GroupPath,
  id: string,
  updates: Partial<BuilderCondition>,
): BuilderConditionGroup {
  return updateGroupAt(root, path, (group) => ({
    ...group,
    conditions: group.conditions.map((c) => (c.id === id ? applyConditionUpdate(c, updates) : c)),
  }));
}

function omit(condition: BuilderCondition, keys: Array<keyof BuilderCondition>): BuilderCondition {
  const next = { ...condition };
  for (const key of keys) delete next[key];
  return next;
}

export function defaultBetweenBounds(): { low: ConditionOperand; high: ConditionOperand } {
  return { low: { type: "value", value: 0 }, high: { type: "value", value: 100 } };
}

/** 연산자를 바꿀 때 새 연산자가 허용하지 않는 필드를 지우고 필요한 기본값을 채운다. */
export function applyOperatorChange(condition: BuilderCondition, operator: ConditionOperator): BuilderCondition {
  const next: BuilderCondition = { ...condition, operator };
  if (operator === "between") {
    const bounds = condition.left.type === "calendar" || condition.right.type === "calendar"
      ? { low: { type: "value", value: 1 } as ConditionOperand, high: { type: "value", value: 5 } as ConditionOperand }
      : defaultBetweenBounds();
    const cleaned = omit(next, ["compareScalar", "compareOperation", "lookbackBars"]);
    return { ...cleaned, low: next.low ?? bounds.low, high: next.high ?? bounds.high };
  }
  if (operator === "rising" || operator === "falling") {
    return { ...omit(next, ["low", "high", "compareScalar", "compareOperation", "slopeBars"]), lookbackBars: next.lookbackBars ?? DEFAULT_TREND_LOOKBACK };
  }
  return omit(next, ["low", "high", "lookbackBars"]);
}

/** Partial 갱신을 적용한다. operator 가 바뀌면 연산자 전환 정리를 거친다. */
export function applyConditionUpdate(condition: BuilderCondition, updates: Partial<BuilderCondition>): BuilderCondition {
  const merged = { ...condition, ...updates };
  const operatorChanged = updates.operator !== undefined && updates.operator !== condition.operator;
  const result = operatorChanged ? applyOperatorChange(merged, updates.operator!) : merged;
  // `undefined` 로 지우는 갱신은 키 자체를 제거해 직렬화에 새지 않게 한다.
  for (const key of Object.keys(updates) as Array<keyof BuilderCondition>) {
    if (updates[key] === undefined) delete result[key];
  }
  return result;
}

/** 조건 한 행의 부정(negate) 토글. 끄면 키를 지운다. */
export function setConditionNegate(condition: BuilderCondition, negate: boolean): BuilderCondition {
  return applyConditionUpdate(condition, { negate: negate ? true : undefined });
}

/** 시간 조건 없음 → 키 제거. */
export function setConditionTemporal(
  condition: BuilderCondition,
  kind: "within_bars" | "consecutive_bars" | "",
  bars?: number | string,
): BuilderCondition {
  if (!kind) return applyConditionUpdate(condition, { temporal: undefined });
  return applyConditionUpdate(condition, { temporal: { kind, bars: bars ?? condition.temporal?.bars ?? 3 } });
}

/** trading 스테이지의 중첩 그룹(깊이≥2)에는 stageAction 을 둘 수 없다(TRADING_NESTED_ACTION_UNSUPPORTED). */
export function canUseStageAction(stage: "entry" | "trading" | "exit", path: GroupPath): boolean {
  return stage === "trading" && path.length === 0;
}

/** 중첩 그룹 안의 stageAction 을 모두 제거한다(불러온/이동한 값이 계약을 어기지 않게). */
export function stripNestedStageActions(root: BuilderConditionGroup): BuilderConditionGroup {
  const strip = (group: BuilderConditionGroup): BuilderConditionGroup => ({
    ...group,
    conditions: group.conditions.map((c) => omit(c, ["stageAction"])),
    ...(group.groups ? { groups: group.groups.map(strip) } : {}),
  });
  return {
    ...root,
    ...(root.groups ? { groups: root.groups.map(strip) } : {}),
  };
}

/** 지표 삭제처럼 조건을 전체 트리에서 걸러낼 때 사용한다. */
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

export function countConditionsDeep(group: BuilderConditionGroup): number {
  return group.conditions.length + (group.groups ?? []).reduce((sum, child) => sum + countConditionsDeep(child), 0);
}

const PARAM_REF = /^\$(?:params\.)?[A-Za-z_][A-Za-z0-9_]*$/;
export const MAX_BARS = 2000;

/** 봉 수 입력 문자열 → 값. 정수면 숫자, `$이름` 이면 문자열, 비우면 undefined, 그 밖은 입력 그대로(검사에서 지적). */
export function parseBarsInput(text: string): number | string | undefined {
  const trimmed = text.trim();
  if (trimmed === "") return undefined;
  if (/^\d+$/.test(trimmed)) return Number(trimmed);
  return trimmed;
}

/** 봉 수(정수 min~2000 또는 `$param`) 문제 문구. 문제가 없으면 null. */
export function barsProblem(value: number | string | undefined, min: number): string | null {
  if (value === undefined) return null;
  if (typeof value === "string") return PARAM_REF.test(value) ? null : `${min}~${MAX_BARS} 사이 정수나 $매개변수 이름을 입력하세요.`;
  return Number.isInteger(value) && value >= min && value <= MAX_BARS ? null : `${min}~${MAX_BARS} 사이 정수를 입력하세요.`;
}

export function isWeekdayNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 1 && value <= 7;
}

/** 좌변 선택 변경 시 연산자·우변·구간 기본값 전환. */
export function buildLeftOperandUpdate(
  condition: BuilderCondition,
  nextLeft: ConditionOperand,
): Partial<BuilderCondition> {
  if (nextLeft.type === "event" && nextLeft.eventField === "side") {
    return { left: nextLeft, operator: "equals", right: { type: "value", value: "SELL" } };
  }
  if (nextLeft.type === "event" && nextLeft.eventField === "order_id") {
    return { left: nextLeft, operator: "equals", right: { type: "value", value: "" } };
  }
  if (nextLeft.type === "calendar") {
    const nextOperator = CALENDAR_OPERATORS.includes(condition.operator) ? condition.operator : "equals";
    if (nextOperator === "between") {
      return { left: nextLeft, operator: nextOperator, low: { type: "value", value: 1 }, high: { type: "value", value: 5 } };
    }
    const keepRight = condition.right.type === "value" && isWeekdayNumber(condition.right.value);
    return {
      left: nextLeft,
      operator: nextOperator,
      ...(keepRight ? {} : { right: { type: "value", value: 1 } as ConditionOperand }),
    };
  }
  const updates: Partial<BuilderCondition> = { left: nextLeft };
  if (
    nextLeft.type === "event" &&
    (nextLeft.eventField === "fill_qty" || nextLeft.eventField === "fill_price") &&
    condition.right.type === "value" &&
    typeof condition.right.value === "string"
  ) {
    updates.right = { type: "value", value: 0 };
  }
  if (condition.left.type === "calendar" && condition.right.type !== "calendar") {
    if (
      condition.operator === "between" &&
      condition.low?.type === "value" &&
      condition.low.value === 1 &&
      condition.high?.type === "value" &&
      condition.high.value === 5
    ) {
      Object.assign(updates, defaultBetweenBounds());
    } else if (
      condition.operator !== "between" &&
      condition.right.type === "value" &&
      isWeekdayNumber(condition.right.value)
    ) {
      updates.right = { type: "value", value: 0 };
    }
  }
  return updates;
}

/** 우변 선택 변경 시 연산자·좌변·구간 기본값 전환. */
export function buildRightOperandUpdate(
  condition: BuilderCondition,
  nextRight: ConditionOperand,
): Partial<BuilderCondition> {
  if (nextRight.type === "calendar") {
    const nextOperator = CALENDAR_OPERATORS.includes(condition.operator) ? condition.operator : "equals";
    if (nextOperator === "between") {
      return { right: nextRight, operator: nextOperator, low: { type: "value", value: 1 }, high: { type: "value", value: 5 } };
    }
    const keepLeft = condition.left.type === "value" && isWeekdayNumber(condition.left.value);
    return {
      right: nextRight,
      operator: nextOperator,
      ...(keepLeft ? {} : { left: { type: "value", value: 1 } as ConditionOperand }),
    };
  }
  const updates: Partial<BuilderCondition> = { right: nextRight };
  if (condition.right.type === "calendar") {
    if (condition.left.type === "value") {
      updates.left = { type: "price", priceField: "close" };
    }
    if (
      condition.left.type !== "calendar" &&
      condition.operator === "between" &&
      condition.low?.type === "value" &&
      condition.low.value === 1 &&
      condition.high?.type === "value" &&
      condition.high.value === 5
    ) {
      Object.assign(updates, defaultBetweenBounds());
    }
  }
  return updates;
}
