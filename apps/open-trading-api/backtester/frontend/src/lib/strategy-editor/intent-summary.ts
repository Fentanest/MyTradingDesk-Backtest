/**
 * 전략 편집기 "이 전략은 이렇게 매매합니다" 한국어 요약·의도 점검 순수 번역기.
 *
 * `stage_builder`와 `algorithm_graph`를 모두 지원한다. 외부 호출 없이 현재
 * `BuilderState`만으로 0ms 지연으로 요약을 만들고, 클릭 시 이동할 타깃 메타를
 * 함께 돌려준다.
 */
import type {
  BuilderAlgorithmNode,
  BuilderCandleScope,
  BuilderCondition,
  BuilderConditionGroup,
  BuilderIndicator,
  BuilderRuntimeParam,
  BuilderState,
  ConditionOperand,
  ConditionOperator,
  RiskManagement,
} from "@/generated/frontend-shared/strategy/builder-types";
import { CANDLESTICK_SIGNAL_LABELS, OPERATOR_LABELS } from "@/generated/frontend-shared/strategy/builder-types";
import {
  SERIES_TARGET_OPTIONS,
  getIndicatorById,
  seriesTargetLabel,
  seriesTimeframeLabel,
} from "@/generated/frontend-shared/strategy/constants";
import {
  flattenConditionGroup,
  hasAnyCondition,
  type FlattenedCondition,
} from "@/generated/frontend-shared/strategy/condition-group";
import {
  GRAPH_TRIGGER_DEFINITIONS,
  graphHasLiveOnlyTrigger,
  normalizeGraphEntrypoints,
} from "@/generated/frontend-shared/strategy/runtimeSupport";
import type { StrategyCheckResult } from "@/types/file";
import {
  OPERATOR_WORDS,
  PRICE_FIELD_LABELS,
  candlestickPatternLabel,
  compactIndicatorNameKo,
  formatWeekdayValue,
  getIndicatorOutputLabel,
  resolveRuntimeValue,
} from "./display-labels";

export const resolveIntentValue = resolveRuntimeValue;

export type IntentStage = "entry" | "exit" | "trading" | "risk" | "timing" | "graph" | "params" | "metadata";

export interface IntentTarget {
  stage: IntentStage;
  conditionId?: string;
  nodeId?: string;
}

export interface IntentChip {
  id: string;
  label: string;
  target: IntentTarget;
}

export interface IntentClause {
  id: "timing" | "indicators" | "entry" | "risk" | "exit";
  number: number;
  title: string;
  text: string;
  chips: IntentChip[];
  target: IntentTarget;
}

export interface IntentWarning {
  code:
    | "infinite_hold"
    | "simple_comparison_no_cross"
    | "entry_contradiction"
    | "entry_exit_overlap"
    | "live_only_trigger"
    | "fundamental_live_only"
    | "wts_compatibility"
    | "execution_live_only";
  severity: "warning" | "info";
  title: string;
  message: string;
  actionLabel: string;
  target: IntentTarget;
}

export interface StrategyIntentSummary {
  clauses: IntentClause[];
  warnings: IntentWarning[];
  isGraph: boolean;
  hasLiveOnlyTrigger: boolean;
  entryOperators: ConditionOperator[];
  hasEntryRule: boolean;
  hasExitRule: boolean;
}

const FUNDAMENTAL_LABELS: Record<string, string> = {
  per: "PER",
  pbr: "PBR",
  psr: "PSR",
  roe: "ROE",
  roa: "ROA",
  operating_margin: "영업이익률",
  net_margin: "순이익률",
  gross_margin: "매출총이익률",
  debt_to_equity: "부채비율",
  current_ratio: "유동비율",
  dividend_yield: "배당수익률",
  earnings_yield: "이익수익률",
  revenue_yoy: "매출성장률",
  eps_yoy: "EPS성장률",
  eps: "EPS",
  bps: "BPS",
  market_cap: "시가총액",
  graham_number: "그레이엄수",
  margin_of_safety: "안전마진",
  peg: "PEG",
};

const SESSION_LABELS: Record<string, string> = {
  open: "당일 시가",
  high: "당일 고가",
  low: "당일 저가",
  close: "당일 종가",
  change_pct: "당일 등락률",
  value: "당일 거래대금",
  volume: "당일 거래량",
};

const EVENT_LABELS: Record<string, string> = {
  side: "매수·매도 방향",
  fill_qty: "이번 체결 수량",
  fill_price: "이번 체결 가격",
  order_id: "증권사 주문번호",
};

const SIMPLE_OPERATORS: readonly ConditionOperator[] = [
  "greater_than",
  "less_than",
  "greater_equal",
  "less_equal",
];

const TRIGGER_BACKTEST_ONLY = new Set<string>(["bar_close", "session_open", "session_close"]);
const LIVE_ONLY_CODES = new Set([
  "LIVE_ONLY_TRIGGER",
  "HISTORICAL_EVENT_UNSUPPORTED",
  "HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE",
]);

function paramLabel(runtimeParams: readonly BuilderRuntimeParam[], name: string): string | null {
  const param = runtimeParams.find((candidate) => candidate.name === name);
  if (!param) return null;
  return param.label ?? param.title ?? param.description ?? null;
}

function resolveDisplayValue(value: unknown, runtimeParams: readonly BuilderRuntimeParam[]): string {
  if (typeof value === "string" && value.startsWith("$")) {
    const name = value.startsWith("$params.") ? value.slice("$params.".length) : value.slice(1);
    const resolved = resolveIntentValue(value, runtimeParams);
    const source = runtimeParams.find((candidate) => candidate.name === name);
    if (resolved === value) return `참조 ${value}`;
    if (typeof resolved === "number" && source) {
      const label = paramLabel(runtimeParams, name);
      return label ? `${resolved}(${label})` : String(resolved);
    }
    if (typeof resolved === "boolean") return resolved ? "참" : "거짓";
    return String(resolved);
  }
  if (typeof value === "number" && Number.isFinite(value)) {
    return Number.isInteger(value) ? String(value) : String(Number(value.toFixed(6)));
  }
  if (typeof value === "boolean") return value ? "참" : "거짓";
  return String(value ?? "");
}

function indicatorDisplay(indicator: BuilderIndicator, runtimeParams: readonly BuilderRuntimeParam[]) {
  const indicatorId = String(resolveIntentValue(indicator.indicatorId, runtimeParams));
  const def = getIndicatorById(indicatorId);
  const params = Object.fromEntries(
    Object.entries(indicator.params ?? {}).map(([key, value]) => [key, resolveIntentValue(value, runtimeParams)]),
  );
  const base = indicator.displayName || (def?.nameKo ? compactIndicatorNameKo(def.nameKo) : "") || indicator.alias || indicatorId;
  const period = params.period;
  const label = indicator.displayName
    ? indicator.displayName
    : `${base}${period !== undefined && period !== "" ? ` ${period}` : ""}`;
  return {
    alias: indicator.alias,
    indicatorId,
    nameKo: def?.nameKo ? compactIndicatorNameKo(def.nameKo) : indicator.alias ?? indicatorId,
    label,
    params,
  };
}

/** 조건의 지수·타주기 병행 범위 접두어. 기본값(self·context)은 빈 문자열이다. */
export function formatConditionScopePrefix(
  scope?: BuilderCandleScope,
  runtimeParams: readonly BuilderRuntimeParam[] = [],
): string {
  if (!scope) return "";
  const targetValue = resolveIntentValue(scope.seriesTarget, runtimeParams);
  const target = typeof targetValue === "string" ? targetValue.trim() : "";
  const timeframeValue = scope.timeframe !== undefined && scope.timeframe !== "context"
    ? resolveIntentValue(scope.timeframe, runtimeParams)
    : "";
  if (target && target !== "self") {
    const targetText = SERIES_TARGET_OPTIONS.some((option) => option.value === target)
      ? seriesTargetLabel(target)
      : target.toUpperCase();
    const tfText = timeframeValue !== "" && timeframeValue !== "context"
      ? ` ${seriesTimeframeLabel(String(timeframeValue))}`
      : "";
    return `[${targetText}${tfText}] `;
  }
  if (timeframeValue !== "" && timeframeValue !== "context") {
    return `[${seriesTimeframeLabel(String(timeframeValue))}] `;
  }
  return "";
}

