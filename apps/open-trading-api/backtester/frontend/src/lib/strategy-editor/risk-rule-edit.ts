import type {
  ReentryCooldownRule,
  RiskManagement,
  RiskPercentRule,
  StopLossRule,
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

/** 입력 즉시 보이는 교차 규칙: R배수 익절은 켜진 손절이 있어야 한다. */
export function takeProfitNeedsStopLoss(risk: Pick<RiskManagement, "takeProfit" | "stopLoss">): boolean {
  return risk.takeProfit.enabled && risk.takeProfit.basis === "r_multiple" && !risk.stopLoss.enabled;
}

export const TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE = "R배수 익절은 손절이 켜져 있어야 합니다. 손절을 켜 주세요.";
