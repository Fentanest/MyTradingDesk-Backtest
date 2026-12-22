import type {
  BuilderCondition,
  BuilderConditionGroup,
  BuilderIndicator,
  BuilderRuntimeParam,
  BuilderState,
  ConditionOperand,
  RiskManagement,
} from "@/generated/frontend-shared/strategy/builder-types";
import { getIndicatorById } from "@/generated/frontend-shared/strategy/constants";
import { strategyTimeframeLabel } from "@/generated/frontend-shared/strategy/strategy-timeframes";
import {
  formatConditionScopePrefix,
  resolveIntentValue,
  type IntentTarget,
  type StrategyIntentSummary,
} from "./intent-summary";
import { WEEKDAY_FULL_LABELS } from "./conditionGroupHelpers";

export { formatConditionScopePrefix } from "./intent-summary";

export interface StrategyIntentStripSegment {
  id: "timing" | "entry" | "exit" | "trading" | "risk";
  text: string;
  target: IntentTarget;
}

export interface StrategyIntentStrip {
  segments: StrategyIntentStripSegment[];
  text: string;
  needsStopLoss: boolean;
}

const PRICE_TEXT: Record<string, string> = {
  close: "종가",
  open: "시가",
  high: "고가",
  low: "저가",
  price: "현재가",
  volume: "거래량",
};

const TRAILING_PUNCTUATION = /[\s()\[\]{}]+$/;

/** 한국어 받침 여부. 끝부분 공백·괄호는 제외한 마지막 유효 문자 기준. */
export function hasBatchim(text: string): boolean {
  const trimmed = text.replace(TRAILING_PUNCTUATION, "");
  if (!trimmed) return false;
  const code = trimmed.charCodeAt(trimmed.length - 1);
  if (code >= 0xac00 && code <= 0xd7a3) return (code - 0xac00) % 28 !== 0;
  if (code >= 0x30 && code <= 0x39) return "013678".includes(String.fromCharCode(code));
  const lower = String.fromCharCode(code).toLowerCase();
  if (lower >= "a" && lower <= "z") return "lmnr".includes(lower);
  return false;
}

export function attachSubjectParticle(text: string): string {
  return `${text}${hasBatchim(text) ? "이" : "가"}`;
}

export function attachObjectParticle(text: string): string {
  return `${text}${hasBatchim(text) ? "을" : "를"}`;
}

function indicatorText(
  indicator: BuilderIndicator | undefined,
  alias: string,
  runtimeParams: readonly BuilderRuntimeParam[],
): string {
  if (!indicator) return alias;
  const indicatorId = String(resolveIntentValue(indicator.indicatorId, runtimeParams));
  const definition = getIndicatorById(indicatorId);
  const period = resolveIntentValue(indicator.params?.period, runtimeParams);
  const periodText = period !== undefined && period !== "" ? String(period) : "";
  if (indicator.displayName) return indicator.displayName;
  if (indicatorId === "sma" || indicatorId === "ema" || indicatorId === "wma" || indicatorId === "dema" || indicatorId === "tema") {
    if (periodText) return `${periodText}일선`;
  }
  if (indicatorId === "rsi") return `RSI ${periodText}`.trim();
  const name = definition?.nameKo ?? alias;
  return periodText ? `${name} ${periodText}` : name;
}

function weekdayText(value: unknown, runtimeParams: readonly BuilderRuntimeParam[]): string | null {
  const resolved = resolveIntentValue(value, runtimeParams);
  const number = typeof resolved === "number"
    ? resolved
    : typeof resolved === "string" && /^\d+$/.test(resolved) ? Number(resolved) : NaN;
  return Number.isInteger(number) && number >= 1 && number <= 7 ? WEEKDAY_FULL_LABELS[number] ?? null : null;
}

function operandText(
  operand: ConditionOperand,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
  calendarPeer = false,
): string {
  if (operand.type === "indicator") {
    const alias = operand.indicatorAlias ?? "";
    const found = indicators.find((indicator) => indicator.alias === alias);
    const base = indicatorText(found, alias || "지표", runtimeParams);
    return operand.indicatorOutput && operand.indicatorOutput !== "value" ? `${base}.${operand.indicatorOutput}` : base;
  }
  if (operand.type === "price") return PRICE_TEXT[operand.priceField ?? "close"] ?? "가격";
  if (operand.type === "value") {
    if (calendarPeer) {
      const weekday = weekdayText(operand.value, runtimeParams);
      if (weekday) return weekday;
    }
    const value = resolveIntentValue(operand.value, runtimeParams);
    if (typeof value === "boolean") return value ? "참" : "거짓";
    return String(value ?? "");
  }
  if (operand.type === "fundamental") return "펀더멘털";
  if (operand.type === "session") return "당일 기준";
  if (operand.type === "event") return "체결 사건";
  if (operand.type === "calendar") return "거래 요일";
  return String(operand.value ?? "");
}