function operandLabel(
  operand: ConditionOperand,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
  calendarPeer = false,
): string {
  if (operand.type === "indicator") {
    const alias = operand.indicatorAlias || "지표";
    const found = indicators.find((indicator) => indicator.alias === alias);
    const name = found ? indicatorDisplay(found, runtimeParams).nameKo : alias;
    const indicatorId = found
      ? String(resolveIntentValue(found.indicatorId, runtimeParams))
      : undefined;
    const outputName = getIndicatorOutputLabel(indicatorId, operand.indicatorOutput);
    const scope = operand.seriesTarget && operand.seriesTarget !== "self"
      ? `[${operand.seriesTarget}] `
      : "";
    if (outputName) return `${scope}${name} ${outputName}(${alias})`;
    return `${scope}${name}(${alias})`;
  }
  if (operand.type === "price") {
    const field = operand.priceField || "close";
    const base = PRICE_FIELD_LABELS[field] ?? field;
    const scope = operand.seriesTarget && operand.seriesTarget !== "self"
      ? `[${operand.seriesTarget}${operand.seriesTimeframe ? `.${operand.seriesTimeframe}` : ""}] `
      : operand.seriesTimeframe && operand.seriesTimeframe !== "context"
        ? `[${operand.seriesTimeframe}] `
        : "";
    return `${scope}${base}`;
  }
  if (operand.type === "value") {
    if (calendarPeer) {
      const weekday = formatWeekdayValue(operand.value, runtimeParams);
      if (weekday) return weekday;
    }
    return resolveDisplayValue(operand.value, runtimeParams);
  }
  if (operand.type === "fundamental") {
    return `펀더멘털 ${FUNDAMENTAL_LABELS[operand.fundamentalField ?? "per"] ?? operand.fundamentalField ?? "PER"}`;
  }
  if (operand.type === "session") {
    return SESSION_LABELS[operand.sessionField ?? "high"] ?? `당일 ${operand.sessionField ?? "high"}`;
  }
  if (operand.type === "event") {
    return EVENT_LABELS[operand.eventField ?? "side"] ?? `체결 ${operand.eventField ?? "side"}`;
  }
  if (operand.type === "calendar") {
    return operand.calendarField === "weekday" ? "거래 요일" : String(operand.calendarField ?? "달력");
  }
  return String(operand.value ?? "");
}

export function formatIntentCondition(
  condition: BuilderCondition,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
): string {
  const scopePrefix = formatConditionScopePrefix(condition.candleScope, runtimeParams);
  if (condition.isCandlestick && condition.candlestickAlias) {
    const signal = CANDLESTICK_SIGNAL_LABELS[condition.candlestickSignal ?? "detected"] ?? "감지";
    const text = `${scopePrefix}${candlestickPatternLabel(condition.candlestickAlias)} ${signal}`;
    return `${condition.negate ? "NOT " : ""}${text}`;
  }
  const calendarLeft = condition.left.type === "calendar";
  const calendarRight = condition.right.type === "calendar";
  const left = operandLabel(condition.left, indicators, runtimeParams, calendarRight);
  let core: string;
  if (condition.operator === "between") {
    const calendarPeer = calendarLeft || calendarRight;
    const low = condition.low ? operandLabel(condition.low, indicators, runtimeParams, calendarPeer) : "?";
    const high = condition.high ? operandLabel(condition.high, indicators, runtimeParams, calendarPeer) : "?";
    core = `${left}${calendarLeft ? "이" : "가"} ${low} ~ ${high} 사이`;
  } else if (condition.operator === "rising" || condition.operator === "falling") {
    const bars = condition.lookbackBars !== undefined
      ? `${resolveDisplayValue(condition.lookbackBars, runtimeParams)}봉 `
      : "";
    core = `${left}가 ${bars}${OPERATOR_WORDS[condition.operator]}`;
  } else {
    const right = operandLabel(condition.right, indicators, runtimeParams, calendarLeft);
    let operator = OPERATOR_WORDS[condition.operator] ?? OPERATOR_LABELS[condition.operator] ?? condition.operator;
    if (
      (condition.compareScalar !== undefined && condition.compareScalar !== 1) ||
      condition.compareOperation
    ) {
      const opSymbol = { mul: "×", div: "÷", add: "+", sub: "−" as const }[condition.compareOperation ?? "mul"];
      const scalar = condition.compareScalar ?? 1;
      if (condition.operator === "greater_than") operator = ">";
      else if (condition.operator === "less_than") operator = "<";
      else if (condition.operator === "greater_equal") operator = "≥";
      else if (condition.operator === "less_equal") operator = "≤";
      core = `${left} ${operator} (${right} ${opSymbol} ${resolveDisplayValue(scalar, runtimeParams)})`;
    } else {
      core = `${left} ${operator} ${right}`;
    }
  }
  if (condition.temporal) {
    const bars = resolveDisplayValue(condition.temporal.bars, runtimeParams);
    core += condition.temporal.kind === "within_bars"
      ? ` (최근 ${bars}봉 이내 1회 이상)`
      : ` (최근 ${bars}봉 연속 만족)`;
  }
  const full = `${scopePrefix}${core}`;
  return `${condition.negate ? "NOT " : ""}${full}`;
}

function groupText(
  group: BuilderConditionGroup,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
  conditionTarget: (conditionId: string) => IntentTarget,
): { text: string; chips: IntentChip[]; rows: FlattenedCondition[] } {
  const rows = flattenConditionGroup(group);
  const chips: IntentChip[] = rows.map(({ condition }) => ({
    id: condition.id,
    label: formatIntentCondition(condition, indicators, runtimeParams),
    target: conditionTarget(condition.id),
  }));
  const describeGroup = (current: BuilderConditionGroup): string => {
    const parts: string[] = [];
    for (const condition of current.conditions) {
      parts.push(formatIntentCondition(condition, indicators, runtimeParams));
    }
    for (const child of current.groups ?? []) {
      const childText = describeGroup(child);
      if (childText) parts.push(child.negate ? `NOT (${childText})` : `(${childText})`);
    }
    if (parts.length === 0) return "";
    const joined = parts.join(current.logic === "AND" ? " 이고 " : " 또는 ");
    return current.negate ? `NOT (${joined})` : joined;
  };
  return { text: describeGroup(group), chips, rows };
}

function stageActionText(condition: BuilderCondition): string {
  const action = condition.stageAction;
  if (!action || action.type === "none") return "";
  const actionLabel = action.type === "scale_in" ? "추가매수" : "분할매도";
  if (action.sizingBasis === "strategy_default") return ` ${actionLabel}`;
  if (action.sizingBasis === "fixed_quantity") return ` ${actionLabel} ${action.value}주`;
  if (action.sizingBasis === "available_cash_pct") return ` ${actionLabel} (가용 현금 ${action.value}%)`;
  if (action.sizingBasis === "entry_quantity_pct") return ` ${actionLabel} (최초 진입 수량 ${action.value}%)`;
  if (action.sizingBasis === "holding_quantity_pct") return ` ${actionLabel} (보유 수량 ${action.value}%)`;
  return ` ${actionLabel}`;
}

function positionSizingText(state: BuilderState): string | null {
  const sizing = state.positionSizing;
  if (!sizing?.enabled) return null;
  if (typeof sizing.fixedCash === "number" && sizing.fixedCash > 0) {
    return `진입 금액 ${sizing.fixedCash.toLocaleString("ko-KR")}원 고정`;
  }
  const labels: Record<string, string> = {
    equity_pct: "계좌 평가금액+현금의",
    cash_pct: "보유 현금의",
    fixed_qty: "고정",
    risk_pct: "손실 감수 기준",
    atr_risk: "ATR 위험 기준",
  };
  const suffix = sizing.basis === "fixed_qty" ? "주" : "%";
  return `진입 비중: ${labels[sizing.basis] ?? sizing.basis} ${sizing.value}${suffix}`;
}

function strategyOrderText(state: BuilderState): string | null {
  const order = state.strategyOrder;
  if (!order?.type || order.type === "market") return null;
  const type = order.type === "limit" ? "지정가" : "스톱";
  const offset = order.offset_pct != null
    ? ` ±${order.offset_pct}%`
    : order.offset_ticks != null
      ? ` ±${order.offset_ticks}틱`
      : "";
  return `${type} 주문${offset}${order.time_in_force === "DAY" ? " (당일)" : order.time_in_force === "BAR" ? " (다음 1봉)" : ""}`;
}

