/**
 * Pure risk, portfolio-limit, position-sizing, and order-type editing helpers
 * shared between Backtest and WTS.
 * Ported 1:1 from Backtest's contract-verified `portfolio-risk-edit.ts` and
 * `risk-rule-edit.ts` so the shared flow editor preserves every 1.2 YAML rule.
 */
import {
  DEFAULT_POSITION_SIZING,
  DEFAULT_RISK_MANAGEMENT,
  type PositionSizing,
  type PositionSizingBasis,
  type ReentryCooldownRule,
  type RiskManagement,
  type RiskPercentRule,
  type StopLossRule,
  type StrategyOrderConfig,
  type TimeStopRule,
  type TrailingStopRule,
} from "../strategy/builder-types";

type VolatilityTarget = RiskManagement["volatilityTarget"];

export const DEFAULT_ATR_PERIOD = 14;
export const DEFAULT_ATR_MULTIPLIER = 2;
export const DEFAULT_R_MULTIPLE = 2;
export const DEFAULT_STOP_OFFSET_PCT = 1;

export type StopLossBasisChoice = StopLossRule["basis"];
export type TakeProfitBasisChoice = "entry_pct" | "atr" | "r_multiple";
export type TrailingBasisChoice = "high_pct" | "atr";
export type StrategyOrderTypeChoice = "market" | "limit" | "stop";
export type StrategyOrderOffsetMode = "pct" | "ticks";

/** 포트폴리오 위험 한도 네 칸. 비우면 null(YAML 에 적지 않음 = 꺼짐, opt-in). 범위는 riskValidation 과 같다. */
export const PORTFOLIO_RISK_FIELDS: {
  key: "maxOpenPositions" | "dailyLossLimitPct" | "maxDrawdownLimitPct" | "minCashReservePct";
  label: string;
  hint: string;
  min: number;
  max: number;
  step: number;
  suffix: string;
  integer?: boolean;
}[] = [
  {
    key: "maxOpenPositions",
    label: "최대 동시 보유 종목 수",
    hint: "1 이상의 정수. 아직 보유하지 않은 신규 종목의 진입에만 적용하며, 이미 보유한 종목의 추가 매수는 허용합니다.",
    min: 1,
    max: 1000,
    step: 1,
    suffix: "종목",
    integer: true,
  },
  {
    key: "dailyLossLimitPct",
    label: "일일 손실 한도",
    hint: "0 초과 100 이하. 발동하면 그날 신규 진입만 막고, 보유 종목의 손절·익절·매도 신호 청산은 계속 허용합니다.",
    min: 0.1,
    max: 100,
    step: 0.1,
    suffix: "%",
  },
  {
    key: "maxDrawdownLimitPct",
    label: "누적 최대 낙폭 한도",
    hint: "0 초과 100 이하. 발동하면 신규 진입만 막고 보유 청산은 허용하며, 낙폭이 회복되면 진입을 다시 허용합니다.",
    min: 0.1,
    max: 100,
    step: 0.1,
    suffix: "%",
  },
  {
    key: "minCashReservePct",
    label: "최소 현금 유보 비율",
    hint: "0 이상 100 미만. 총자산 기준으로 이 비율 이상의 현금을 남기도록 매수 수량을 줄입니다.",
    min: 0,
    max: 99.9,
    step: 1,
    suffix: "%",
  },
];

export function portfolioRiskValue(integer: boolean | undefined, value: number | null): number | null {
  if (value === null) return null;
  return integer ? Math.trunc(value) : value;
}

export function toggleVolatilityTarget(current: VolatilityTarget): VolatilityTarget {
  const d = DEFAULT_RISK_MANAGEMENT.volatilityTarget;
  const sanitized = {
    targetAnnualPct: Number.isFinite(current.targetAnnualPct) && current.targetAnnualPct > 0 ? current.targetAnnualPct : d.targetAnnualPct,
    lookbackBars: Number.isInteger(current.lookbackBars) && current.lookbackBars >= 3 ? current.lookbackBars : d.lookbackBars,
    maxScale: Number.isFinite(current.maxScale) && current.maxScale > 0 ? current.maxScale : d.maxScale,
  };
  return { enabled: !current.enabled, ...sanitized };
}

export function sizingBasisChange(current: PositionSizing, basis: PositionSizingBasis): Partial<PositionSizing> {
  if (basis !== "atr_risk") return { basis };
  const value = current.basis === "risk_pct" && current.value > 0 && current.value <= 100 ? current.value : 1;
  return {
    basis,
    value,
    atrPeriod: current.atrPeriod ?? DEFAULT_POSITION_SIZING.atrPeriod,
    atrMultiplier: current.atrMultiplier ?? DEFAULT_POSITION_SIZING.atrMultiplier,
  };
}