function conditionText(
  condition: BuilderCondition,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
): string {
  const scopePrefix = formatConditionScopePrefix(condition.candleScope, runtimeParams);
  if (condition.isCandlestick) {
    const alias = condition.candlestickAlias ?? "캔들 패턴";
    const signal = condition.candlestickSignal === "bullish" ? "강세" : condition.candlestickSignal === "bearish" ? "약세" : "감지";
    const candlestick = `${scopePrefix}${alias} ${signal}`;
    return condition.negate ? `NOT (${candlestick})` : candlestick;
  }
  const calendarLeft = condition.left.type === "calendar";
  const calendarRight = condition.right.type === "calendar";
  const left = operandText(condition.left, indicators, runtimeParams, calendarRight);
  const right = operandText(condition.right, indicators, runtimeParams, calendarLeft);
  let core: string;
  switch (condition.operator) {
    case "cross_above":
      core = `${attachSubjectParticle(left)} ${attachObjectParticle(right)} 위로 넘으면`;
      break;
    case "cross_below":
      core = `${attachSubjectParticle(left)} ${attachObjectParticle(right)} 아래로 넘으면`;
      break;
    case "greater_than":
      core = `${left} > ${right}`;
      break;
    case "less_than":
      core = `${left} < ${right}`;
      break;
    case "greater_equal":
      core = `${left} ≥ ${right}`;
      break;
    case "less_equal":
      core = `${left} ≤ ${right}`;
      break;
    case "equals":
      core = `${left} = ${right}`;
      break;
    case "not_equal":
      core = `${left} ≠ ${right}`;
      break;
    case "breaks":
      core = `${attachSubjectParticle(left)} ${attachObjectParticle(right)} 돌파`;
      break;
    case "between": {
      const calendarPeer = calendarLeft || calendarRight;
      const lowText = condition.low ? operandText(condition.low, indicators, runtimeParams, calendarPeer) : "?";
      const highText = condition.high ? operandText(condition.high, indicators, runtimeParams, calendarPeer) : "?";
      core = `${attachSubjectParticle(left)} ${lowText} ~ ${highText} 사이`;
      break;
    }
    case "rising":
      core = `${left} 상승`;
      break;
    case "falling":
      core = `${left} 하락`;
      break;
    default:
      core = `${left} ${right}`;
  }
  const full = `${scopePrefix}${core}`;
  return condition.negate ? `NOT (${full})` : full;
}

function groupHasContent(group: BuilderConditionGroup | undefined): boolean {
  if (!group) return false;
  return group.conditions.length > 0 || (group.groups ?? []).some((child) => groupHasContent(child));
}

function compactGroupText(
  group: BuilderConditionGroup | undefined,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
): string | null {
  if (!group || !groupHasContent(group)) return null;
  const describe = (current: BuilderConditionGroup): string => {
    const parts: string[] = current.conditions.map((condition) => conditionText(condition, indicators, runtimeParams));
    for (const child of current.groups ?? []) {
      if (!groupHasContent(child)) continue;
      const text = describe(child);
      if (text) parts.push(child.negate ? `NOT (${text})` : `(${text})`);
    }
    const joined = parts.join(current.logic === "OR" ? " 또는 " : " 이고 ");
    return current.negate ? `NOT (${joined})` : joined;
  };
  const text = describe(group);
  return text || null;
}

export function riskSummaryParts(risk: RiskManagement | undefined): string[] {
  if (!risk) return [];
  const parts: string[] = [];
  if (risk.stopLoss?.enabled) {
    const basis = risk.stopLoss.basis === "atr"
      ? `ATR ${risk.stopLoss.atrPeriod ?? 14}×${risk.stopLoss.atrMultiplier ?? 2}`
      : risk.stopLoss.basis === "equity_pct"
        ? `전체 자본 대비 −${risk.stopLoss.percent}%`
        : `−${risk.stopLoss.percent}%`;
    parts.push(`손절 ${basis}`);
  }
  if (risk.takeProfit?.enabled) {
    const basis = risk.takeProfit.basis === "atr"
      ? `ATR ${risk.takeProfit.atrPeriod ?? 14}×${risk.takeProfit.atrMultiplier ?? 2}`
      : risk.takeProfit.basis === "r_multiple"
        ? `${risk.takeProfit.rMultiple ?? 2}R`
        : `+${risk.takeProfit.percent}%`;
    parts.push(`익절 ${basis}`);
  }
  if (risk.trailingStop?.enabled) {
    const basis = risk.trailingStop.basis === "atr"
      ? `ATR ${risk.trailingStop.atrPeriod ?? 14}×${risk.trailingStop.atrMultiplier ?? 2}`
      : `고점 대비 −${risk.trailingStop.percent}%`;
    parts.push(`추적 ${basis}`);
  }
  if (risk.timeStop?.enabled) {
    const detail = risk.timeStop.maxBars != null
      ? `${risk.timeStop.maxBars}봉`
      : risk.timeStop.maxDays != null
        ? `${risk.timeStop.maxDays}일`
        : risk.timeStop.forceExitAtHhmm ?? "설정됨";
    parts.push(`시간 청산 ${detail}`);
  }
  if (risk.breakEven?.enabled) parts.push(`본전 보호 +${risk.breakEven.percent}%`);
  if (risk.profitProtect?.enabled) parts.push(`수익 보호 +${risk.profitProtect.protectProfitPct}%`);
  return parts;
}