function riskItems(risk: RiskManagement | undefined): { text: string; chips: IntentChip[] } {
  if (!risk) return { text: "", chips: [] };
  const items: string[] = [];
  const chips: IntentChip[] = [];
  const add = (id: string, label: string) => {
    items.push(label);
    chips.push({ id, label, target: { stage: "risk" } });
  };
  if (risk.stopLoss?.enabled) {
    const basis = risk.stopLoss.basis === "atr"
      ? `ATR ${risk.stopLoss.atrPeriod ?? 14}×${risk.stopLoss.atrMultiplier ?? 2}`
      : risk.stopLoss.basis === "equity_pct"
        ? `전체 자본 대비 ${risk.stopLoss.percent}%`
        : `진입가 대비 -${risk.stopLoss.percent}%`;
    add("risk-stop-loss", `손절 ${basis}`);
  }
  if (risk.takeProfit?.enabled) {
    const basis = risk.takeProfit.basis === "atr"
      ? `ATR ${risk.takeProfit.atrPeriod ?? 14}×${risk.takeProfit.atrMultiplier ?? 2}`
      : risk.takeProfit.basis === "r_multiple"
        ? `${risk.takeProfit.rMultiple ?? 2}R`
        : `+${risk.takeProfit.percent}%`;
    add("risk-take-profit", `익절 ${basis}`);
  }
  if (risk.trailingStop?.enabled) {
    const basis = risk.trailingStop.basis === "atr"
      ? `ATR ${risk.trailingStop.atrPeriod ?? 14}×${risk.trailingStop.atrMultiplier ?? 2}`
      : `고점 대비 -${risk.trailingStop.percent}%`;
    add("risk-trailing-stop", `트레일링 ${basis}`);
  }
  if (risk.timeStop?.enabled) {
    const parts: string[] = [];
    if (risk.timeStop.forceExitAtHhmm) parts.push(`${risk.timeStop.forceExitAtHhmm} 강제 청산`);
    if (risk.timeStop.maxBars != null) parts.push(`${risk.timeStop.maxBars}봉 보유 후 청산`);
    if (risk.timeStop.maxDays != null) parts.push(`${risk.timeStop.maxDays}일 보유 후 청산`);
    add("risk-time-stop", `시간 청산(${parts.join(" · ") || "설정됨"})`);
  }
  if (risk.breakEven?.enabled) add("risk-break-even", `본전 청산(고점 +${risk.breakEven.percent}% 후 진입가)`);
  if (risk.profitProtect?.enabled) add("risk-profit-protect", `수익 보호(+${risk.profitProtect.activationProfitPct}% 후 +${risk.profitProtect.protectProfitPct}% 유지)`);
  if (risk.entryWindow?.enabled) {
    add("risk-entry-window", `진입 시간 창 ${risk.entryWindow.allowEntryAfterHhmm}~${risk.entryWindow.allowEntryBeforeHhmm}${risk.entryWindow.allowOvernight ? " (오버나잇 허용)" : " (당일 청산)"}`);
  }
  if (risk.regimeGuard?.enabled) add("risk-regime-guard", `강세장 판정(RSI ${risk.regimeGuard.rsiPeriod}, 기준 ${risk.regimeGuard.trendPeriod}봉)`);
  if (risk.maxDailyBuysPerSymbol != null) add("risk-max-daily-buys", `종목별 하루 매수 ${risk.maxDailyBuysPerSymbol}회 제한`);
  if (risk.reentryCooldown?.enabled) add("risk-reentry", `재진입 대기 ${risk.reentryCooldown.bars ?? 0}봉${risk.reentryCooldown.after === "loss_exit" ? " (손실 청산 후)" : ""}`);
  if (risk.maxScaleInCount != null) add("risk-scale-in", `추가매수 최대 ${risk.maxScaleInCount}회`);
  if (risk.maxOpenPositions != null) add("risk-max-open", `동시 보유 ${risk.maxOpenPositions}종목`);
  if (risk.dailyLossLimitPct != null) add("risk-daily-loss", `일일 손실 한도 ${risk.dailyLossLimitPct}%`);
  if (risk.maxDrawdownLimitPct != null) add("risk-max-drawdown", `누적 낙폭 한도 ${risk.maxDrawdownLimitPct}%`);
  if (risk.minCashReservePct != null) add("risk-cash-reserve", `최소 현금 유보 ${risk.minCashReservePct}%`);
  if (risk.volatilityTarget?.enabled) add("risk-volatility-target", `변동성 목표 ${risk.volatilityTarget.targetAnnualPct}%`);
  return { text: items.join(" · "), chips };
}

function triggerSummary(entrypoints: readonly { trigger: string }[]): { labels: string[]; liveOnly: boolean } {
  const labels = entrypoints.map((entrypoint) =>
    GRAPH_TRIGGER_DEFINITIONS.find((definition) => definition.value === entrypoint.trigger)?.label ?? entrypoint.trigger,
  );
  const liveOnly = entrypoints.some((entrypoint) => {
    const def = GRAPH_TRIGGER_DEFINITIONS.find((candidate) => candidate.value === entrypoint.trigger);
    return def ? def.backtest === "live_only" : !TRIGGER_BACKTEST_ONLY.has(entrypoint.trigger);
  });
  return { labels, liveOnly };
}

interface ComparisonRow {
  key: string;
  label: string;
  operator: ConditionOperator;
  value: number;
  conditionId: string;
  nodeId?: string;
  stage: "entry" | "exit";
}

function operandKey(operand: ConditionOperand): string | null {
  if (operand.type === "indicator" && operand.indicatorAlias) {
    return `indicator:${operand.indicatorAlias}.${operand.indicatorOutput ?? "value"}`;
  }
  if (operand.type === "price") return `price:${operand.priceField ?? "close"}`;
  if (operand.type === "fundamental") return `fund:${operand.fundamentalField ?? "per"}`;
  if (operand.type === "session") return `session:${operand.sessionField ?? "high"}`;
  return null;
}

function flipOperator(operator: ConditionOperator): ConditionOperator {
  switch (operator) {
    case "greater_than": return "less_than";
    case "less_than": return "greater_than";
    case "greater_equal": return "less_equal";
    case "less_equal": return "greater_equal";
    default: return operator;
  }
}

function comparisonsFromCondition(
  condition: BuilderCondition,
  stage: "entry" | "exit",
  nodeId?: string,
): ComparisonRow[] {
  if (condition.negate || condition.isCandlestick) return [];
  const op = condition.operator;
  if (!["greater_than", "less_than", "greater_equal", "less_equal"].includes(op)) return [];
  if (condition.right.type === "value" && Number.isFinite(Number(condition.right.value))) {
    const key = operandKey(condition.left);
    if (!key) return [];
    return [{
      key,
      label: operandLabel(condition.left, [], []),
      operator: op,
      value: Number(condition.right.value),
      conditionId: condition.id,
      nodeId,
      stage,
    }];
  }
  if (condition.left.type === "value" && Number.isFinite(Number(condition.left.value))) {
    const key = operandKey(condition.right);
    if (!key) return [];
    return [{
      key,
      label: operandLabel(condition.right, [], []),
      operator: flipOperator(op),
      value: Number(condition.left.value),
      conditionId: condition.id,
      nodeId,
      stage,
    }];
  }
  return [];
}

function comparisonFromExpression(
  expression: string,
  runtimeParams: readonly BuilderRuntimeParam[],
  conditionId: string,
  nodeId: string,
  stage: "entry" | "exit",
  indicators: readonly BuilderIndicator[] = [],
): ComparisonRow | null {
  const trimmed = expression.trim();
  const match = trimmed.match(/^([A-Za-z_][\w.]*)\s*(<=|>=|==|<|>)\s*(\$?[\w.]+|-?\d+(?:\.\d+)?)$/);
  if (!match) return null;
  const [, lhs, op, rhsRaw] = match;
  const resolved = typeof resolveIntentValue(rhsRaw, runtimeParams) === "number"
    ? Number(resolveIntentValue(rhsRaw, runtimeParams))
    : Number(rhsRaw);
  if (!Number.isFinite(resolved)) return null;
  const [alias, output] = lhs.split(".");
  const isPrice = ["close", "open", "high", "low", "volume"].includes(alias);
  const key = isPrice ? `price:${alias}` : `indicator:${alias}.${output ?? "value"}`;
  const operator: ConditionOperator = op === "<=" ? "less_equal"
    : op === ">=" ? "greater_equal"
      : op === "<" ? "less_than"
        : op === ">" ? "greater_than"
          : "equals";
  const label = isPrice
    ? PRICE_FIELD_LABELS[alias] ?? alias
    : (() => {
        const found = indicators.find((indicator) => indicator.alias === alias);
        if (found) {
          const display = indicatorDisplay(found, runtimeParams);
          const outputName = getIndicatorOutputLabel(
            String(resolveIntentValue(found.indicatorId, runtimeParams)),
            output,
          );
          return `${display.nameKo}${outputName ? ` ${outputName}` : ""}(${alias})`;
        }
        const direct = getIndicatorById(alias);
        if (direct) {
          const outputName = getIndicatorOutputLabel(direct.id, output);
          return `${compactIndicatorNameKo(direct.nameKo)}${outputName ? ` ${outputName}` : ""}(${alias})`;
        }
        const outputName = getIndicatorOutputLabel(undefined, output);
        return `${alias}${outputName ? ` ${outputName}` : ""}`;
      })();
  return {
    key,
    label,
    operator,
    value: resolved,
    conditionId,
    nodeId,
    stage,
  };
}

