/**
 * Token & formula composer helpers shared between Backtest and WTS.
 * Filters live-only operands (fund.*, event.*, quote_tick/order_fill/position_closed)
 * when `showLiveOptions` is false, detects existing live-only features in loaded YAML,
 * validates arithmetic expressions matching Rust `expression.rs`, and promotes numeric
 * literals into `$param` runtime parameters.
 */
import type {
  BuilderCondition,
  BuilderConditionGroup,
  BuilderGraphTrigger,
  BuilderIndicator,
  BuilderRuntimeParam,
  BuilderState,
  ConditionOperand,
  FundamentalField,
  RuntimeEventField,
  SessionField,
} from "../strategy/builder-types";
import { getIndicatorById, PARAM_REF, PRICE_FIELD_LABELS } from "../strategy/constants";
import { walkConditionGroup } from "../strategy/condition-group";

export const LIVE_ONLY_TRIGGERS: ReadonlySet<BuilderGraphTrigger> = new Set([
  "quote_tick",
  "order_fill",
  "position_closed",
]);

export const TRIGGER_OPTIONS: ReadonlyArray<{
  id: BuilderGraphTrigger;
  label: string;
  description: string;
  liveOnly: boolean;
}> = [
  { id: "bar_close", label: "봉 마감 시점", description: "각 캔들이 마감될 때 조건 평가", liveOnly: false },
  { id: "session_open", label: "장 시작 시점", description: "정규장 시작 시 1회 평가", liveOnly: false },
  { id: "session_close", label: "장 마감 시점", description: "정규장 마감 시 1회 평가", liveOnly: false },
  { id: "quote_tick", label: "실시간 틱", description: "시세 틱이 들어올 때마다 평가 (실전 전용)", liveOnly: true },
  { id: "order_fill", label: "주문 체결 시", description: "체결 이벤트 수신 직후 평가 (실전 전용)", liveOnly: true },
  { id: "position_closed", label: "포지션 청산 시", description: "전량 청산 완료 직후 평가 (실전 전용)", liveOnly: true },
];

export const FUNDAMENTAL_FIELD_OPTIONS: ReadonlyArray<{ value: FundamentalField; label: string }> = [
  { value: "per", label: "PER" },
  { value: "pbr", label: "PBR" },
  { value: "psr", label: "PSR" },
  { value: "roe", label: "ROE (%)" },
  { value: "roa", label: "ROA (%)" },
  { value: "operating_margin", label: "영업이익률 (%)" },
  { value: "net_margin", label: "순이익률 (%)" },
  { value: "gross_margin", label: "매출총이익률 (%)" },
  { value: "debt_to_equity", label: "부채비율 (%)" },
  { value: "current_ratio", label: "유동비율 (%)" },
  { value: "dividend_yield", label: "배당수익률 (%)" },
  { value: "earnings_yield", label: "이익수익률 (%)" },
  { value: "revenue_yoy", label: "매출 성장률 YoY (%)" },
  { value: "eps_yoy", label: "EPS 성장률 YoY (%)" },
  { value: "eps", label: "EPS" },
  { value: "bps", label: "BPS" },
  { value: "market_cap", label: "시가총액" },
  { value: "graham_number", label: "그레이엄 수치" },
  { value: "margin_of_safety", label: "안전마진 (%)" },
  { value: "peg", label: "PEG" },
];

export const EVENT_FIELD_OPTIONS: ReadonlyArray<{ value: RuntimeEventField; label: string }> = [
  { value: "side", label: "체결 방향 (BUY/SELL)" },
  { value: "fill_qty", label: "체결 수량" },
  { value: "fill_price", label: "체결 가격" },
  { value: "order_id", label: "주문 번호" },
];

export const SESSION_FIELD_OPTIONS: ReadonlyArray<{ value: SessionField; label: string }> = [
  { value: "open", label: "당일 시가" },
  { value: "high", label: "당일 고가" },
  { value: "low", label: "당일 저가" },
  { value: "close", label: "당일 종가" },
  { value: "change_pct", label: "당일 등락률 (%)" },
  { value: "volume", label: "당일 누적 거래량" },
  { value: "value", label: "당일 거래대금" },
];

