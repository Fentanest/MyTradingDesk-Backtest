import type {
  ReentryCooldownRule,
  RiskManagement,
  RiskPercentRule,
  StopLossRule,
  StrategyOrderConfig,
  TimeStopRule,
  TrailingStopRule,
} from "@/generated/frontend-shared/strategy/builder-types";

/** ATR 기준을 처음 고를 때 채우는 기본값. */
export const DEFAULT_ATR_PERIOD = 14;
export const DEFAULT_ATR_MULTIPLIER = 2;

export type StopLossBasisChoice = StopLossRule["basis"];
export type TakeProfitBasisChoice = "entry_pct" | "atr" | "r_multiple";
export type TrailingBasisChoice = "high_pct" | "atr";

/** 값이 null/undefined 인 키는 만들지 않는다(YAML 왕복에 불필요한 키가 생기지 않게). */
function withOptional<T extends object, K extends string>(rule: T, key: K, value: number | null | undefined): T {
  const next = { ...rule } as Record<string, unknown>;
  if (value === null || value === undefined || Number.isNaN(value)) delete next[key];
  else next[key] = value;
  return next as T;
}

function stripAtr<T extends RiskPercentRule>(rule: T): T {
  const next = { ...rule } as Record<string, unknown>;
  delete next.atrPeriod;
  delete next.atrMultiplier;
  return next as T;
}

function withAtrDefaults<T extends RiskPercentRule>(rule: T): T {
  return {
    ...rule,
    atrPeriod: rule.atrPeriod ?? DEFAULT_ATR_PERIOD,
    atrMultiplier: rule.atrMultiplier ?? DEFAULT_ATR_MULTIPLIER,
  };
}

export function setStopLossBasis(rule: StopLossRule, basis: StopLossBasisChoice): StopLossRule {
  return basis === "atr" ? withAtrDefaults({ ...rule, basis }) : stripAtr({ ...rule, basis });
}

export function setTakeProfitBasis(rule: RiskPercentRule, basis: TakeProfitBasisChoice): RiskPercentRule {
  if (basis === "atr") return withAtrDefaults(withOptional({ ...rule, basis }, "rMultiple", null));
  const base = stripAtr({ ...rule, basis });
  return basis === "r_multiple" ? base : withOptional(base, "rMultiple", null);
}

export function setTrailingBasis(rule: TrailingStopRule, basis: TrailingBasisChoice): TrailingStopRule {
  if (basis === "atr") return withAtrDefaults({ ...rule, basis: "atr" });
  const next = stripAtr(rule) as TrailingStopRule;
  delete next.basis;
  return next;
}

export function trailingBasisOf(rule: TrailingStopRule): TrailingBasisChoice {
  return rule.basis === "atr" ? "atr" : "high_pct";
}

export function takeProfitBasisOf(rule: RiskPercentRule): TakeProfitBasisChoice {
  return rule.basis === "atr" || rule.basis === "r_multiple" ? rule.basis : "entry_pct";
}

export function setAtrField<T extends RiskPercentRule>(
  rule: T,
  key: "atrPeriod" | "atrMultiplier" | "rMultiple",
  value: number | null
): T {
  return withOptional(rule, key, value);
}

export function setTimeStopLimit(rule: TimeStopRule, key: "maxBars" | "maxDays", value: number | null): TimeStopRule {
  return withOptional(rule, key, value);
}

/** 재진입 대기 입력. 모두 비면 키를 지운다(undefined → 기존 YAML 에 영향 없음). */
export function updateReentryCooldown(
  current: ReentryCooldownRule | undefined,
  updates: Partial<Pick<ReentryCooldownRule, "bars" | "after">>
): ReentryCooldownRule | undefined {
  const next: ReentryCooldownRule = {
    enabled: current?.enabled ?? false,
    bars: current?.bars ?? null,
    after: current?.after ?? null,
    ...updates,
  };
  // 봉 수가 있으면 켜진 규칙, 없으면 꺼진 규칙(켜짐+bars 없음은 계약 위반).
  next.enabled = next.bars !== null;
  if (next.bars === null && next.after === null) return undefined;
  return next;
}

/** O1 주문 유형 선택지. 시장가(기본)는 `strategy.order` 키가 없는 상태다. */
export type StrategyOrderTypeChoice = "market" | "limit" | "stop";
export type StrategyOrderOffsetMode = "pct" | "ticks";

/** 스톱을 처음 고를 때 채우는 기준가 대비 오프셋(%). 스톱은 0이 아닌 오프셋이 필수다. */
export const DEFAULT_STOP_OFFSET_PCT = 1;

export function strategyOrderTypeOf(order: StrategyOrderConfig | undefined): StrategyOrderTypeChoice {
  return order?.type === "limit" || order?.type === "stop" ? order.type : "market";
}

export function strategyOrderOffsetModeOf(order: StrategyOrderConfig | undefined): StrategyOrderOffsetMode {
  return order?.offset_ticks !== undefined ? "ticks" : "pct";
}

/** 주문 유형 변경. 시장가는 블록 전체를 지운다. 지정가↔스톱은 오프셋·유효기간을 이어 간다. */
export function setStrategyOrderType(
  current: StrategyOrderConfig | undefined,
  type: StrategyOrderTypeChoice,
): StrategyOrderConfig | undefined {
  if (type === "market") return undefined;
  const next: StrategyOrderConfig = { ...current, type };
  const hasOffset = (next.offset_pct ?? next.offset_ticks ?? 0) !== 0;
  if (type === "stop" && !hasOffset) {
    delete next.offset_ticks;
    next.offset_pct = DEFAULT_STOP_OFFSET_PCT;
  }
  return next;
}

/** 오프셋 방식·값 변경(%와 틱은 함께 쓸 수 없다). 값을 비우면 두 키를 모두 지운다(지정가는 0 오프셋). */
export function setStrategyOrderOffset(
  current: StrategyOrderConfig | undefined,
  mode: StrategyOrderOffsetMode,
  value: number | null,
): StrategyOrderConfig | undefined {
  if (!current || strategyOrderTypeOf(current) === "market") return current;
  const next: StrategyOrderConfig = { ...current };
  delete next.offset_pct;
  delete next.offset_ticks;
  if (value === null || Number.isNaN(value)) return next;
  if (mode === "pct") next.offset_pct = value;
  else next.offset_ticks = Math.trunc(value);
  return next;
}

/** 유효기간 변경. BAR(다음 1봉)은 기본값이라 키를 지운다. */
export function setStrategyOrderTimeInForce(
  current: StrategyOrderConfig | undefined,
  tif: "BAR" | "DAY",
): StrategyOrderConfig | undefined {
  if (!current || strategyOrderTypeOf(current) === "market") return current;
  const next: StrategyOrderConfig = { ...current };
  if (tif === "DAY") next.time_in_force = "DAY";
  else delete next.time_in_force;
  return next;
}

/** 입력 즉시 보이는 교차 규칙: R배수 익절은 켜진 손절이 있어야 한다. */
export function takeProfitNeedsStopLoss(risk: Pick<RiskManagement, "takeProfit" | "stopLoss">): boolean {
  return risk.takeProfit.enabled && risk.takeProfit.basis === "r_multiple" && !risk.stopLoss.enabled;
}

export const TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE = "R배수 익절은 손절이 켜져 있어야 합니다. 손절을 켜 주세요.";