interface Interval {
  lower: number;
  lowerInclusive: boolean;
  upper: number;
  upperInclusive: boolean;
}

function comparisonInterval(row: ComparisonRow): Interval | null {
  switch (row.operator) {
    case "greater_than": return { lower: row.value, lowerInclusive: false, upper: Infinity, upperInclusive: false };
    case "greater_equal": return { lower: row.value, lowerInclusive: true, upper: Infinity, upperInclusive: false };
    case "less_than": return { lower: -Infinity, lowerInclusive: false, upper: row.value, upperInclusive: false };
    case "less_equal": return { lower: -Infinity, lowerInclusive: false, upper: row.value, upperInclusive: true };
    case "equals": return { lower: row.value, lowerInclusive: true, upper: row.value, upperInclusive: true };
    default: return null;
  }
}

function intervalsOverlap(a: Interval, b: Interval): boolean {
  const lower = Math.max(a.lower, b.lower);
  const upper = Math.min(a.upper, b.upper);
  if (lower < upper) return true;
  if (lower > upper) return false;
  if (!Number.isFinite(lower)) return true;
  const lowerInclusive =
    (a.lower === lower ? a.lowerInclusive : true) && (b.lower === lower ? b.lowerInclusive : true);
  const upperInclusive =
    (a.upper === upper ? a.upperInclusive : true) && (b.upper === upper ? b.upperInclusive : true);
  return lowerInclusive && upperInclusive;
}

/** 루트부터 순수 AND 경로이며 부정(!negated)이 없는 조건만 수집한다(모순 검사 전용). */
function collectPureAndConditions(group: BuilderConditionGroup | undefined): BuilderCondition[] {
  if (!group || group.negate || group.logic !== "AND") return [];
  const out: BuilderCondition[] = [];
  for (const condition of group.conditions) {
    if (!condition.negate) out.push(condition);
  }
  for (const child of group.groups ?? []) {
    out.push(...collectPureAndConditions(child));
  }
  return out;
}

/** 그래프 노드의 구조화된 조건 데이터를 BuilderCondition으로 복원한다(요약 전용). */
function conditionFromStructuredNode(id: string, data: Record<string, unknown>): BuilderCondition | null {
  const parseOperand = (prefix: "left" | "right"): ConditionOperand | null => {
    const type = data[`${prefix}_type`];
    if (typeof type !== "string") return null;
    const operand: ConditionOperand = { type: type as ConditionOperand["type"] };
    const alias = data[`${prefix}_indicator_alias`];
    if (typeof alias === "string") operand.indicatorAlias = alias;
    const output = data[`${prefix}_output`] ?? data[`${prefix}_indicator_output`];
    if (typeof output === "string") operand.indicatorOutput = output;
    const priceField = data[`${prefix}_price_field`];
    if (typeof priceField === "string") operand.priceField = priceField as ConditionOperand["priceField"];
    const value = data[`${prefix}_value`];
    if (typeof value === "number" || typeof value === "string" || typeof value === "boolean") operand.value = value;
    const fundamental = data[`${prefix}_fundamental_field`];
    if (typeof fundamental === "string") operand.fundamentalField = fundamental as ConditionOperand["fundamentalField"];
    const sessionField = data[`${prefix}_session_field`];
    if (typeof sessionField === "string") operand.sessionField = sessionField as ConditionOperand["sessionField"];
    const eventField = data[`${prefix}_event_field`];
    if (typeof eventField === "string") operand.eventField = eventField as ConditionOperand["eventField"];
    const calendarField = data[`${prefix}_calendar_field`];
    if (typeof calendarField === "string") operand.calendarField = calendarField as ConditionOperand["calendarField"];
    const seriesTarget = data[`${prefix}_series_target`];
    if (typeof seriesTarget === "string") operand.seriesTarget = seriesTarget;
    const seriesTimeframe = data[`${prefix}_series_timeframe`];
    if (typeof seriesTimeframe === "string") operand.seriesTimeframe = seriesTimeframe;
    return operand;
  };
  let rawOperator = data.operator;
  if (typeof rawOperator !== "string") return null;
  const operatorMap: Record<string, ConditionOperator> = {
    ">": "greater_than",
    "<": "less_than",
    ">=": "greater_equal",
    "<=": "less_equal",
    "==": "equals",
    "!=": "not_equal",
    gt: "greater_than",
    lt: "less_than",
    ge: "greater_equal",
    le: "less_equal",
    gt_eq: "greater_equal",
    lt_eq: "less_equal",
  };
  rawOperator = operatorMap[rawOperator] ?? rawOperator;
  const left = parseOperand("left");
  const right = parseOperand("right");
  if (!left || !right) return null;
  const condition: BuilderCondition = {
    id,
    left,
    right,
    operator: rawOperator as ConditionOperator,
  };
  if (typeof data.negate === "boolean") condition.negate = data.negate;
  if (typeof data.compare_scalar === "number") condition.compareScalar = data.compare_scalar;
  if (typeof data.compare_operation === "string") {
    condition.compareOperation = data.compare_operation as BuilderCondition["compareOperation"];
  }
  if (typeof data.temporal_kind === "string" && (typeof data.temporal_bars === "number" || typeof data.temporal_bars === "string")) {
    condition.temporal = {
      kind: data.temporal_kind as "within_bars" | "consecutive_bars",
      bars: data.temporal_bars as number | string,
    };
  }
  if (typeof data.lookback_bars === "number" || typeof data.lookback_bars === "string") {
    condition.lookbackBars = data.lookback_bars as number | string;
  }
  return condition;
}

function humanizeGraphExpression(
  expression: string,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
): string {
  const tokenLabel = (raw: string): string => {
    const token = raw.trim();
    if (!token) return token;
    if (/^-?\d+(?:\.\d+)?$/.test(token)) return token;
    if (token.startsWith("$")) return resolveDisplayValue(token, runtimeParams);
    if (token.startsWith("!")) {
      return `NOT ${tokenLabel(token.slice(1))}`;
    }
    const [base, output] = token.split(".");
    if (PRICE_FIELD_LABELS[base] && !output) return PRICE_FIELD_LABELS[base];
    if (PRICE_FIELD_LABELS[base] && output) return `${PRICE_FIELD_LABELS[base]} ${getIndicatorOutputLabel(undefined, output) ?? ""}`.trim();
    const indicator = indicators.find((candidate) => candidate.alias === base);
    if (indicator) {
      const display = indicatorDisplay(indicator, runtimeParams);
      const indicatorId = String(resolveIntentValue(indicator.indicatorId, runtimeParams));
      const outputName = getIndicatorOutputLabel(indicatorId, output);
      return `${display.nameKo}${outputName ? ` ${outputName}` : ""}(${base})`;
    }
    const direct = getIndicatorById(base);
    if (direct) {
      const outputName = getIndicatorOutputLabel(direct.id, output);
      return `${compactIndicatorNameKo(direct.nameKo)}${outputName ? ` ${outputName}` : ""}(${base})`;
    }
    return token;
  };
  const translateComparison = (part: string): string => {
    const trimmed = part.trim().replace(/^\((.*)\)$/, "$1").trim();
    const comparison = trimmed.match(/^(.+?)\s*(<=|>=|==|!=|<|>)\s*(.+)$/);
    if (comparison) {
      const [, left, op, right] = comparison;
      const opWord = op === "<=" ? "≤" : op === ">=" ? "≥" : op === "==" ? "=" : op === "!=" ? "≠" : op;
      return `${tokenLabel(left)} ${opWord} ${tokenLabel(right)}`;
    }
    const negated = trimmed.match(/^!\s*\(?(.+?)\)?$/);
    if (negated) return `NOT (${translateComparison(negated[1])})`;
    return tokenLabel(trimmed);
  };
  const splitTopLevel = (text: string, separator: "&&" | "||"): string[] => {
    const parts: string[] = [];
    let depth = 0;
    let start = 0;
    for (let i = 0; i < text.length; i += 1) {
      const char = text[i];
      if (char === "(") depth += 1;
      else if (char === ")") depth = Math.max(0, depth - 1);
      else if (depth === 0 && text.slice(i, i + separator.length) === separator) {
        parts.push(text.slice(start, i));
        i += separator.length - 1;
        start = i + 1;
      }
    }
    parts.push(text.slice(start));
    return parts;
  };
  const andParts = splitTopLevel(expression, "&&");
  return andParts
    .map((andPart) => {
      const orParts = splitTopLevel(andPart, "||");
      if (orParts.length > 1) return orParts.map(translateComparison).join(" 또는 ");
      return translateComparison(andPart);
    })
    .join(" 그리고 ");
}