export const POSITION_EXPRESSION_TOKENS: ReadonlyArray<{ token: string; label: string; hint: string }> = [
  { token: "position.bars_held", label: "경과 봉 수", hint: "진입 후 지난 캔들 수" },
  { token: "position.pnl_pct", label: "현재 수익률 %", hint: "평균 매수가 대비 수익률" },
  { token: "position.entry_price", label: "평균 매수가", hint: "현재 보유 포지션 평균 단가" },
  { token: "position.first_entry_price", label: "최초 매수가", hint: "추가 매수 전 최초 진입 단가" },
  { token: "position.quantity", label: "보유 수량", hint: "현재 보유 주식 수" },
  { token: "position.highest_price", label: "진입 후 고가", hint: "보유 기간 중 최고가" },
  { token: "position.lowest_price", label: "진입 후 저가", hint: "보유 기간 중 최저가" },
];

export const WEEKDAY_FULL_LABELS: Record<number, string> = {
  1: "월요일",
  2: "화요일",
  3: "수요일",
  4: "목요일",
  5: "금요일",
  6: "토요일",
  7: "일요일",
};

export interface LiveOnlyFeatureReport {
  hasLiveOnly: boolean;
  triggers: BuilderGraphTrigger[];
  hasFundamental: boolean;
  hasEvent: boolean;
  summary: string[];
}

function scanGroupLiveFeatures(
  group: BuilderConditionGroup | undefined,
  report: { hasFundamental: boolean; hasEvent: boolean },
): void {
  walkConditionGroup(group, (condition) => {
    const operands = [condition.left, condition.right, condition.low, condition.high];
    for (const op of operands) {
      if (!op) continue;
      if (op.type === "fundamental") report.hasFundamental = true;
      if (op.type === "event") report.hasEvent = true;
    }
  });
}

export function detectLiveOnlyFeatures(state: BuilderState): LiveOnlyFeatureReport {
  const triggers: BuilderGraphTrigger[] = [];
  const entrypoints = state.algorithm?.graph?.entrypoints ?? [];
  for (const ep of entrypoints) {
    if (LIVE_ONLY_TRIGGERS.has(ep.trigger) && !triggers.includes(ep.trigger)) {
      triggers.push(ep.trigger);
    }
  }
  if (
    state.algorithm?.graph?.entryTrigger &&
    LIVE_ONLY_TRIGGERS.has(state.algorithm.graph.entryTrigger) &&
    !triggers.includes(state.algorithm.graph.entryTrigger)
  ) {
    triggers.push(state.algorithm.graph.entryTrigger);
  }

  const flags = { hasFundamental: false, hasEvent: false };
  scanGroupLiveFeatures(state.entry, flags);
  scanGroupLiveFeatures(state.trading, flags);
  scanGroupLiveFeatures(state.exit, flags);

  for (const node of state.algorithm?.graph?.nodes ?? []) {
    const expr = typeof node.data?.expression === "string" ? node.data.expression : "";
    const writeExpr = typeof node.data?.write_expression === "string" ? node.data.write_expression : "";
    const combined = `${expr} ${writeExpr}`;
    if (/\bfund\./.test(combined)) flags.hasFundamental = true;
    if (/\bevent\./.test(combined)) flags.hasEvent = true;
  }

  const summary: string[] = [];
  if (triggers.length > 0) {
    summary.push(`실시간 트리거 (${triggers.join(", ")})`);
  }
  if (flags.hasEvent) summary.push("실시간 체결 이벤트 (event.*)");
  if (flags.hasFundamental) summary.push("재무·펀더멘털 지표 (fund.*)");

  return {
    hasLiveOnly: summary.length > 0,
    triggers,
    hasFundamental: flags.hasFundamental,
    hasEvent: flags.hasEvent,
    summary,
  };
}

export function compactIndicatorNameKo(nameKo: string): string {
  return nameKo.replace(/^([A-Z][A-Z0-9]*)\s*\([^)]+\)$/, "$1");
}