export function atrRiskSizingErrors(sizing: PositionSizing): string[] {
  if (!sizing.enabled || sizing.basis !== "atr_risk") return [];
  const errors: string[] = [];
  if (!(sizing.value > 0 && sizing.value <= 100)) errors.push("트레이드당 위험 비율은 0 초과 100 이하여야 합니다.");
  if (!(Number.isInteger(sizing.atrPeriod) && (sizing.atrPeriod ?? 0) >= 1)) errors.push("ATR 기간은 1 이상의 정수여야 합니다.");
  if (!((sizing.atrMultiplier ?? 0) > 0)) errors.push("ATR 배수는 0보다 커야 합니다.");
  return errors;
}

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
  if (basis === "atr") return withAtrDefaults({ ...rule, basis });
  const next = stripAtr({ ...rule, basis });
  return Number.isFinite(next.percent)
    ? next
    : { ...next, percent: DEFAULT_RISK_MANAGEMENT.stopLoss.percent };
}

export function setTakeProfitBasis(rule: RiskPercentRule, basis: TakeProfitBasisChoice): RiskPercentRule {
  if (basis === "atr") return withAtrDefaults(withOptional({ ...rule, basis }, "rMultiple", null));
  const base = stripAtr({ ...rule, basis });
  if (basis === "r_multiple") {
    return { ...base, rMultiple: base.rMultiple ?? DEFAULT_R_MULTIPLE };
  }
  const next = withOptional(base, "rMultiple", null);
  return Number.isFinite(next.percent)
    ? next
    : { ...next, percent: DEFAULT_RISK_MANAGEMENT.takeProfit.percent };
}

export function setTrailingBasis(rule: TrailingStopRule, basis: TrailingBasisChoice): TrailingStopRule {
  if (basis === "atr") return withAtrDefaults({ ...rule, basis: "atr" });
  const next = stripAtr(rule) as TrailingStopRule;
  delete next.basis;
  return Number.isFinite(next.percent)
    ? next
    : { ...next, percent: DEFAULT_RISK_MANAGEMENT.trailingStop.percent };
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
  value: number | null,
): T {
  return withOptional(rule, key, value);
}

export function setTimeStopLimit(rule: TimeStopRule, key: "maxBars" | "maxDays", value: number | null): TimeStopRule {
  return withOptional(rule, key, value);
}

export function updateReentryCooldown(
  current: ReentryCooldownRule | undefined,
  updates: Partial<Pick<ReentryCooldownRule, "bars" | "after">>,
): ReentryCooldownRule | undefined {
  const next: ReentryCooldownRule = {
    enabled: current?.enabled ?? false,
    bars: current?.bars ?? null,
    after: current?.after ?? null,
    ...updates,
  };
  next.enabled = next.bars !== null;
  if (next.bars === null && next.after === null) return undefined;
  return next;
}

export function strategyOrderTypeOf(order: StrategyOrderConfig | undefined): StrategyOrderTypeChoice {
  return order?.type === "limit" || order?.type === "stop" ? order.type : "market";
}

export function strategyOrderOffsetModeOf(order: StrategyOrderConfig | undefined): StrategyOrderOffsetMode {
  return order?.offset_ticks !== undefined ? "ticks" : "pct";
}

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

export function takeProfitNeedsStopLoss(risk: Pick<RiskManagement, "takeProfit" | "stopLoss">): boolean {
  return risk.takeProfit.enabled && risk.takeProfit.basis === "r_multiple" && !risk.stopLoss.enabled;
}

export const TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE = "R배수 익절은 손절이 켜져 있어야 합니다. 손절을 켜 주세요.";

export const POSITION_SIZING_BASIS_OPTIONS: ReadonlyArray<{ value: PositionSizingBasis; label: string; unit: string }> = [
  { value: "equity_pct", label: "총자산 대비 %", unit: "%" },
  { value: "cash_pct", label: "보유 현금 대비 %", unit: "%" },
  { value: "fixed_qty", label: "회당 고정 수량", unit: "주" },
  { value: "risk_pct", label: "손절폭 기준 위험 %", unit: "%" },
  { value: "atr_risk", label: "ATR 변동성 위험 %", unit: "%" },
];

export function formatPositionSizingSummary(sizing: PositionSizing | undefined): string {
  if (!sizing || !sizing.enabled) return "전액(기본)";
  if (sizing.fixedCash !== null && Number.isFinite(sizing.fixedCash) && sizing.fixedCash > 0) {
    return `고정 금액 ${sizing.fixedCash}`;
  }
  const val = Number.isFinite(sizing.value) ? String(sizing.value) : "?";
  switch (sizing.basis) {
    case "equity_pct":
      return `총자산 ${val}%`;
    case "cash_pct":
      return `현금 ${val}%`;
    case "fixed_qty":
      return `고정 ${val}주`;
    case "risk_pct":
      return `손절위험 ${val}%`;
    case "atr_risk":
      return `ATR위험 ${val}%`;
    default:
      return "전액(기본)";
  }
}