function summarizeGraph(
  state: BuilderState,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
) {
  const graph = state.algorithm.graph;
  const nodes = graph.nodes ?? [];
  const edges = graph.edges ?? [];
  const nodeById = new Map(nodes.map((node) => [node.id, node] as const));
  const entrypoints = normalizeGraphEntrypoints(graph);
  const trigger = triggerSummary(entrypoints);

  const indicatorNodes = nodes.filter((node) => node.kind === "indicator");
  const indicatorAliasById = new Map<string, string>();
  for (const node of indicatorNodes) {
    const alias = typeof node.data?.alias === "string" ? node.data.alias : node.id;
    indicatorAliasById.set(node.id, alias);
  }
  const incoming = new Map<string, typeof edges>();
  for (const edge of edges) {
    const list = incoming.get(edge.target) ?? [];
    list.push(edge);
    incoming.set(edge.target, list);
  }

  const nodeTexts = new Map<string, { texts: string[]; conditions: BuilderCondition[] }>();
  const describeNode = (node: BuilderAlgorithmNode) => {
    const cached = nodeTexts.get(node.id);
    if (cached) return cached;
    const data = (node.data ?? {}) as Record<string, unknown>;
    const result: { texts: string[]; conditions: BuilderCondition[] } = { texts: [], conditions: [] };
    if (node.kind === "condition") {
      if (typeof data.expression === "string" && data.expression.trim()) {
        result.texts.push(humanizeGraphExpression(data.expression, indicators, runtimeParams));
        const structured = conditionFromStructuredNode(node.id, data);
        if (structured) result.conditions.push(structured);
      } else if (data.mode !== "logic_group") {
        const condition = conditionFromStructuredNode(node.id, data);
        if (condition) {
          result.conditions.push(condition);
          result.texts.push(formatIntentCondition(condition, indicators, runtimeParams));
        } else if (node.title) {
          result.texts.push(node.title);
        }
      }
    } else if (node.kind === "action") {
      const action = typeof data.action === "string" ? data.action : "";
      if (!action) result.texts.push(node.title);
    } else if (node.kind === "risk") {
      if (node.subtitle) result.texts.push(node.subtitle);
      else if (node.title) result.texts.push(node.title);
    } else if (node.kind === "indicator") {
      const alias = indicatorAliasById.get(node.id);
      if (alias) {
        const found = indicators.find((candidate) => candidate.alias === alias);
        if (found) result.texts.push(indicatorDisplay(found, runtimeParams).label);
        else if (node.title) result.texts.push(node.title);
      }
    }
    nodeTexts.set(node.id, result);
    return result;
  };

  // BFS over incoming edges from startId, stopping at upstream action/state boundaries
  // so exit/trading paths do not pull in conditions belonging to an earlier entry action.
  const ancestors = (startId: string): BuilderAlgorithmNode[] => {
    const seen = new Set<string>();
    const visited = new Set<string>();
    const queue = [startId];
    visited.add(startId);
    while (queue.length) {
      const currentId = queue.shift()!;
      if (currentId !== startId) seen.add(currentId);
      for (const edge of incoming.get(currentId) ?? []) {
        if (edge.branch === "loop") continue;
        const sourceNode = nodeById.get(edge.source);
        if (!sourceNode || visited.has(edge.source)) continue;
        if (sourceNode.kind === "action" || sourceNode.kind === "state") continue;
        visited.add(edge.source);
        queue.push(edge.source);
      }
    }
    return [...seen].map((id) => nodeById.get(id)!).filter(Boolean);
  };

  const entryTexts: string[] = [];
  const exitTexts: string[] = [];
  const tradingTexts: string[] = [];
  const entryExpressions: string[] = [];
  const entryConditions: BuilderCondition[] = [];
  const exitConditions: BuilderCondition[] = [];
  const tradingConditions: BuilderCondition[] = [];
  const entryComparisons: ComparisonRow[] = [];
  const exitComparisons: ComparisonRow[] = [];
  const chips: IntentChip[] = [];
  const seenChip = new Set<string>();
  const usedNodes = new Set<string>();
  const actions: { node: BuilderAlgorithmNode; action: string; texts: string[] }[] = [];

  const collectPath = (node: BuilderAlgorithmNode) => {
    const pathNodes = ancestors(node.id);
    const texts: string[] = [];
    for (const pathNode of pathNodes) {
      const data = (pathNode.data ?? {}) as Record<string, unknown>;
      if (pathNode.kind === "condition" && data.mode === "logic_group") continue;
      if (pathNode.kind === "trigger") continue;
      if (pathNode.kind === "indicator" || pathNode.kind === "state" || pathNode.kind === "flow") continue;
      const described = describeNode(pathNode);
      for (const text of described.texts) texts.push(text);
    }
    return { pathNodes, texts };
  };

  for (const node of nodes) {
    if (node.kind !== "action") continue;
    const data = (node.data ?? {}) as Record<string, unknown>;
    const action = typeof data.action === "string" ? data.action
      : /sell/i.test(node.title) ? "sell"
        : /buy/i.test(node.title) ? "buy"
          : /manage|trading/i.test(node.title) ? "set_state"
            : "";
    if (!action) continue;
    actions.push({ node, action, texts: [] });
  }

  for (const item of actions) {
    const { node, action } = item;
    const { pathNodes, texts } = collectPath(node);
    const stage = action === "buy" ? "entry" : action === "sell" ? "exit" : "trading";
    const targetTexts = stage === "entry" ? entryTexts : stage === "exit" ? exitTexts : tradingTexts;
    const targetConditions = stage === "entry" ? entryConditions : stage === "exit" ? exitConditions : tradingConditions;
    const targetComparisons = stage === "entry" ? entryComparisons : stage === "exit" ? exitComparisons : null;
    for (const pathNode of pathNodes) {
      if (usedNodes.has(`${stage}:${pathNode.id}`)) continue;
      usedNodes.add(`${stage}:${pathNode.id}`);
      const data = (pathNode.data ?? {}) as Record<string, unknown>;
      if (pathNode.kind === "condition" && data.mode !== "logic_group") {
        const described = describeNode(pathNode);
        for (const text of described.texts) targetTexts.push(text);
        for (const condition of described.conditions) targetConditions.push(condition);
        if (typeof data.expression === "string") {
          if (stage === "entry") entryExpressions.push(data.expression);
          const comparison = comparisonFromExpression(data.expression, runtimeParams, `node_${pathNode.id}`, pathNode.id, stage === "trading" ? "entry" : stage, indicators);
          if (comparison && targetComparisons) targetComparisons.push(comparison);
        } else if (pathNode.kind === "condition") {
          for (const condition of described.conditions) {
            const rows = comparisonsFromCondition({ ...condition, id: `node_${pathNode.id}` }, stage === "trading" ? "entry" : stage, pathNode.id);
            if (targetComparisons) targetComparisons.push(...rows);
          }
        }
        const chipId = `${stage}-${pathNode.id}`;
        if (!seenChip.has(chipId)) {
          seenChip.add(chipId);
          for (const text of described.texts) {
            chips.push({ id: chipId, label: text, target: { stage: "graph", nodeId: pathNode.id } });
          }
        }
      } else if (pathNode.kind === "risk") {
        // risk node summary text handled in risk clause via top-level risk; still surface node text.
        if (texts.length === 0) {
          const described = describeNode(pathNode);
          for (const text of described.texts) targetTexts.push(text);
        }
      }
    }
    if (pathNodes.length === 0) {
      const described = describeNode(node);
      for (const text of described.texts) targetTexts.push(text);
    }
    item.texts = texts;
  }

  // Action nodes without conditions (or graphs without standard action nodes) fall back to
  // stage-prefixed condition groups and all condition nodes.
  if (entryTexts.length === 0 && exitTexts.length === 0) {
    for (const node of nodes) {
      if (node.kind !== "condition") continue;
      const data = (node.data ?? {}) as Record<string, unknown>;
      if (data.mode === "logic_group") continue;
      const described = describeNode(node);
      for (const text of described.texts) {
        if (node.id.startsWith("exit_")) exitTexts.push(text);
        else if (node.id.startsWith("trading_")) tradingTexts.push(text);
        else {
          entryTexts.push(text);
          if (typeof data.expression === "string") entryExpressions.push(data.expression);
        }
      }
      for (const condition of described.conditions) {
        if (node.id.startsWith("exit_")) exitConditions.push(condition);
        else if (node.id.startsWith("trading_")) tradingConditions.push(condition);
        else entryConditions.push(condition);
      }
      if (!seenChip.has(node.id)) {
        seenChip.add(node.id);
        for (const text of described.texts) {
          chips.push({ id: node.id, label: text, target: { stage: "graph", nodeId: node.id } });
        }
      }
    }
  }

  // Indicator nodes also feed the indicator chip list.
  const indicatorChips: IntentChip[] = [];
  for (const node of indicatorNodes) {
    const data = (node.data ?? {}) as Record<string, unknown>;
    const alias = typeof data.alias === "string" ? data.alias : node.id;
    const found = indicators.find((indicator) => indicator.alias === alias);
    const indicatorId = typeof data.indicator_id === "string" ? data.indicator_id : found?.indicatorId ?? "";
    const def = getIndicatorById(indicatorId);
    const params = (data.params && typeof data.params === "object" ? data.params : {}) as Record<string, unknown>;
    const resolvedParams = Object.fromEntries(
      Object.entries(params).map(([key, value]) => [key, resolveIntentValue(value, runtimeParams)]),
    );
    const period = resolvedParams.period;
    const label = node.title && node.title !== node.id && node.title !== alias
      ? node.title
      : `${def?.nameKo ? compactIndicatorNameKo(def.nameKo) : alias}${period !== undefined ? ` ${period}` : ""}`;
    indicatorChips.push({
      id: node.id,
      label,
      target: { stage: "graph", nodeId: node.id },
    });
  }

  return {
    trigger,
    entryTexts,
    exitTexts,
    tradingTexts,
    entryExpressions,
    entryConditions,
    exitConditions,
    tradingConditions,
    entryComparisons,
    exitComparisons,
    chips,
    indicatorChips,
    hasEntryRule: entryTexts.length > 0 || entryConditions.length > 0,
    hasExitRule: exitTexts.length > 0 || exitConditions.length > 0,
  };
}