export function formatIndicatorChipLabel(indicator: BuilderIndicator): string {
  if (indicator.displayName) return indicator.displayName;
  const def = getIndicatorById(indicator.indicatorId);
  if (!def) return indicator.alias;
  const base = compactIndicatorNameKo(def.nameKo);
  const firstParam = Object.values(indicator.params)[0];
  return firstParam !== undefined ? `${base}(${firstParam})` : base;
}

export function formatOperandLabel(
  operand: ConditionOperand | undefined,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[] = [],
): string {
  if (!operand) return "?";
  switch (operand.type) {
    case "price": {
      const base = PRICE_FIELD_LABELS[operand.priceField ?? "close"] ?? operand.priceField ?? "종가";
      const prefix = operand.seriesTarget && operand.seriesTarget !== "self" ? `${operand.seriesTarget} ` : "";
      const tf = operand.seriesTimeframe && operand.seriesTimeframe !== "context" ? `(${operand.seriesTimeframe}) ` : "";
      return `${prefix}${tf}${base}`;
    }
    case "indicator": {
      const ind = indicators.find((item) => item.alias === operand.indicatorAlias);
      const base = ind ? formatIndicatorChipLabel(ind) : (operand.indicatorAlias || "지표");
      const def = ind ? getIndicatorById(ind.indicatorId) : undefined;
      const output = operand.indicatorOutput || ind?.output || "value";
      if (output !== "value") {
        const outLabel = def?.outputs.find((o) => o.id === output)?.name ?? output;
        return `${base}·${outLabel}`;
      }
      return base;
    }
    case "fundamental": {
      const item = FUNDAMENTAL_FIELD_OPTIONS.find((f) => f.value === operand.fundamentalField);
      return `${item?.label ?? `fund.${operand.fundamentalField ?? "per"}`} [실전]`;
    }
    case "event": {
      const item = EVENT_FIELD_OPTIONS.find((e) => e.value === operand.eventField);
      return `${item?.label ?? `event.${operand.eventField ?? "side"}`} [실전]`;
    }
    case "session": {
      const item = SESSION_FIELD_OPTIONS.find((s) => s.value === operand.sessionField);
      return item?.label ?? `session.${operand.sessionField ?? "close"}`;
    }
    case "calendar":
      return "요일";
    case "value": {
      const raw = operand.value;
      if (typeof raw === "string" && raw.startsWith("$")) {
        const name = raw.replace(/^\$(?:params\.)?/, "");
        const param = runtimeParams.find((p) => p.name === name);
        return param?.label ? `$${param.label}` : raw;
      }
      return String(raw ?? 0);
    }
  }
}

export const OPERATOR_CHIP_LABELS: Record<BuilderCondition["operator"], string> = {
  greater_than: ">",
  greater_equal: "≥",
  less_than: "<",
  less_equal: "≤",
  equals: "=",
  not_equal: "≠",
  cross_above: "상향돌파 ↗",
  cross_below: "하향돌파 ↘",
  breaks: "초과",
  between: "사이",
  rising: "연속 상승 ↑",
  falling: "연속 하락 ↓",
};

export function formatConditionSummary(
  condition: BuilderCondition,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[] = [],
): string {
  if (condition.isCandlestick && condition.candlestickAlias) {
    const signalLabel = condition.candlestickSignal === "bullish" ? "강세" : condition.candlestickSignal === "bearish" ? "약세" : "감지";
    return `${condition.negate ? "NOT " : ""}캔들 ${condition.candlestickAlias} ${signalLabel}`;
  }
  const leftBase = formatOperandLabel(condition.left, indicators, runtimeParams);
  const left = condition.slopeBars ? `${leftBase}(기울기 ${condition.slopeBars}봉)` : leftBase;
  const offsetNote =
    condition.candleScope?.reference === "closed_offset" && condition.candleScope.offsetBars
      ? `[직전 ${condition.candleScope.offsetBars}봉]`
      : "";
  const opLabel = OPERATOR_CHIP_LABELS[condition.operator] ?? condition.operator;
  let core: string;
  if (condition.operator === "between") {
    core = `${left}${offsetNote} ${formatOperandLabel(condition.low, indicators, runtimeParams)} ~ ${formatOperandLabel(condition.high, indicators, runtimeParams)} 사이`;
  } else if (condition.operator === "rising" || condition.operator === "falling") {
    core = `${left}${offsetNote} ${condition.lookbackBars ?? 3}봉 ${opLabel}`;
  } else {
    const rightBase = formatOperandLabel(condition.right, indicators, runtimeParams);
    const scalarSuffix =
      condition.compareOperation && condition.compareScalar !== undefined
        ? ` ${condition.compareOperation === "mul" ? "×" : condition.compareOperation === "div" ? "÷" : condition.compareOperation === "add" ? "+" : "−"} ${condition.compareScalar}`
        : "";
    core = `${left}${offsetNote} ${opLabel} ${rightBase}${scalarSuffix}`;
  }
  const temporal = condition.temporal
    ? condition.temporal.kind === "consecutive_bars"
      ? ` (${condition.temporal.bars}봉 연속)`
      : ` (최근 ${condition.temporal.bars}봉 내)`
    : "";
  return `${condition.negate ? "NOT " : ""}${core}${temporal}`;
}