export function needsStopLoss(state: Pick<BuilderState, "risk">): boolean {
  return !state.risk?.stopLoss?.enabled;
}

/** 손절 원클릭 해제/추가 시 기존 위험 관리 키 구조를 그대로 보존한다. */
export function applyDefaultStopLoss(risk: RiskManagement): RiskManagement {
  return {
    ...risk,
    stopLoss: {
      ...risk.stopLoss,
      enabled: true,
      basis: "entry_pct",
      percent: 5,
    },
  };
}

export function withDefaultStopLoss(state: BuilderState): BuilderState {
  return { ...state, risk: applyDefaultStopLoss(state.risk) };
}

function compactClauseText(text: string, verb: "매수" | "매도"): string {
  const cleaned = text
    .replace(/^미보유 상태(?:에서|·[^ ]*에서)?\s*/, "")
    .replace(/\s*조건이면.*$/, "")
    .replace(/[.]$/, "")
    .trim();
  return cleaned ? `${cleaned} ${verb}` : "";
}

/** 상단 1줄 고정 요약 띠용 순수 텍스트. 비어 있는 항목은 나열하지 않는다. */
export function buildStrategyIntentStrip(
  state: BuilderState,
  summary: StrategyIntentSummary,
): StrategyIntentStrip {
  const runtimeParams = state.algorithm?.runtimeParams ?? [];
  const indicators = state.indicators ?? [];
  const segments: StrategyIntentStripSegment[] = [];

  const triggerClause = summary.clauses.find((clause) => clause.id === "timing");
  const triggerLabels = triggerClause?.chips.map((chip) => chip.label).filter(Boolean) ?? [];
  const explicitTimeframe = state.watchBot?.signal_timeframe ?? state.signalTimeframe;
  const timingBase = triggerLabels.length > 0
    ? `${[...new Set(triggerLabels)].join(" · ")}마다`
    : "평가 시점마다";
  const timingText = explicitTimeframe
    ? `${timingBase} (${strategyTimeframeLabel(explicitTimeframe)})`
    : timingBase;
  segments.push({ id: "timing", text: timingText, target: { stage: "timing" } });

  const graphMode = state.algorithm?.builderMode === "algorithm_graph";
  if (!graphMode) {
    const entry = compactGroupText(state.entry, indicators, runtimeParams);
    if (entry && summary.hasEntryRule) {
      segments.push({ id: "entry", text: `${entry} 매수`, target: { stage: "entry" } });
    }
    const exit = compactGroupText(state.exit, indicators, runtimeParams);
    if (exit && summary.hasExitRule) {
      segments.push({ id: "exit", text: `${exit} 매도`, target: { stage: "exit" } });
    }
    const trading = compactGroupText(state.trading, indicators, runtimeParams);
    if (trading) {
      segments.push({ id: "trading", text: `보유 중 ${trading}`, target: { stage: "trading" } });
    }
  } else {
    const entryClause = summary.clauses.find((clause) => clause.id === "entry");
    const exitClause = summary.clauses.find((clause) => clause.id === "exit");
    if (summary.hasEntryRule && entryClause?.text) {
      const text = compactClauseText(entryClause.text, "매수");
      if (text) segments.push({ id: "entry", text, target: { stage: "entry" } });
    }
    if (summary.hasExitRule && exitClause?.text) {
      const text = compactClauseText(exitClause.text, "매도");
      if (text) segments.push({ id: "exit", text, target: { stage: "exit" } });
    }
  }

  const missingStop = needsStopLoss(state);
  const risks = riskSummaryParts(state.risk);
  if (missingStop) risks.push("손절 없음");
  if (risks.length > 0) {
    segments.push({ id: "risk", text: risks.join(" · "), target: { stage: "risk" } });
  }

  return {
    segments,
    text: segments.map((segment) => segment.text).join(" · "),
    needsStopLoss: missingStop,
  };
}