function descriptionSentence(labels: string[]): string {
  if (labels.length === 0) return "별도 평가 시점이 지정되지 않았습니다.";
  const unique = [...new Set(labels)];
  return `매 ${unique.map((label) => `[${label}]`).join(" · ")} 시점마다 전략을 평가합니다.`;
}

function buildClauses(params: {
  state: BuilderState;
  isGraph: boolean;
  indicators: BuilderIndicator[];
  runtimeParams: BuilderRuntimeParam[];
  trigger: { labels: string[]; liveOnly: boolean };
  entryTexts: string[];
  exitTexts: string[];
  tradingTexts: string[];
  entryChips: IntentChip[];
  exitChips: IntentChip[];
  tradingChips: IntentChip[];
  indicatorChips: IntentChip[];
  riskText: string;
  riskChips: IntentChip[];
  positionText: string | null;
  orderText: string | null;
  entryActionSummary: string;
}): IntentClause[] {
  const {
    state, isGraph, indicators, runtimeParams, trigger, entryTexts, exitTexts, tradingTexts,
    entryChips, exitChips, tradingChips, indicatorChips, riskText, riskChips, positionText, orderText, entryActionSummary,
  } = params;
  const timingText = descriptionSentence(trigger.labels);
  const indicatorNames = indicators.map((indicator) => indicatorDisplay(indicator, runtimeParams).label);
  const indicatorText = indicatorNames.length > 0
    ? `${indicatorNames.join(", ")} 등 ${indicatorNames.length}개 지표를 사용합니다.`
    : "사용하는 지표가 없습니다.";
  const sizing = [positionText, orderText].filter(Boolean).join(" · ");
  const entryRuleText = entryTexts.length > 0
    ? `${entryActionSummary ? `${entryActionSummary}에서 ` : ""}${entryTexts.join(" 이고 ")} 조건이면${sizing ? ` ${sizing}으로` : ""} 매수합니다.`
    : `${entryActionSummary ? `${entryActionSummary} 상태에서 ` : ""}매수 조건이 아직 비어 있습니다.${sizing ? ` (${sizing})` : ""}`;
  const riskParts: string[] = [];
  if (tradingTexts.length > 0) riskParts.push(`보유 중 ${tradingTexts.join(" 이고 ")} 조건으로 분할매매합니다.`);
  if (riskText) riskParts.push(`위험 관리: ${riskText}.`);
  const riskTextFinal = riskParts.length > 0
    ? riskParts.join(" ")
    : "보유 중 추가매수·분할매도 조건과 손절·익절 같은 위험 관리 규칙이 없습니다.";
  const exitRuleText = exitTexts.length > 0
    ? `보유 상태에서 ${exitTexts.join(" 또는 ")} 조건이면 매도합니다.`
    : "별도의 매도 신호 조건이 없습니다.";
  void state;
  void isGraph;
  return [
    {
      id: "timing",
      number: 1,
      title: "확인 시점",
      text: timingText,
      chips: trigger.labels.map((label, index) => ({
        id: `trigger-${index}`,
        label,
        target: { stage: "timing" },
      })),
      target: { stage: "timing" },
    },
    {
      id: "indicators",
      number: 2,
      title: "사용 지표",
      text: indicatorText,
      chips: indicatorChips,
      target: { stage: "entry" },
    },
    {
      id: "entry",
      number: 3,
      title: "매수 규칙",
      text: entryRuleText,
      chips: entryChips,
      target: { stage: "entry" },
    },
    {
      id: "risk",
      number: 4,
      title: "보유 중·위험 관리",
      text: riskTextFinal,
      chips: [...tradingChips, ...riskChips],
      target: { stage: tradingTexts.length > 0 ? "trading" : "risk" },
    },
    {
      id: "exit",
      number: 5,
      title: "매도 규칙",
      text: exitRuleText,
      chips: exitChips,
      target: { stage: "exit" },
    },
  ];
}