export function conditionUsesLiveOnly(condition: BuilderCondition): boolean {
  return [condition.left, condition.right, condition.low, condition.high].some(
    (op) => op?.type === "fundamental" || op?.type === "event",
  );
}

/** Validates arithmetic / boolean formula expressions compatible with Rust `expression.rs`. */
export function validateExpressionSyntax(expression: string): string | null {
  const trimmed = expression.trim();
  if (!trimmed) return "조건 수식을 입력해 주세요.";
  let depth = 0;
  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed[i];
    if (ch === "(") depth += 1;
    else if (ch === ")") {
      depth -= 1;
      if (depth < 0) return "닫는 괄호 ')'가 여는 괄호 '('보다 많습니다.";
    }
  }
  if (depth !== 0) return "괄호 쌍이 맞지 않습니다.";
  if (/[+\-*/]{3,}/.test(trimmed)) return "연산자가 연속으로 잘못 입력되었습니다.";
  if (/[^A-Za-z0-9_.$[\]\s+\-*/%()<>=!&|,:'"]/.test(trimmed)) {
    return "지원하지 않는 문자가 포함되어 있습니다. 영문 식별자·숫자·사칙연산·비교 연산자를 사용해 주세요.";
  }
  return null;
}

export function sanitizeParamName(raw: string, existingNames: readonly string[]): string {
  const base = raw
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_]+/g, "_")
    .replace(/^_+|_+$/g, "") || "param";
  const safeBase = /^[a-z_]/.test(base) ? base : `p_${base}`;
  if (!existingNames.includes(safeBase)) return safeBase;
  let seq = 2;
  while (existingNames.includes(`${safeBase}_${seq}`)) seq += 1;
  return `${safeBase}_${seq}`;
}

export function promoteLiteralToRuntimeParam(
  existingParams: readonly BuilderRuntimeParam[],
  literalValue: number,
  suggestedName: string,
  suggestedLabel: string,
): { param: BuilderRuntimeParam; ref: string } {
  const existingNames = existingParams.map((p) => p.name);
  const name = sanitizeParamName(suggestedName, existingNames);
  const isInt = Number.isInteger(literalValue);
  const absVal = Math.max(Math.abs(literalValue), 1);
  const min = isInt ? Math.max(1, Math.floor(literalValue * 0.5)) : Number((literalValue - absVal * 0.5).toFixed(2));
  const max = isInt ? Math.max(literalValue + 1, Math.ceil(literalValue * 2)) : Number((literalValue + absVal * 0.5).toFixed(2));
  const step = isInt ? 1 : Number((absVal >= 10 ? 0.5 : 0.1).toFixed(2));
  const param: BuilderRuntimeParam = {
    id: `param_${name}`,
    name,
    label: suggestedLabel,
    title: suggestedLabel,
    type: isInt ? "int" : "float",
    defaultValue: literalValue,
    min,
    max,
    step,
    runtimeInput: true,
  };
  return { param, ref: `$${name}` };
}

export function isParamRef(value: unknown): value is string {
  return typeof value === "string" && PARAM_REF.test(value);
}