function buildWarnings(params: {
  state: BuilderState;
  check: StrategyCheckResult | null;
  hasExitRule: boolean;
  entryOperators: ConditionOperator[];
  entryComparisons: ComparisonRow[];
  pureAndEntryComparisons: ComparisonRow[];
  exitComparisons: ComparisonRow[];
  entryConditions: BuilderCondition[];
  exitConditions: BuilderCondition[];
  tradingConditions: BuilderCondition[];
  hasLiveOnlyTrigger: boolean;
  triggerLabels: string[];
}): IntentWarning[] {
  const {
    state, check, hasExitRule, entryOperators, entryComparisons, pureAndEntryComparisons, exitComparisons,
    entryConditions, exitConditions, tradingConditions, hasLiveOnlyTrigger, triggerLabels,
  } = params;
  const warnings: IntentWarning[] = [];
  const risk = state.risk;
  const hasRiskExit = Boolean(
    risk?.stopLoss?.enabled || risk?.takeProfit?.enabled || risk?.trailingStop?.enabled || risk?.timeStop?.enabled,
  );
  if (!hasExitRule && !hasRiskExit) {
    warnings.push({
      code: "infinite_hold",
      severity: "warning",
      title: "무한 보유 위험",
      message: "매도 조건과 손절·익절·트레일링·시간 청산이 모두 비어 있어, 한 번 매수하면 절대 팔지 않습니다.",
      actionLabel: "매도·손절 설정하기",
      target: { stage: "exit" },
    });
  }

  const simpleOnly = entryOperators.length > 0 &&
    entryOperators.some((operator) => SIMPLE_OPERATORS.includes(operator)) &&
    entryOperators.every((operator) => SIMPLE_OPERATORS.includes(operator) || operator === "equals" || operator === "not_equal" || operator === "between" || operator === "rising" || operator === "falling");
  if (simpleOnly) {
    warnings.push({
      code: "simple_comparison_no_cross",
      severity: "info",
      title: "단순 비교 조건 안내",
      message: "참고: '돌파한 첫 봉'이 아니라 '기준선 위/아래에 있는 모든 봉'에서 매수 조건이 참이 됩니다. 청산 직후 재진입을 막으려면 상향/하향 돌파 연산자 또는 재진입 대기(쿨다운) 설정을 검토하세요.",
      actionLabel: "돌파 조건 살펴보기",
      target: { stage: "entry" },
    });
  }

  const seenContradiction = new Set<string>();
  for (let i = 0; i < pureAndEntryComparisons.length; i += 1) {
    for (let j = i + 1; j < pureAndEntryComparisons.length; j += 1) {
      const first = pureAndEntryComparisons[i];
      const second = pureAndEntryComparisons[j];
      if (first.key !== second.key) continue;
      const firstInterval = comparisonInterval(first);
      const secondInterval = comparisonInterval(second);
      if (!firstInterval || !secondInterval || intervalsOverlap(firstInterval, secondInterval)) continue;
      const pairKey = `${first.key}|${first.conditionId}|${second.conditionId}`;
      if (seenContradiction.has(pairKey)) continue;
      seenContradiction.add(pairKey);
      const firstText = `${first.label} ${OPERATOR_WORDS[first.operator]} ${first.value}`;
      const secondText = `${second.label} ${OPERATOR_WORDS[second.operator]} ${second.value}`;
      warnings.push({
        code: "entry_contradiction",
        severity: "warning",
        title: "진입 조건 모순",
        message: `매수 조건(${firstText})과 (${secondText})은 AND로 동시에 만족할 수 없습니다. OR로 바꾸거나 기준값을 조정해 주세요.`,
        actionLabel: "매수 조건 확인하기",
        target: { stage: "entry", conditionId: second.conditionId || undefined, nodeId: second.nodeId },
      });
    }
  }

  const seenConflict = new Set<string>();
  for (const entry of entryComparisons) {
    for (const exit of exitComparisons) {
      if (entry.key !== exit.key) continue;
      const entryInterval = comparisonInterval(entry);
      const exitInterval = comparisonInterval(exit);
      if (!entryInterval || !exitInterval || !intervalsOverlap(entryInterval, exitInterval)) continue;
      const conflictKey = `${entry.key}|${entry.conditionId}|${exit.conditionId}`;
      if (seenConflict.has(conflictKey)) continue;
      seenConflict.add(conflictKey);
      const entryText = `${entry.label} ${OPERATOR_WORDS[entry.operator]} ${entry.value}`;
      const exitText = `${exit.label} ${OPERATOR_WORDS[exit.operator]} ${exit.value}`;
      warnings.push({
        code: "entry_exit_overlap",
        severity: "warning",
        title: "매수·매도 동시 참 가능",
        message: `매수 조건(${entryText})과 매도 조건(${exitText})이 같은 지표에서 겹치는 구간이 있습니다. 두 조건이 동시에 참이면 신호 충돌이 발생할 수 있습니다.`,
        actionLabel: "매도 조건 확인하기",
        target: { stage: "exit", conditionId: exit.conditionId || undefined, nodeId: exit.nodeId },
      });
    }
  }

  if (hasLiveOnlyTrigger) {
    warnings.push({
      code: "live_only_trigger",
      severity: "warning",
      title: "실전(WTS) 전용 평가 시점",
      message: `실전 전용 평가 시점(${triggerLabels.join(", ")})이 포함되어 있습니다. 이 시점은 실시간 시세·실제 체결이 있어야 하므로 백테스트와 모의실행에서는 평가되지 않습니다.`,
      actionLabel: "평가 시점 바꾸기",
      target: { stage: "timing" },
    });
  }

  const hasFundamental = [...entryConditions, ...exitConditions, ...tradingConditions].some((condition) =>
    condition.left?.type === "fundamental" || condition.right?.type === "fundamental" ||
    condition.low?.type === "fundamental" || condition.high?.type === "fundamental",
  );
  if (hasFundamental) {
    warnings.push({
      code: "fundamental_live_only",
      severity: "warning",
      title: "펀더멘털 조건은 실전(WTS) 전용",
      message: "펀더멘털 조건은 과거 시점(PIT) 재무 원천이 없어 백테스트에서 실행되지 않고 워치봇 실전 평가에서만 동작합니다.",
      actionLabel: "조건 살펴보기",
      target: { stage: "entry" },
    });
  }

  const wts = check?.wts_compatibility;
  if (wts && (wts.status === "incompatible" || wts.status === "warning")) {
    const issues = [...(wts.blockers ?? []), ...(wts.warnings ?? [])];
    const issueText = issues.map((issue) => issue.message).filter(Boolean).join(" · ");
    warnings.push({
      code: "wts_compatibility",
      severity: wts.status === "incompatible" ? "warning" : "info",
      title: wts.status === "incompatible" ? "WTS 워치봇 호환 불가" : "WTS 워치봇 사용 주의",
      message: wts.status === "incompatible"
        ? `이 전략은 WTS 워치봇에서 저장·시작할 수 없습니다.${issueText ? ` ${issueText}` : ""}`
        : `WTS 워치봇에서 사용할 수 있지만 확인할 안내가 있습니다.${issueText ? ` ${issueText}` : ""}`,
      actionLabel: "호환성 확인하기",
      target: { stage: "entry" },
    });
  }

  const executionError = check?.execution?.first_error;
  if (executionError && (LIVE_ONLY_CODES.has(executionError.code) || /실전|live/i.test(executionError.message ?? ""))) {
    warnings.push({
      code: "execution_live_only",
      severity: "warning",
      title: "실행 조건 확인 필요",
      message: executionError.code === "HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE"
        ? "펀더멘털 조건은 실전(WTS) 평가에서만 동작해 백테스트로 시험할 수 없습니다."
        : "실시간 사건·실전 전용 평가 시점이 포함되어 백테스트로 시험할 수 없습니다. 봉 마감 시점으로 바꿔 주세요.",
      actionLabel: "해당 단계 확인하기",
      target: { stage: executionError.path.startsWith("strategy.graph") ? "graph" : "timing" },
    });
  }

  return warnings;
}

/** 현재 편집 상태를 5단 한국어 매매 규칙 요약과 의도 경고로 번역한다. */
export function summarizeStrategyIntent(
  state: BuilderState,
  check: StrategyCheckResult | null = null,
): StrategyIntentSummary {
  const runtimeParams = state.algorithm?.runtimeParams ?? [];
  const isGraph = state.algorithm?.builderMode === "algorithm_graph";
  const indicators = state.indicators ?? [];
  const graphEntrypoints = normalizeGraphEntrypoints(state.algorithm.graph);
  const graphTrigger = triggerSummary(graphEntrypoints);
  const liveTrigger = graphTrigger.liveOnly || graphHasLiveOnlyTrigger(graphEntrypoints);

  let trigger: { labels: string[]; liveOnly: boolean } = graphTrigger;
  let entryTexts: string[] = [];
  let exitTexts: string[] = [];
  let tradingTexts: string[] = [];
  let entryChips: IntentChip[] = [];
  let exitChips: IntentChip[] = [];
  let tradingChips: IntentChip[] = [];
  let indicatorChips: IntentChip[] = [];
  let entryConditions: BuilderCondition[] = [];
  let exitConditions: BuilderCondition[] = [];
  let tradingConditions: BuilderCondition[] = [];
  let entryComparisons: ComparisonRow[] = [];
  let pureAndEntryComparisons: ComparisonRow[] = [];
  let exitComparisons: ComparisonRow[] = [];
  let entryOperators: ConditionOperator[] = [];
  let hasEntryRule = false;
  let hasExitRule = false;
  let entryActionSummary = "";
  let riskNodeText = "";

  if (isGraph) {
    const graph = summarizeGraph(state, indicators, runtimeParams);
    trigger = graph.trigger;
    entryTexts = graph.entryTexts;
    exitTexts = graph.exitTexts;
    tradingTexts = graph.tradingTexts;
    entryConditions = graph.entryConditions;
    exitConditions = graph.exitConditions;
    tradingConditions = graph.tradingConditions;
    entryComparisons = graph.entryComparisons;
    exitComparisons = graph.exitComparisons;
    entryChips = [];
    exitChips = [];
    tradingChips = [];
    for (const chip of graph.chips) {
      const nodeId = chip.target.nodeId ?? "";
      if (chip.id.startsWith("exit-") || nodeId.startsWith("exit_") || nodeId.startsWith("condition_exit")) exitChips.push(chip);
      else if (chip.id.startsWith("trading-") || nodeId.startsWith("trading_") || nodeId.startsWith("condition_trading") || nodeId.startsWith("action_manage")) tradingChips.push(chip);
      else entryChips.push(chip);
    }
    indicatorChips = graph.indicatorChips.length > 0
      ? graph.indicatorChips
      : indicators.map((indicator, index) => ({
          id: `indicator-${index}`,
          label: indicatorDisplay(indicator, runtimeParams).label,
          target: { stage: "entry" as IntentStage },
        }));
    hasEntryRule = graph.hasEntryRule;
    hasExitRule = graph.hasExitRule;
    entryOperators = [
      ...entryConditions.map((condition) => condition.operator),
    ];
    for (const expression of graph.entryExpressions) {
      if (/<=/.test(expression)) entryOperators.push("less_equal");
      else if (/>=/.test(expression)) entryOperators.push("greater_equal");
      else if (/</.test(expression)) entryOperators.push("less_than");
      else if (/>/.test(expression)) entryOperators.push("greater_than");
      if (/cross_above/i.test(expression)) entryOperators.push("cross_above");
      if (/cross_below/i.test(expression)) entryOperators.push("cross_below");
    }
    const buyNodes = (state.algorithm.graph.nodes ?? []).filter((node) => {
      const action = String(node.data?.action ?? "");
      return node.kind === "action" && (action === "buy" || /buy/i.test(node.title));
    });
    const buySizing = buyNodes
      .map((node) => {
        const data = (node.data ?? {}) as Record<string, unknown>;
        if (typeof data.sizing_value === "number" || typeof data.sizing_value === "string") {
          return `${data.sizing_basis ?? "수량"} ${data.sizing_value}`;
        }
        if (typeof data.quantity === "number") return `${data.quantity}주`;
        return "";
      })
      .filter(Boolean)[0] ?? "";
    entryActionSummary = buySizing ? `미보유 상태·${buySizing}` : "미보유 상태";
    riskNodeText = (state.algorithm.graph.nodes ?? [])
      .filter((node) => node.kind === "risk")
      .map((node) => (node.subtitle ?? "").trim())
      .filter((text) => Boolean(text) && !/활성 리스크 규칙 없음|위험 규칙/.test(text))
      .join(" · ");
  } else {
    const entry = groupText(state.entry ?? { logic: "AND", conditions: [] }, indicators, runtimeParams, (id) => ({ stage: "entry", conditionId: id }));
    const exit = groupText(state.exit ?? { logic: "AND", conditions: [] }, indicators, runtimeParams, (id) => ({ stage: "exit", conditionId: id }));
    const trading = groupText(state.trading ?? { logic: "AND", conditions: [] }, indicators, runtimeParams, (id) => ({ stage: "trading", conditionId: id }));
    entryTexts = entry.text ? [entry.text] : [];
    exitTexts = exit.text ? [exit.text] : [];
    // Preserve explicit stage action suffix in trading clause.
    const tradingWithActions = (state.trading?.conditions ?? []).map((condition) => {
      const base = formatIntentCondition(condition, indicators, runtimeParams);
      return `${base}${stageActionText(condition)}`;
    });
    tradingTexts = tradingWithActions.length > 0
      ? [state.trading?.logic === "OR" ? tradingWithActions.join(" 또는 ") : tradingWithActions.join(" 이고 ")]
      : [];
    entryChips = entry.chips;
    exitChips = exit.chips;
    tradingChips = trading.chips;
    indicatorChips = indicators.map((indicator, index) => ({
      id: indicator.id || `indicator-${index}`,
      label: indicatorDisplay(indicator, runtimeParams).label,
      target: { stage: "entry" as IntentStage },
    }));
    entryConditions = entry.rows.map((row) => row.condition);
    exitConditions = exit.rows.map((row) => row.condition);
    tradingConditions = trading.rows.map((row) => row.condition);
    entryComparisons = entry.rows
      .filter(({ negated }) => !negated)
      .flatMap(({ condition }) => comparisonsFromCondition(condition, "entry"));
    pureAndEntryComparisons = collectPureAndConditions(state.entry).flatMap((condition) =>
      comparisonsFromCondition(condition, "entry"),
    );
    exitComparisons = exit.rows
      .filter(({ negated }) => !negated)
      .flatMap(({ condition }) => comparisonsFromCondition(condition, "exit"));
    entryOperators = entryConditions.map((condition) => condition.operator);
    hasEntryRule = hasAnyCondition(state.entry);
    hasExitRule = hasAnyCondition(state.exit);
  }

  // Normalize comparison labels using the full indicator list for stage-based rules.
  const withIndicatorLabels = (rows: ComparisonRow[]): ComparisonRow[] =>
    rows.map((row) => {
      if (!row.key.startsWith("indicator:") || !row.label.includes("(")) return row;
      const [alias, output] = row.key.slice("indicator:".length).split(".");
      const found = indicators.find((indicator) => indicator.alias === alias);
      if (!found) return row;
      const base = indicatorDisplay(found, runtimeParams).label;
      const outputName = getIndicatorOutputLabel(
        String(resolveIntentValue(found.indicatorId, runtimeParams)),
        output,
      );
      return { ...row, label: outputName ? `${base} ${outputName}` : base };
    });
  entryComparisons = withIndicatorLabels(entryComparisons);
  pureAndEntryComparisons = withIndicatorLabels(pureAndEntryComparisons);
  exitComparisons = withIndicatorLabels(exitComparisons);

  const risk = riskItems(state.risk);
  const riskText = risk.text || riskNodeText;
  const positionText = positionSizingText(state);
  const orderText = strategyOrderText(state);
  const clauses = buildClauses({
    state,
    isGraph,
    indicators,
    runtimeParams,
    trigger,
    entryTexts,
    exitTexts,
    tradingTexts,
    entryChips,
    exitChips,
    tradingChips,
    indicatorChips,
    riskText,
    riskChips: risk.chips,
    positionText,
    orderText,
    entryActionSummary,
  });

  const warnings = buildWarnings({
    state,
    check,
    hasExitRule: hasExitRule || risk.chips.some((chip) => ["risk-stop-loss", "risk-take-profit", "risk-trailing-stop", "risk-time-stop"].includes(chip.id)),
    entryOperators,
    entryComparisons,
    pureAndEntryComparisons,
    exitComparisons,
    entryConditions,
    exitConditions,
    tradingConditions,
    hasLiveOnlyTrigger: liveTrigger,
    triggerLabels: trigger.labels,
  });

  return {
    clauses,
    warnings,
    isGraph,
    hasLiveOnlyTrigger: liveTrigger,
    entryOperators,
    hasEntryRule,
    hasExitRule,
  };
}

// ============================================================
// 한글 전략 이름 → 안전한 내부 metadata.id 슬러그
// ============================================================

const HANGUL_CHO = [
  "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h",
];
const HANGUL_JUNG = [
  "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu", "ui", "i",
];
const HANGUL_JONG = [
  "", "g", "kk", "gs", "n", "nj", "nh", "d", "l", "lg", "lm", "lb", "ls", "lt", "lp", "lh", "m", "b", "bs", "s", "ss", "ng", "j", "ch", "k", "t", "p", "h",
];

const SAFE_STRATEGY_ID = /^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$/;

export function isSafeStrategyId(id: string): boolean {
  return SAFE_STRATEGY_ID.test(id);
}

function romanizeHangul(text: string): string {
  let out = "";
  for (const char of text) {
    const code = char.codePointAt(0) ?? 0;
    if (code >= 0xac00 && code <= 0xd7a3) {
      const offset = code - 0xac00;
      const cho = Math.floor(offset / 588);
      const jung = Math.floor((offset % 588) / 28);
      const jong = offset % 28;
      out += `${HANGUL_CHO[cho]}${HANGUL_JUNG[jung]}${HANGUL_JONG[jong]}`;
    } else {
      out += char;
    }
  }
  return out;
}

/**
 * 한글/영문 전략 이름에서 저장 API가 받는 안전한 식별자(`^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$`)를
 * 만든다. 같은 이름이 이미 있으면 `_2`, `_3` … 접미사를 붙인다.
 */
export function generateStrategySlug(name: string, existingIds: readonly string[] = []): string {
  const romanized = romanizeHangul(name.normalize("NFKC")).toLowerCase();
  let slug = romanized
    .replace(/[^a-z0-9]+/g, "_")
    .replace(/_+/g, "_")
    .replace(/^_+|_+$/g, "");
  if (!slug) slug = "strategy";
  if (!/^[a-z0-9]/.test(slug)) slug = `strategy_${slug}`;
  slug = slug.slice(0, 56);
  const reserved = new Set(existingIds);
  if (!reserved.has(slug)) return slug;
  let index = 2;
  while (reserved.has(`${slug}_${index}`)) index += 1;
  return `${slug}_${index}`;
}
