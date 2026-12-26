"use client";

/**
 * 조건 편집기의 저장 형식·연산 의미는 유지한다. N13은 빠른 추가 패널의 표면을
 * shared theme token에 직접 귀속한다. OS 기반 dark variant나 바깥 광역 override로
 * 밝은 active tab을 덮는 방식은 저장 테마와 갈릴 수 있어 기각했다.
 */

import { useState, useCallback, useMemo } from "react";
import { ArrowDown, ArrowUp, Plus, Trash2, AlertCircle, GripVertical, Sparkles } from "@/generated/frontend-shared/ui/icons";
import { cn } from "@/lib/utils";
import { FUNDAMENTAL_PIT_BADGE, FUNDAMENTAL_PIT_NOTICE, groupUsesFundamental } from "@/lib/strategy-editor/fundamental-pit";
import type {
  BuilderRuntimeParam,
  BuilderIndicator,
  BuilderCondition,
  BuilderConditionGroup,
  BuilderCandleReference,
  BuilderCandleScope,
  BuilderCandleTimeframe,
  BuilderStageAction,
  BuilderStageActionType,
  BuilderStageSizingBasis,
  ConditionOperand,
  ConditionOperandType,
  ConditionOperator,
  ConditionTemplate,
  CandlestickTemplate,
  CandlestickSignal,
  RuntimeEventField,
} from "@/generated/frontend-shared/strategy/builder-types";
import {
  OPERATOR_SENTENCE_LABELS,
  CONDITION_TEMPLATES,
  CANDLESTICK_TEMPLATES,
  CANDLESTICK_SIGNAL_LABELS,
  CANDLESTICK_SIGNAL_OPTIONS,
  CANDLESTICK_TEMPLATE_CATEGORY_LABELS,
} from "@/generated/frontend-shared/strategy/builder-types";
import { CANDLESTICK_PATTERNS } from "@/generated/frontend-shared/strategy/constants";
import {
  CALENDAR_OPERATORS,
  MAX_GROUP_DEPTH,
  WEEKDAY_FULL_LABELS,
  addChildGroup,
  addConditionAt,
  barsProblem,
  buildLeftOperandUpdate,
  buildRightOperandUpdate,
  canAddChildGroup,
  canUseStageAction,
  countConditionsDeep,
  isWeekdayNumber,
  parseBarsInput,
  removeChildGroup,
  removeConditionAt,
  reorderConditionsAt,
  setGroupLogic,
  setGroupNegate,
  updateConditionAt,
} from "@/lib/strategy-editor/conditionGroupHelpers";
import { numericInputDisplay, operandForDisplay, refDisplay, refOptionLabel, resolveParamForDisplay, resolveParamRef } from "../builder-workspace-model";
import {
  buildConditionForIndicator,
  countIndicatorUsageAcrossGroups,
  findConditionIdsUsingIndicator,
  findMatchingPresetIndicator,
  isPlaceholderCloseGtZeroCondition,
} from "@/lib/strategy-editor/inline-indicator-helpers";
import {
  SLOPE_UNIT_MISMATCH_FIX_LABEL,
  SLOPE_UNIT_MISMATCH_TEXT,
  closedOffsetAxisLabel,
  compareOperationPreviewText,
  compareOperationProblem,
  conditionOperandLabel,
  getVisibleOperators,
  groupNegateHint,
  shouldShowFormingRepaintHint,
  shouldShowSlopeUnitMismatchGuard,
  slopeLivePreviewText,
  temporalPreviewText,
} from "@/lib/strategy-editor/condition-smart-hints";
import type { ParamValue } from "@/generated/frontend-shared/strategy/file-types";
import {
  ALL_INDICATORS,
  CANDLE_REFERENCE_OPTIONS,
  PRICE_FIELDS,
  SERIES_TARGET_OPTIONS,
  SERIES_TIMEFRAME_OPTIONS,
  candleReferenceLabel,
  getIndicatorById,
  seriesTargetLabel,
  seriesTimeframeLabel,
} from "@/generated/frontend-shared/strategy/constants";
import { isMinuteTimeframe } from "@/generated/frontend-shared/strategy/strategy-timeframes";
import {
  buildIndicatorNameCounts,
  getIndicatorDisplayName,
  getIndicatorOptionLabel,
  isIntradayOnlyIndicator,
} from "@/lib/strategy-editor/display-labels";

interface ConditionBuilderProps {
  title: string;
  stage?: "entry" | "trading" | "exit";
  conditionGroup: BuilderConditionGroup;
  indicators: BuilderIndicator[];
  onAddCondition: (condition: BuilderCondition) => void;
  onAddIndicator: (indicator: BuilderIndicator) => void;
  createIndicator: (indicatorId: string, alias?: string) => BuilderIndicator | null;
  onUpdateCondition: (id: string, updates: Partial<BuilderCondition>) => void;
  onRemoveCondition: (id: string) => void;
  onReorderConditions: (conditions: BuilderCondition[]) => void;
  onSetLogic: (logic: "AND" | "OR") => void;
  /** 중첩 그룹·그룹 부정까지 포함해 그룹 전체를 바꾼다. 주어지면 모든 편집이 이 경로를 쓴다. */
  onChangeGroup?: (group: BuilderConditionGroup) => void;
  eventFieldsEnabled?: boolean;
  /** `$buy_level` 같은 값 참조를 그 전략 매개변수 기본값으로 보이기 위한 목록(표시 전용). */
  runtimeParams?: BuilderRuntimeParam[];
  /** 인라인 지표 바에서 전체 지표 검색·편집 영역으로 이동한다. */
  onOpenIndicatorCatalog?: () => void;
  /** 인라인 지표 칩의 `×` 제거 동작. */
  onRemoveIndicator?: (indicatorId: string) => void;
  /** 다른 단계(진입·청산·보유 중)까지 포함한 조건 묶음. 지표 사용 횟수 표시용. */
  allConditionGroups?: BuilderConditionGroup[];
  /** 전략 실행 봉 주기. 일봉에서 장중 분봉 전용 지표 안내용. */
  signalTimeframe?: string;
}

export { CALENDAR_OPERATORS };
export { compareOperationProblem };

const CALENDAR_OPERATOR_LABELS: Partial<Record<ConditionOperator, string>> = {
  equals: "같음 (= 선택한 요일)",
  not_equal: "다름 (≠ 선택한 요일 제외)",
  between: "요일 구간 (예: 월~금)",
  greater_equal: "이후 요일 (≥)",
  less_equal: "이전 요일 (≤)",
};

const INLINE_INDICATOR_PRESETS: readonly {
  label: string;
  indicatorId: string;
  params?: Record<string, number>;
}[] = [
  { label: "이평선 5", indicatorId: "sma", params: { period: 5 } },
  { label: "이평선 20", indicatorId: "sma", params: { period: 20 } },
  { label: "이평선 60", indicatorId: "sma", params: { period: 60 } },
  { label: "RSI 14", indicatorId: "rsi", params: { period: 14 } },
  { label: "MACD", indicatorId: "macd" },
  { label: "볼린저밴드", indicatorId: "bollinger" },
];

type IndexSeriesCategory = "kr" | "us" | "multi";

const INDEX_SERIES_CATEGORY_LABELS: Record<"all" | IndexSeriesCategory, string> = {
  all: "전체",
  kr: "국내 지수",
  us: "미국 지수",
  multi: "상위 봉(다중주기)",
};

interface IndexSeriesPreset {
  id: string;
  category: IndexSeriesCategory;
  badge: string;
  title: string;
  description: string;
  seriesTarget: string;
  timeframe: BuilderCandleTimeframe;
  maPeriod?: number;
}

const INDEX_SERIES_PRESETS: readonly IndexSeriesPreset[] = [
  { id: "kospi_20", category: "kr", badge: "[국내 지수]", title: "KOSPI 일봉 > 20일 이평선", description: "코스피 지수가 20일선 위 강세장일 때만 매수 허용", seriesTarget: "kospi", timeframe: "1d", maPeriod: 20 },
  { id: "kospi_60", category: "kr", badge: "[국내 지수]", title: "KOSPI 일봉 > 60일 이평선", description: "코스피 중기 상승 추세 필터", seriesTarget: "kospi", timeframe: "1d", maPeriod: 60 },
  { id: "kosdaq_20", category: "kr", badge: "[국내 지수]", title: "KOSDAQ 일봉 > 20일 이평선", description: "코스닥 지수 20일선 위 강세 필터", seriesTarget: "kosdaq", timeframe: "1d", maPeriod: 20 },
  { id: "kospi200_20", category: "kr", badge: "[국내 지수]", title: "KOSPI200 일봉 > 20일 이평선", description: "코스피200 대형주 20일선 위 강세 필터", seriesTarget: "kospi200", timeframe: "1d", maPeriod: 20 },
  { id: "spx_50", category: "us", badge: "[미국 지수]", title: "S&P 500 일봉 > 50일 이평선", description: "미국 대형주 시장 중기 상승장 필터", seriesTarget: "spx", timeframe: "1d", maPeriod: 50 },
  { id: "comp_20", category: "us", badge: "[미국 지수]", title: "NASDAQ Composite 일봉 > 20일 이평선", description: "나스닥 종합지수 20일선 위 강세 필터", seriesTarget: "comp", timeframe: "1d", maPeriod: 20 },
  { id: "ndx_20", category: "us", badge: "[미국 지수]", title: "NASDAQ 100 일봉 > 20일 이평선", description: "나스닥 100 20일선 위 강세 필터", seriesTarget: "ndx", timeframe: "1d", maPeriod: 20 },
  { id: "dji_20", category: "us", badge: "[미국 지수]", title: "Dow Jones 일봉 > 20일 이평선", description: "다우존스 20일선 위 강세 필터", seriesTarget: "dji", timeframe: "1d", maPeriod: 20 },
  { id: "self_20", category: "multi", badge: "[다중 주기]", title: "현재 종목 일봉 > 20일 이평선", description: "분봉 전략에서 일봉 추세가 살아있는 종목만 매매", seriesTarget: "self", timeframe: "1d", maPeriod: 20 },
  { id: "manual", category: "multi", badge: "[직접 설정]", title: "지수·봉 직접 골라 빈 조건 추가", description: "조건 카드의 비교 대상·봉 기준에서 지수·봉을 직접 고릅니다.", seriesTarget: "kospi", timeframe: "1d" },
];

const TEMPLATE_CATEGORY_LABELS: Record<string, string> = {
  oscillator: "오실레이터",
  crossover: "이동평균 교차",
  band: "밴드 전략",
  trend: "추세",
};

const DEFAULT_CANDLE_SCOPE: BuilderCandleScope = {
  seriesTarget: "self",
  timeframe: "context",
  reference: "last_closed",
  offsetBars: 1,
};

const DEFAULT_STAGE_ACTION: BuilderStageAction = {
  type: "scale_in",
  sizingBasis: "strategy_default",
  value: 1,
};

const STAGE_ACTION_LABELS: Record<BuilderStageActionType, string> = {
  none: "신호만 기록",
  scale_in: "추가매수",
  scale_out: "분할매도",
};

const STAGE_SIZING_LABELS: Record<BuilderStageSizingBasis, string> = {
  strategy_default: "워치봇 실행 수량 설정 사용",
  fixed_quantity: "고정 주수",
  available_cash_pct: "사용가능 예수금 대비 %",
  entry_quantity_pct: "최초 진입 수량 대비 %",
  holding_quantity_pct: "현재 보유 수량 대비 %",
};

const OPERAND_TYPE_LABELS: Record<ConditionOperandType, string> = {
  price: "가격",
  indicator: "지표",
  value: "비교값",
  fundamental: "펀더멘털 (워치봇 실전 전용)",
  calendar: "달력",
  session: "당일(세션)",
  event: "체결 사건",
};

const LEFT_OPERAND_TYPES: ConditionOperandType[] = ["price", "indicator", "fundamental", "session", "calendar"];
const RIGHT_OPERAND_TYPES: ConditionOperandType[] = ["indicator", "price", "value", "fundamental", "session", "calendar"];

const EVENT_FIELD_OPTIONS: Array<{
  value: RuntimeEventField;
  label: string;
  description: string;
}> = [
  { value: "side", label: "매수·매도 방향", description: "매수 또는 매도" },
  { value: "fill_qty", label: "이번 체결 수량", description: "이번에 체결된 수량입니다. 누적 수량이 아닙니다." },
  { value: "fill_price", label: "이번 체결 가격", description: "실제 체결 단가입니다." },
  { value: "order_id", label: "증권사 주문번호", description: "이 워치봇 작업의 주문번호입니다." },
];

// 급등주 탐색: 당일(세션) 집계 소스. 예) 현재가 ≥ 당일고가, 당일 거래대금 > 5억.
const SESSION_FIELD_OPTIONS: { value: string; label: string }[] = [
  { value: "high", label: "당일 고가" },
  { value: "low", label: "당일 저가" },
  { value: "open", label: "당일 시가" },
  { value: "close", label: "당일 종가(현재)" },
  { value: "change_pct", label: "당일 등락률(%)" },
  { value: "value", label: "당일 거래대금(시장 통화)" },
  { value: "volume", label: "당일 거래량" },
];

// 테마 E §1.5: 가치/퀄리티 펀더멘털 소스(`fund.*`). 라벨은 한국어.
const FUNDAMENTAL_FIELD_OPTIONS: { value: string; label: string }[] = [
  { value: "per", label: "PER (주가수익비율)" },
  { value: "pbr", label: "PBR (주가순자산비율)" },
  { value: "psr", label: "PSR (주가매출비율)" },
  { value: "roe", label: "ROE 자기자본이익률(%)" },
  { value: "roa", label: "ROA 총자산이익률(%)" },
  { value: "operating_margin", label: "영업이익률(%)" },
  { value: "net_margin", label: "순이익률(%)" },
  { value: "gross_margin", label: "매출총이익률(%)" },
  { value: "debt_to_equity", label: "부채비율" },
  { value: "current_ratio", label: "유동비율" },
  { value: "dividend_yield", label: "배당수익률(%)" },
  { value: "earnings_yield", label: "이익수익률(%) =1/PER" },
  { value: "revenue_yoy", label: "매출성장률 YoY(%)" },
  { value: "eps_yoy", label: "EPS성장률 YoY(%)" },
  { value: "eps", label: "EPS 주당순이익" },
  { value: "bps", label: "BPS 주당순자산" },
  { value: "market_cap", label: "시가총액" },
  { value: "graham_number", label: "그레이엄수(내재가치)" },
  { value: "margin_of_safety", label: "안전마진(%) vs 그레이엄수" },
  { value: "peg", label: "PEG (PER/성장률)" },
];

const OPERATOR_HELP_TEXT: Record<ConditionOperator, string> = {
  not_equal: "두 값이 다르면 참입니다.",
  breaks: "왼쪽 값이 오른쪽 값보다 크면 참입니다.",
  greater_than: "왼쪽 값이 오른쪽 값보다 큰 동안 계속 참입니다. 같은 값은 제외됩니다.",
  less_than: "왼쪽 값이 오른쪽 값보다 작은 동안 계속 참입니다. 같은 값은 제외됩니다.",
  greater_equal: "왼쪽 값이 오른쪽 값보다 크거나 같으면 참입니다. 같은 값도 포함합니다.",
  less_equal: "왼쪽 값이 오른쪽 값보다 작거나 같으면 참입니다. 같은 값도 포함합니다.",
  cross_above: "직전 봉에서는 아래였고 이번 기준 봉에서 위로 올라선 경우만 참입니다.",
  cross_below: "직전 봉에서는 위였고 이번 기준 봉에서 아래로 내려간 경우만 참입니다.",
  equals: "두 값이 같을 때 참입니다. 가격/지표 비교에서는 자주 쓰지 않습니다.",
  between: "왼쪽 값이 하한 이상 상한 이하이면 참입니다. 양끝을 포함합니다.",
  rising: "지정한 봉 수 동안 매 봉 값이 이전 봉보다 커지면 참입니다.",
  falling: "지정한 봉 수 동안 매 봉 값이 이전 봉보다 작아지면 참입니다.",
};

function createDefaultOperand(
  type: ConditionOperandType,
  indicators: BuilderIndicator[],
  avoidAlias?: string,
): ConditionOperand {
  if (type === "price") {
    return { type: "price", priceField: "close" };
  }
  if (type === "value") {
    return { type: "value", value: 0 };
  }
  if (type === "fundamental") {
    return { type: "fundamental", fundamentalField: "per" };
  }
  if (type === "session") {
    return { type: "session", sessionField: "high" };
  }
  if (type === "event") {
    return { type: "event", eventField: "side" };
  }
  if (type === "calendar") {
    return { type: "calendar", calendarField: "weekday" };
  }

  const preferred = indicators.find((indicator) => indicator.alias !== avoidAlias) || indicators[0];
  if (!preferred) {
    return { type: "price", priceField: "close" };
  }
  const def = getIndicatorById(preferred.indicatorId);
  return {
    type: "indicator",
    indicatorAlias: preferred.alias,
    indicatorOutput: preferred.output || def?.defaultOutput || def?.outputs[0]?.id || "value",
  };
}

export function isSelfComparingCondition(condition: BuilderCondition): boolean {
  const isBetween = condition.operator === "between";
  const isTrend = condition.operator === "rising" || condition.operator === "falling";
  if (isBetween || isTrend) return false;
  if (condition.left.type !== "indicator" || condition.right.type !== "indicator") return false;
  if (!condition.left.indicatorAlias || condition.left.indicatorAlias !== condition.right.indicatorAlias) {
    return false;
  }
  if ((condition.left.indicatorOutput ?? "value") !== (condition.right.indicatorOutput ?? "value")) {
    return false;
  }
  if ((condition.left.seriesTarget?.trim() || "self") !== (condition.right.seriesTarget?.trim() || "self")) {
    return false;
  }
  if ((condition.left.seriesTimeframe?.trim() || "context") !== (condition.right.seriesTimeframe?.trim() || "context")) {
    return false;
  }
  if (condition.compareOperation || (condition.compareScalar !== undefined && condition.compareScalar !== 1)) {
    return false;
  }
  if (
    condition.slopeBars !== undefined &&
    condition.slopeBars !== null &&
    String(condition.slopeBars).trim() !== ""
  ) {
    return false;
  }
  return true;
}

export function ConditionBuilder({
  title,
  stage = "entry",
  conditionGroup,
  indicators,
  onAddCondition,
  onAddIndicator,
  createIndicator,
  onUpdateCondition,
  onRemoveCondition,
  onReorderConditions,
  onSetLogic,
  onChangeGroup,
  eventFieldsEnabled = false,
  runtimeParams = [],
  onOpenIndicatorCatalog,
  onRemoveIndicator,
  allConditionGroups,
  signalTimeframe = "1d",
}: ConditionBuilderProps) {
  const [templateTab, setTemplateTab] = useState<"indicator" | "index" | "candlestick" | null>(null);
  const [indexQuery, setIndexQuery] = useState("");
  const [indexCategory, setIndexCategory] = useState<"all" | IndexSeriesCategory>("all");
  const [drag, setDrag] = useState<{ key: string; from: number; over: number | null } | null>(null);
  const [confirmRemoveId, setConfirmRemoveId] = useState<string | null>(null);

  const templatesByCategory = useMemo(() => {
    const grouped: Record<string, ConditionTemplate[]> = {};
    CONDITION_TEMPLATES.forEach(t => {
      if (!grouped[t.category]) grouped[t.category] = [];
      grouped[t.category].push(t);
    });
    return grouped;
  }, []);

  const candleTemplatesByCategory = useMemo(() => {
    const grouped: Record<string, CandlestickTemplate[]> = {};
    CANDLESTICK_TEMPLATES.forEach(t => {
      if (!grouped[t.category]) grouped[t.category] = [];
      grouped[t.category].push(t);
    });
    return grouped;
  }, []);

  const handleApplyTemplate = useCallback((template: ConditionTemplate) => {
    const existingAliases = new Set(indicators.map(i => i.alias));

    template.indicators.forEach(indSpec => {
      if (!existingAliases.has(indSpec.alias)) {
        const newIndicator = createIndicator(indSpec.id, indSpec.alias);
        if (newIndicator) {
          newIndicator.params = { ...indSpec.params };
          if (indSpec.output) {
            newIndicator.output = indSpec.output;
          }
          onAddIndicator(newIndicator);
        }
      }
    });

    const cond = template.condition;
    let leftOperand: ConditionOperand;

    if (cond.leftIndicator === "close" || cond.leftIndicator === "open" ||
        cond.leftIndicator === "high" || cond.leftIndicator === "low") {
      leftOperand = {
        type: "price",
        priceField: cond.leftIndicator as "close" | "open" | "high" | "low",
      };
    } else {
      leftOperand = {
        type: "indicator",
        indicatorAlias: cond.leftIndicator,
        indicatorOutput: cond.leftOutput || "value",
      };
    }

    let rightOperand: ConditionOperand;
    if (cond.rightType === "value") {
      rightOperand = {
        type: "value",
        value: cond.rightValue ?? 0,
      };
    } else {
      rightOperand = {
        type: "indicator",
        indicatorAlias: cond.rightIndicator,
        indicatorOutput: cond.rightOutput || "value",
      };
    }

    const newCondition: BuilderCondition = {
      id: `cond_${Date.now()}`,
      left: leftOperand,
      operator: cond.operator,
      right: rightOperand,
    };

    onAddCondition(newCondition);
    setTemplateTab(null);
  }, [indicators, createIndicator, onAddIndicator, onAddCondition]);

  const handleApplyCandlestickTemplate = useCallback((template: CandlestickTemplate) => {
    const existingAliases = new Set(indicators.map(i => i.alias));
    const alias = `${template.patternId}_1`;

    if (!existingAliases.has(alias)) {
      const newIndicator = createIndicator(template.patternId, alias);
      if (newIndicator) {
        onAddIndicator(newIndicator);
      }
    }

    const newCondition: BuilderCondition = {
      id: `cond_${Date.now()}`,
      isCandlestick: true,
      candlestickAlias: alias,
      candlestickSignal: template.signal,
      left: { type: "indicator", indicatorAlias: alias, indicatorOutput: "value" },
      operator: "greater_than",
      right: { type: "value", value: 0 },
    };

    onAddCondition(newCondition);
    setTemplateTab(null);
  }, [indicators, createIndicator, onAddIndicator, onAddCondition]);

  const makeEmptyCondition = useCallback((): BuilderCondition => {
    const firstIndicator = indicators[0];
    return {
      id: `cond_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
      left: createDefaultOperand("price", indicators),
      operator: "greater_than",
      right: firstIndicator ? createDefaultOperand("indicator", indicators) : createDefaultOperand("value", indicators),
    };
  }, [indicators]);

  const filteredIndexPresets = useMemo(() => {
    const query = indexQuery.trim().toLowerCase();
    return INDEX_SERIES_PRESETS.filter((preset) => {
      if (indexCategory !== "all" && preset.category !== indexCategory) return false;
      if (!query) return true;
      return `${preset.title} ${preset.badge} ${preset.description}`.toLowerCase().includes(query);
    });
  }, [indexQuery, indexCategory]);

  const focusConditionElement = useCallback((conditionId: string) => {
    if (typeof document === "undefined") return;
    const element = document.getElementById(`condition-${conditionId}`);
    if (!element) return;
    element.scrollIntoView({ behavior: "smooth", block: "center" });
    element.classList.add("se-focus-flash");
    window.setTimeout(() => {
      element.classList.remove("se-focus-flash");
    }, 1200);
  }, []);

  const handleUseIndicatorInCondition = useCallback((indicator: BuilderIndicator, nextIndicators?: BuilderIndicator[]) => {
    const nextCond = buildConditionForIndicator(indicator, stage, nextIndicators ?? indicators);
    if (
      (conditionGroup.groups?.length ?? 0) === 0 &&
      conditionGroup.conditions.length === 1 &&
      isPlaceholderCloseGtZeroCondition(conditionGroup.conditions[0])
    ) {
      onUpdateCondition(conditionGroup.conditions[0].id, {
        left: nextCond.left,
        operator: nextCond.operator,
        right: nextCond.right,
        low: undefined,
        high: undefined,
        isCandlestick: undefined,
        candlestickAlias: undefined,
        candlestickSignal: undefined,
      });
    } else {
      onAddCondition(nextCond);
    }
  }, [conditionGroup, indicators, onAddCondition, onUpdateCondition, stage]);

  const handleQuickAddIndicator = useCallback((preset: typeof INLINE_INDICATOR_PRESETS[number]) => {
    const existing = findMatchingPresetIndicator(indicators, preset);
    if (existing) {
      const stageCondIds = findConditionIdsUsingIndicator(conditionGroup, existing.alias);
      if (stageCondIds.length > 0) {
        focusConditionElement(stageCondIds[0]);
      } else {
        handleUseIndicatorInCondition(existing);
      }
      return;
    }
    const created = createIndicator(preset.indicatorId);
    if (!created) return;
    if (preset.params) {
      created.params = { ...created.params, ...preset.params };
    }
    onAddIndicator(created);
    if (
      (conditionGroup.groups?.length ?? 0) === 0 &&
      (conditionGroup.conditions.length === 0 ||
        (conditionGroup.conditions.length === 1 && isPlaceholderCloseGtZeroCondition(conditionGroup.conditions[0])))
    ) {
      handleUseIndicatorInCondition(created, [...indicators, created]);
    }
  }, [conditionGroup, createIndicator, focusConditionElement, handleUseIndicatorInCondition, indicators, onAddIndicator]);

  const handleApplyIndexPreset = useCallback((preset: IndexSeriesPreset) => {
    let alias: string | undefined;
    if (preset.maPeriod !== undefined) {
      const existing = indicators.find(
        (indicator) => String(indicator.indicatorId) === "sma" && Number(indicator.params?.period) === preset.maPeriod,
      );
      if (existing) {
        alias = existing.alias;
      } else {
        const created = createIndicator("sma");
        if (!created) return;
        created.params = { ...created.params, period: preset.maPeriod };
        onAddIndicator(created);
        alias = created.alias;
      }
    }
    const candleScope: BuilderCandleScope = {
      seriesTarget: preset.seriesTarget,
      timeframe: preset.timeframe,
      reference: "last_closed",
      offsetBars: 1,
    };
    const nextCondition: BuilderCondition = preset.maPeriod !== undefined && alias
      ? {
          id: `cond_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
          left: { type: "price", priceField: "close" },
          operator: "greater_than",
          right: { type: "indicator", indicatorAlias: alias, indicatorOutput: "value" },
          candleScope,
        }
      : { ...makeEmptyCondition(), candleScope };
    onAddCondition(nextCondition);
    setTemplateTab(null);
  }, [indicators, createIndicator, onAddIndicator, onAddCondition, makeEmptyCondition]);

  // 루트는 기존 액션(하위 호환), 중첩 그룹은 그룹 전체 갱신(onChangeGroup)으로 편집한다.
  const canNest = Boolean(onChangeGroup);
  const ops = {
    add: (path: number[], condition: BuilderCondition) =>
      path.length === 0 ? onAddCondition(condition) : onChangeGroup?.(addConditionAt(conditionGroup, path, condition)),
    update: (path: number[], id: string, updates: Partial<BuilderCondition>) =>
      path.length === 0 ? onUpdateCondition(id, updates) : onChangeGroup?.(updateConditionAt(conditionGroup, path, id, updates)),
    remove: (path: number[], id: string) =>
      path.length === 0 ? onRemoveCondition(id) : onChangeGroup?.(removeConditionAt(conditionGroup, path, id)),
    reorder: (path: number[], conditions: BuilderCondition[]) =>
      path.length === 0 ? onReorderConditions(conditions) : onChangeGroup?.(reorderConditionsAt(conditionGroup, path, conditions)),
    setLogic: (path: number[], logic: "AND" | "OR") =>
      path.length === 0 ? onSetLogic(logic) : onChangeGroup?.(setGroupLogic(conditionGroup, path, logic)),
  };

  const handleDragEnd = (path: number[], conditions: BuilderCondition[]) => {
    if (drag && drag.key === path.join(".") && drag.over !== null && drag.from !== drag.over) {
      const next = [...conditions];
      const [removed] = next.splice(drag.from, 1);
      next.splice(drag.over, 0, removed);
      ops.reorder(path, next);
    }
    setDrag(null);
  };

  const handleMoveCondition = (path: number[], conditions: BuilderCondition[], index: number, offset: -1 | 1) => {
    const target = index + offset;
    if (target < 0 || target >= conditions.length) return;
    const next = [...conditions];
    const [moved] = next.splice(index, 1);
    next.splice(target, 0, moved);
    ops.reorder(path, next);
  };

  const tradingActionTypes = useMemo(() => {
    return new Set(
      conditionGroup.conditions
        .map((condition) => condition.stageAction?.type)
        .filter((type): type is Exclude<BuilderStageActionType, "none"> => Boolean(type) && type !== "none"),
    );
  }, [conditionGroup.conditions]);
  const hasMixedTradingActions = stage === "trading" && tradingActionTypes.size > 1;

  const renderGroup = (group: BuilderConditionGroup, path: number[]): React.ReactNode => {
    const key = path.join(".");
    const depth = path.length + 1;
    const nested = path.length > 0;
    const children = group.groups ?? [];
    const connector = (
      <div className="flex items-center gap-3 py-2" aria-hidden="true">
        <div className="flex-1 border-t border-slate-200" />
        <span className="px-3 py-1 text-xs font-semibold text-slate-400 bg-slate-100 rounded-full">
          {group.logic}
        </span>
        <div className="flex-1 border-t border-slate-200" />
      </div>
    );
    const body = (
      <>
        <div className="space-y-3">
          {group.conditions.map((cond, index) => (
            <div key={cond.id} id={`condition-${cond.id}`} data-condition-id={cond.id}>
              {index > 0 && connector}
              {cond.isCandlestick ? (
                <CandlestickConditionCard
                  condition={cond}
                  indicators={indicators}
                  index={index}
                  isDragging={drag?.key === key && drag.from === index}
                  isDragOver={drag?.key === key && drag.over === index}
                  onUpdate={(updates) => ops.update(path, cond.id, updates)}
                  onRemove={() => ops.remove(path, cond.id)}
                  onDragStart={() => setDrag({ key, from: index, over: null })}
                  onDragOver={(e) => {
                    e.preventDefault();
                    if (drag && drag.key === key && drag.from !== index && drag.over !== index) setDrag({ ...drag, over: index });
                  }}
                  onDragEnd={() => handleDragEnd(path, group.conditions)}
                  onMoveUp={() => handleMoveCondition(path, group.conditions, index, -1)}
                  onMoveDown={() => handleMoveCondition(path, group.conditions, index, 1)}
                  canMoveUp={index > 0}
                  canMoveDown={index < group.conditions.length - 1}
                  runtimeParams={runtimeParams}
                />
              ) : (
                <ConditionCard
                  condition={cond}
                  indicators={indicators}
                  index={index}
                  isDragging={drag?.key === key && drag.from === index}
                  isDragOver={drag?.key === key && drag.over === index}
                  onUpdate={(updates) => ops.update(path, cond.id, updates)}
                  showStageAction={stage === "trading" && canUseStageAction(stage, path)}
                  nestedTradingNote={stage === "trading" && !canUseStageAction(stage, path)}
                  onRemove={() => ops.remove(path, cond.id)}
                  onDragStart={() => setDrag({ key, from: index, over: null })}
                  onDragOver={(e) => {
                    e.preventDefault();
                    if (drag && drag.key === key && drag.from !== index && drag.over !== index) setDrag({ ...drag, over: index });
                  }}
                  onDragEnd={() => handleDragEnd(path, group.conditions)}
                  onMoveUp={() => handleMoveCondition(path, group.conditions, index, -1)}
                  onMoveDown={() => handleMoveCondition(path, group.conditions, index, 1)}
                  canMoveUp={index > 0}
                  canMoveDown={index < group.conditions.length - 1}
                  eventFieldsEnabled={eventFieldsEnabled}
                  runtimeParams={runtimeParams}
                  signalTimeframe={signalTimeframe}
                />
              )}
            </div>
          ))}

          {group.conditions.length === 0 && children.length === 0 && !nested && (
            <div className="text-center py-8 text-slate-400 border-2 border-dashed border-slate-200 rounded-lg">
              <p className="text-sm">조건이 없습니다</p>
              <p className="text-xs mt-1">아래에서 템플릿을 선택하거나 직접 추가하세요</p>
            </div>
          )}
          {group.conditions.length === 0 && children.length === 0 && nested && (
            <p className="text-xs text-[var(--ds-danger)]" role="alert">이 하위 그룹에 조건이 없습니다. 조건을 추가하거나 그룹을 삭제하세요.</p>
          )}
        </div>

        {children.map((child, i) => (
          <div key={`${key}.${i}`} className="mt-3">
            {(group.conditions.length > 0 || i > 0) && connector}
            {renderGroup(child, [...path, i])}
          </div>
        ))}

        {canNest && (
          <div className="mt-3 flex flex-wrap items-center gap-2">
            {nested && (
              <button
                type="button"
                className="ds-btn ds-btn--secondary"
                onClick={() => ops.add(path, makeEmptyCondition())}
                aria-label={`하위 그룹 ${path.map((n) => n + 1).join("-")}에 조건 추가`}
              >
                <Plus className="w-3.5 h-3.5" /> 조건 추가
              </button>
            )}
            <button
              type="button"
              className="ds-btn ds-btn--secondary"
              disabled={!canAddChildGroup(path)}
              onClick={() => onChangeGroup?.(addChildGroup(conditionGroup, path))}
              aria-label={nested ? `하위 그룹 ${path.map((n) => n + 1).join("-")}에 하위 그룹 추가` : "하위 그룹 추가"}
            >
              <Plus className="w-3.5 h-3.5" /> 하위 그룹 추가
            </button>
            {!canAddChildGroup(path) && (
              <span className="text-[11px] text-slate-500" role="note">최대 {MAX_GROUP_DEPTH}단계까지 중첩할 수 있습니다</span>
            )}
          </div>
        )}
      </>
    );
    if (!nested) return body;
    return (
      <section
        className="rounded-xl border border-slate-300 border-l-4 bg-[var(--ds-surface-sunken)] p-3"
        style={{ marginLeft: Math.min(path.length, 3) * 4 }}
        aria-label={`하위 그룹 ${path.map((n) => n + 1).join("-")} (깊이 ${depth})`}
      >
        <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
          <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-semibold text-slate-600">
            깊이 {depth}/{MAX_GROUP_DEPTH}{group.negate ? " · NOT" : ""}
          </span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              aria-pressed={Boolean(group.negate)}
              className={cn("ds-btn ds-btn--secondary", group.negate && "is-active")}
              onClick={() => onChangeGroup?.(setGroupNegate(conditionGroup, path, !group.negate))}
              aria-label={`NOT 하위 그룹 ${path.map((n) => n + 1).join("-")} 부정`}
            >
              NOT
            </button>
            <select
              value={group.logic}
              onChange={(e) => ops.setLogic(path, e.target.value as "AND" | "OR")}
              className="px-3 py-1.5 text-xs font-medium border border-slate-200 rounded-lg bg-white text-slate-700 focus-ring"
              aria-label={`하위 그룹 ${path.map((n) => n + 1).join("-")} 논리 연산자`}
            >
              <option value="AND">AND (모두 충족)</option>
              <option value="OR">OR (하나 충족)</option>
            </select>
            <button
              type="button"
              className="p-1.5 text-slate-400 hover:text-red-500 rounded-lg focus-ring"
              onClick={() => onChangeGroup?.(removeChildGroup(conditionGroup, path))}
              aria-label={`하위 그룹 ${path.map((n) => n + 1).join("-")} 삭제`}
            >
              <Trash2 className="w-4 h-4" />
            </button>
          </div>
        </div>
        {group.negate ? (
          <p data-testid="group-negate-hint" className="se-smart-chip se-smart-chip--info mb-2">
            {groupNegateHint(group.logic)}
          </p>
        ) : null}
        {body}
      </section>
    );
  };

  const hasUnusedInStage = indicators.some(
    (indicator) => findConditionIdsUsingIndicator(conditionGroup, indicator.alias).length === 0,
  );

  return (
    <div className="ds-builder-editor space-y-4">
      {/* Header */}
      <div className="flex items-center justify-between">
        <h4 className="text-subheading text-slate-800 flex items-center gap-2">
          {title}
          {countConditionsDeep(conditionGroup) > 0 && (
            <span className="px-1.5 py-0.5 text-xs bg-primary/10 text-[color-mix(in_srgb,var(--ds-primary)_70%,var(--ds-ink))] rounded">
              {countConditionsDeep(conditionGroup)}
            </span>
          )}
        </h4>
        <div className="flex items-center gap-2">
          {canNest && (
            <button
              type="button"
              onClick={() => onChangeGroup?.(setGroupNegate(conditionGroup, [], !conditionGroup.negate))}
              aria-pressed={Boolean(conditionGroup.negate)}
              className={cn("ds-btn ds-btn--secondary", conditionGroup.negate && "is-active")}
              aria-label="NOT 전체 조건 묶음 부정"
            >
              NOT
            </button>
          )}
          <select
            value={conditionGroup.logic}
            onChange={(e) => onSetLogic(e.target.value as "AND" | "OR")}
            className="px-3 py-1.5 text-xs font-medium border border-slate-200 rounded-lg bg-white text-slate-700 focus-ring"
            aria-label="조건 논리 연산자"
          >
            <option value="AND">AND (모두 충족)</option>
            <option value="OR">OR (하나 충족)</option>
          </select>
        </div>
      </div>

      {conditionGroup.negate ? (
        <p data-testid="group-negate-hint" className="se-smart-chip se-smart-chip--info">
          {groupNegateHint(conditionGroup.logic)}
        </p>
      ) : null}

      {/* 인라인 지표 바로 추가 */}
      <div data-testid="inline-indicator-quick-add" className="se-inline-ind-bar" aria-label="지표 바로 추가">
        <span className="ds-label">지표 바로 추가</span>
        {indicators.length > 0 ? (
          indicators.map((indicator, index) => {
            const stageCondIds = findConditionIdsUsingIndicator(conditionGroup, indicator.alias);
            const totalUsage = countIndicatorUsageAcrossGroups(
              allConditionGroups ?? [conditionGroup],
              indicator.alias,
            );
            const used = stageCondIds.length > 0;
            const displayName = getIndicatorDisplayName(indicator);
            return (
              <span key={indicator.id || index} className="se-inline-ind-item">
                <span
                  className="se-inline-ind-pill"
                  data-testid="inline-indicator-chip"
                  data-indicator-alias={indicator.alias}
                >
                  <button
                    type="button"
                    className="se-inline-ind-chip-main"
                    title={used ? "클릭하면 사용 중인 조건으로 이동합니다" : "클릭하면 이 지표로 아래 조건에 바로 적용합니다"}
                    onClick={() => (used ? focusConditionElement(stageCondIds[0]) : handleUseIndicatorInCondition(indicator))}
                  >
                    {displayName}
                    {used ? (
                      <span className="se-inline-ind-state se-inline-ind-state--used">사용 {stageCondIds.length}</span>
                    ) : (
                      <span className="se-inline-ind-state se-inline-ind-state--unused">+조건</span>
                    )}
                  </button>
                  {onRemoveIndicator ? (
                    <button
                      type="button"
                      className="se-inline-ind-remove"
                      aria-label={`${displayName} 지표 제거`}
                      title="지표 제거"
                      onClick={() => {
                        if (totalUsage === 0) {
                          onRemoveIndicator(indicator.id);
                          setConfirmRemoveId(null);
                        } else {
                          setConfirmRemoveId(indicator.id);
                        }
                      }}
                    >
                      ×
                    </button>
                  ) : null}
                </span>
                {onRemoveIndicator && confirmRemoveId === indicator.id ? (
                  <span className="se-inline-ind-confirm" role="alert">
                    <span>조건 {totalUsage}개 함께 삭제?</span>
                    <button
                      type="button"
                      className="ds-btn ds-btn--danger ds-btn--sm"
                      onClick={() => {
                        onRemoveIndicator(indicator.id);
                        setConfirmRemoveId(null);
                      }}
                    >
                      삭제
                    </button>
                    <button
                      type="button"
                      className="ds-btn ds-btn--ghost ds-btn--sm"
                      onClick={() => setConfirmRemoveId(null)}
                    >
                      취소
                    </button>
                  </span>
                ) : null}
              </span>
            );
          })
        ) : (
          <span className="ds-caption">아직 추가한 지표가 없습니다.</span>
        )}
        {hasUnusedInStage ? (
          <span data-testid="inline-ind-usage-hint" className="se-inline-ind-hint">
            칩 클릭 → 조건에 적용
          </span>
        ) : null}
        <div className="se-inline-ind-actions">
          {INLINE_INDICATOR_PRESETS.map((preset) => {
            const existing = findMatchingPresetIndicator(indicators, preset);
            return (
              <button
                key={preset.label}
                type="button"
                className={existing ? "ds-btn ds-btn--secondary ds-btn--sm is-active" : "ds-btn ds-btn--secondary ds-btn--sm"}
                aria-pressed={Boolean(existing)}
                data-preset-added={existing ? "true" : "false"}
                onClick={() => handleQuickAddIndicator(preset)}
              >
                {existing ? `✓ ${preset.label}` : `+ ${preset.label}`}
              </button>
            );
          })}
          {onOpenIndicatorCatalog && (
            <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" onClick={onOpenIndicatorCatalog}>
              {`전체 지표 검색·편집 (${ALL_INDICATORS.length}종)…`}
            </button>
          )}
        </div>
      </div>

      {stage === "trading" && (
        <div
          className={cn(
            "rounded-2xl border p-3 text-xs leading-5",
            hasMixedTradingActions
              // 바탕·글자를 ds 토큰으로 만든다 — `dark:` 는 OS 설정을 따라 앱 어두운 테마에서 대비가 무너졌다(LIVE2 다크 대비).
              ? "border-[color-mix(in_srgb,var(--ds-primary)_35%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-primary)_8%,var(--ds-surface))] text-[var(--ds-ink-secondary)]"
              : "border-[color-mix(in_srgb,var(--ds-success)_35%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-success)_8%,var(--ds-surface))] text-[var(--ds-ink-secondary)]",
          )}
          role="note"
        >
          <div className="font-semibold">
            {hasMixedTradingActions ? "추가매수와 분할매도는 액션별로 분리 실행됩니다" : "모두 충족/하나 이상 충족은 보유 중 조건 묶음의 판정 방식입니다"}
          </div>
          <p className="mt-1">
            AND는 같은 동작의 조건이 모두 참일 때, OR는 같은 동작의 조건 중 하나라도 참일 때 실행합니다.
            예를 들어 20이평 상향돌파 조건을 추가매수로, 10이평 하향돌파 조건을 분할매도로 두면 런타임은 두 동작을 별도 조건 묶음으로 평가합니다.
          </p>
        </div>
      )}

      {/* Conditions List - Card based (루트 + 중첩 그룹) */}
      {groupUsesFundamental(conditionGroup) && (
        <p data-testid="fundamental-pit-banner" role="status" className="text-xs rounded-md border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_12%,var(--ds-surface))] text-[var(--ds-ink)] px-3 py-2 mb-3">
          <span className="font-semibold">{FUNDAMENTAL_PIT_BADGE}</span> — {FUNDAMENTAL_PIT_NOTICE}
        </p>
      )}
      {renderGroup(conditionGroup, [])}

      {/* Add Condition Section */}
      <div className="space-y-2">
        {/* Add Buttons Row */}
        <div className="flex items-center gap-2 flex-wrap">
          <button
            type="button"
            onClick={() => setTemplateTab(templateTab === "indicator" ? null : "indicator")}
            className={cn(
              "flex-1 flex items-center justify-center gap-1.5 py-2 text-xs font-medium border rounded-lg transition-all focus-ring",
              templateTab === "indicator"
                ? "border-primary bg-primary-bg text-[color-mix(in_srgb,var(--ds-primary)_70%,var(--ds-ink))]"
                : "border-slate-200 text-slate-500 hover:border-primary hover:text-primary"
            )}
            aria-expanded={templateTab === "indicator"}
            aria-label="빠른 추가 패널 토글"
          >
            <Sparkles className="w-3.5 h-3.5" />
            <span>빠른 추가</span>
          </button>
          <button
            type="button"
            onClick={() => setTemplateTab(templateTab === "index" ? null : "index")}
            className={cn(
              "flex-1 flex items-center justify-center gap-1.5 py-2 text-xs font-medium border rounded-lg transition-all focus-ring",
              templateTab === "index"
                ? "border-primary bg-primary-bg text-[color-mix(in_srgb,var(--ds-primary)_70%,var(--ds-ink))]"
                : "border-slate-200 text-slate-500 hover:border-primary hover:text-primary"
            )}
            aria-expanded={templateTab === "index"}
          >
            <Plus className="w-3.5 h-3.5" />
            <span>+ 지수·다른 봉 조건</span>
          </button>
          <button
            type="button"
            onClick={() => ops.add([], makeEmptyCondition())}
            className={cn(
              "flex-1 flex items-center justify-center gap-1.5 py-2 text-xs font-medium border rounded-lg transition-all focus-ring",
              "border-slate-200 text-slate-500 hover:border-blue-400 hover:text-blue-500"
            )}
            aria-label="빈 조건 직접 추가"
          >
            <Plus className="w-3.5 h-3.5" />
            <span>직접 추가</span>
          </button>
        </div>

        {/* Unified Templates Panel with tabs */}
        {templateTab !== null && (
          <div
            className="overflow-hidden rounded-lg border border-[var(--ds-hairline)] bg-[var(--ds-surface)]"
            data-testid="builder-condition-surface"
          >
            {/* Tab bar: 지표 조건 | 지수·타주기 병행 | 캔들스틱 패턴 */}
            <div className="flex border-b border-[var(--ds-hairline)] bg-[var(--ds-surface-sunken)]">
              <button
                type="button"
                onClick={() => setTemplateTab("indicator")}
                className={cn(
                  "flex-1 px-3 py-2 text-xs font-medium transition-colors",
                  templateTab === "indicator"
                    ? "border-b-2 border-primary bg-[var(--ds-surface)] text-primary"
                    : "text-slate-500 hover:text-slate-700"
                )}
              >
                지표 조건
              </button>
              <button
                type="button"
                onClick={() => setTemplateTab("index")}
                className={cn(
                  "flex-1 px-3 py-2 text-xs font-medium transition-colors",
                  templateTab === "index"
                    ? "border-b-2 border-primary bg-[var(--ds-surface)] text-primary"
                    : "text-slate-500 hover:text-slate-700"
                )}
              >
                지수·타주기 병행
              </button>
              <button
                type="button"
                onClick={() => setTemplateTab("candlestick")}
                className={cn(
                  "flex-1 px-3 py-2 text-xs font-medium transition-colors",
                  templateTab === "candlestick"
                    ? "border-b-2 border-rose-500 bg-[var(--ds-surface)] text-[var(--ds-ink)]"
                    : "text-slate-500 hover:text-slate-700"
                )}
              >
                캔들스틱 패턴
              </button>
            </div>

            {/* Indicator Templates Content */}
            {templateTab === "indicator" && (
              <div className="p-2 space-y-1.5 max-h-[280px] overflow-y-auto scrollbar-thin">
                {Object.entries(templatesByCategory).map(([cat, templates]) => (
                  <div key={cat}>
                    <div className="px-2 py-1 text-[10px] font-semibold text-slate-400 uppercase tracking-wider">
                      {TEMPLATE_CATEGORY_LABELS[cat] || cat}
                    </div>
                    {templates.map((template) => (
                      <button
                        key={template.id}
                        type="button"
                        onClick={() => handleApplyTemplate(template)}
                        className="w-full flex items-center gap-2 px-3 py-2 text-left rounded-md hover:bg-primary-bg transition-colors focus-ring"
                        aria-label={`${template.label} 템플릿 적용`}
                      >
                        <Plus className="w-3.5 h-3.5 text-primary flex-shrink-0" />
                        <div className="flex-1 min-w-0">
                          <div className="font-medium text-xs text-slate-900">{template.label}</div>
                          <div className="text-[10px] text-slate-500 truncate">{template.description}</div>
                        </div>
                      </button>
                    ))}
                  </div>
                ))}
              </div>
            )}

            {/* Index · Multi-timeframe Presets Content */}
            {templateTab === "index" && (
              <div className="p-2 space-y-2 max-h-[320px] overflow-y-auto scrollbar-thin">
                <input
                  type="search"
                  className="ds-input se-index-search"
                  aria-label="병행 지수 또는 봉 검색"
                  placeholder="지수·시장 검색 (예: KOSPI, KOSDAQ, S&P 500, NASDAQ, 일봉…)"
                  value={indexQuery}
                  onChange={(event) => setIndexQuery(event.target.value)}
                />
                <div className="flex flex-wrap gap-1.5" role="group" aria-label="병행 지수 분류">
                  {(["all", "kr", "us", "multi"] as const).map((category) => (
                    <button
                      key={category}
                      type="button"
                      className={`ds-btn ds-btn--secondary ds-btn--sm${indexCategory === category ? " is-active" : ""}`}
                      aria-pressed={indexCategory === category}
                      onClick={() => setIndexCategory(category)}
                    >
                      {INDEX_SERIES_CATEGORY_LABELS[category]}
                    </button>
                  ))}
                </div>
                <div className="space-y-1.5">
                  {filteredIndexPresets.length === 0 ? (
                    <p className="ds-caption">검색과 맞는 지수·봉 레시피가 없습니다. 아래 [직접 설정]에서 고를 수 있습니다.</p>
                  ) : filteredIndexPresets.map((preset) => (
                    <button
                      key={preset.id}
                      type="button"
                      onClick={() => handleApplyIndexPreset(preset)}
                      className="w-full flex items-center gap-2 px-3 py-2 text-left rounded-md hover:bg-primary-bg transition-colors focus-ring"
                      aria-label={`${preset.title} 병행 조건 추가`}
                    >
                      <Plus className="w-3.5 h-3.5 text-primary flex-shrink-0" />
                      <div className="flex-1 min-w-0">
                        <div className="font-medium text-xs text-slate-900">
                          <span className="se-index-preset-badge">{preset.badge}</span> {preset.title}
                        </div>
                        <div className="text-[10px] text-slate-500 truncate">{preset.description}</div>
                      </div>
                    </button>
                  ))}
                </div>
              </div>
            )}

            {/* Candlestick Templates Content */}
            {templateTab === "candlestick" && (
              <div className="p-2 space-y-1.5 max-h-[280px] overflow-y-auto scrollbar-thin">
                {Object.entries(candleTemplatesByCategory).map(([cat, templates]) => (
                  <div key={cat}>
                    <div className="px-2 py-1 text-[10px] font-semibold text-slate-400 uppercase tracking-wider">
                      {CANDLESTICK_TEMPLATE_CATEGORY_LABELS[cat as keyof typeof CANDLESTICK_TEMPLATE_CATEGORY_LABELS] || cat}
                    </div>
                    {templates.map((template) => (
                      <button
                        key={template.id}
                        type="button"
                        onClick={() => handleApplyCandlestickTemplate(template)}
                        className="w-full flex items-center gap-2 px-3 py-2 text-left rounded-md hover:bg-[color-mix(in_srgb,var(--ds-danger)_10%,var(--ds-surface))] transition-colors focus-ring"
                        aria-label={`${template.label} 캔들스틱 패턴 적용`}
                      >
                        <Plus className="w-3.5 h-3.5 text-rose-500 flex-shrink-0" />
                        <div className="flex-1 min-w-0">
                          <div className="font-medium text-xs text-slate-900 flex items-center gap-1.5">
                            {template.label}
                            <span className={cn(
                              "px-1 py-0.5 text-[10px] rounded",
                              template.signal === "bullish" && "bg-[color-mix(in_srgb,var(--ds-success)_16%,var(--ds-surface))] text-[var(--ds-ink-secondary)]",
                              template.signal === "bearish" && "bg-[color-mix(in_srgb,var(--ds-danger)_16%,var(--ds-surface))] text-[var(--ds-ink-secondary)]",
                              template.signal === "detected" && "bg-gray-100 text-gray-700"
                            )}>
                              {CANDLESTICK_SIGNAL_LABELS[template.signal]}
                            </span>
                          </div>
                          <div className="text-[10px] text-slate-500 truncate">{template.description}</div>
                        </div>
                      </button>
                    ))}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

      </div>
    </div>
  );
}

// ============================================================
// Card-based Condition Row
// ============================================================

interface ConditionCardProps {
  condition: BuilderCondition;
  indicators: BuilderIndicator[];
  index: number;
  isDragging: boolean;
  isDragOver: boolean;
  /** 한 번의 사용자 동작은 한 번의 갱신으로 보낸다(그룹 전체 갱신 경로의 낡은 값 덮어쓰기를 막는다). */
  onUpdate: (updates: Partial<BuilderCondition>) => void;
  /** 보유 중 동작(추가매수·분할매도) 선택은 trading 최상위 조건에서만 보인다. */
  showStageAction: boolean;
  nestedTradingNote: boolean;
  onRemove: () => void;
  onDragStart: () => void;
  onDragOver: (e: React.DragEvent) => void;
  onDragEnd: () => void;
  onMoveUp: () => void;
  onMoveDown: () => void;
  canMoveUp: boolean;
  canMoveDown: boolean;
  eventFieldsEnabled: boolean;
  runtimeParams: BuilderRuntimeParam[];
  signalTimeframe: string;
}

function NegateToggle({ negate, label, onChange }: { negate?: boolean; label: string; onChange: (negate: boolean) => void }) {
  return (
    <button
      type="button"
      aria-pressed={Boolean(negate)}
      onClick={() => onChange(!negate)}
      className={cn("ds-btn ds-btn--secondary", negate && "is-active")}
      aria-label={`NOT ${label}`}
      title="이 조건의 결과를 뒤집습니다(NOT)"
    >
      NOT
    </button>
  );
}

/** 봉 수 입력: 정수 또는 `$매개변수`. 비우면 undefined. */
function BarsInput({ value, min, label, onChange, placeholder }: {
  value: number | string | undefined;
  min: number;
  label: string;
  onChange: (value: number | string | undefined) => void;
  placeholder?: string;
}) {
  const problem = barsProblem(value, min);
  return (
    <span className="inline-flex flex-col">
      <input
        type="text"
        inputMode="numeric"
        value={value === undefined ? "" : String(value)}
        placeholder={placeholder}
        onChange={(e) => onChange(parseBarsInput(e.target.value))}
        className="w-24 rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs text-slate-700 focus-ring"
        aria-label={label}
        aria-invalid={problem ? true : undefined}
      />
      {problem ? <span role="alert" className="text-[11px] text-[var(--ds-danger)]">{problem}</span> : null}
    </span>
  );
}

function TemporalEditor({ condition, onUpdate }: { condition: BuilderCondition; onUpdate: (updates: Partial<BuilderCondition>) => void }) {
  const temporal = condition.temporal;
  return (
    <div className="mt-3 flex flex-wrap items-center gap-2 text-[11px] font-medium text-slate-500">
      <span>시간 조건</span>
      <select
        value={temporal?.kind ?? ""}
        onChange={(e) => {
          const kind = e.target.value as "within_bars" | "consecutive_bars" | "";
          onUpdate({ temporal: kind ? { kind, bars: temporal?.bars ?? 3 } : undefined });
        }}
        className="rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs text-slate-700 focus-ring"
        aria-label="시간 조건 종류"
      >
        <option value="">없음</option>
        <option value="within_bars">최근 N봉 이내 1회 이상</option>
        <option value="consecutive_bars">N봉 연속 충족</option>
      </select>
      {temporal ? (
        <BarsInput
          value={temporal.bars}
          min={1}
          label="시간 조건 봉 수"
          onChange={(bars) => onUpdate({ temporal: { kind: temporal.kind, bars: bars ?? 1 } })}
        />
      ) : null}
      {temporalPreviewText(temporal) ? (
        <span data-testid="temporal-preview" className="se-smart-chip se-smart-chip--info">
          {temporalPreviewText(temporal)}
        </span>
      ) : null}
    </div>
  );
}

function ConditionCard({
  condition,
  indicators,
  index,
  isDragging,
  isDragOver,
  onUpdate,
  showStageAction,
  nestedTradingNote,
  onRemove,
  onDragStart,
  onDragOver,
  onDragEnd,
  onMoveUp,
  onMoveDown,
  canMoveUp,
  canMoveDown,
  eventFieldsEnabled,
  runtimeParams,
  signalTimeframe,
}: ConditionCardProps) {
  const leftTypes = eventFieldsEnabled
    ? [...LEFT_OPERAND_TYPES, "event" as const]
    : LEFT_OPERAND_TYPES;
  const displayLeft = operandForDisplay(condition.left, indicators, runtimeParams, "strategy.entry.conditions[].indicator").operand;
  const textEventField =
    displayLeft.type === "event" &&
    (displayLeft.eventField === "side" || displayLeft.eventField === "order_id")
      ? displayLeft.eventField
      : undefined;
  const isBetween = condition.operator === "between";
  const isTrend = condition.operator === "rising" || condition.operator === "falling";
  const calendarLeft = condition.left.type === "calendar";
  const calendarRight = !isBetween && !isTrend && condition.right.type === "calendar";
  const calendarMode = calendarLeft || calendarRight;
  const scoped = normalizeCandleScope(condition.candleScope);
  const scopedTarget = refDisplay(scoped.seriesTarget, runtimeParams, "strategy.entry.conditions[].series_target");
  const scopedTimeframe = refDisplay(scoped.timeframe, runtimeParams, "strategy.entry.conditions[].series_timeframe");
  const isDefaultScope = scoped.seriesTarget === "self" && scoped.timeframe === "context" && scoped.reference === "last_closed";
  const slopePreview = slopeLivePreviewText(condition, indicators, runtimeParams);
  const showSlopeUnitGuard = shouldShowSlopeUnitMismatchGuard(condition);
  const updateLeft = (operand: ConditionOperand) => {
    onUpdate(buildLeftOperandUpdate(condition, operand));
  };
  const updateRight = (operand: ConditionOperand) => {
    onUpdate(buildRightOperandUpdate(condition, operand));
  };
  const intradayOnlyHint = !isMinuteTimeframe(signalTimeframe) &&
    [condition.left, condition.right].some((operand) => {
      if (operand.type !== "indicator" || !operand.indicatorAlias) return false;
      const found = indicators.find((indicator) => indicator.alias === operand.indicatorAlias);
      if (!found) return isIntradayOnlyIndicator(operand.indicatorAlias);
      const resolvedId = String(resolveParamForDisplay(found.indicatorId, runtimeParams, "strategy.indicators[].id"));
      return isIntradayOnlyIndicator(resolvedId);
    });
  return (
    <div
      draggable
      onDragStart={onDragStart}
      onDragOver={onDragOver}
      onDragEnd={onDragEnd}
      className={cn(
        "condition-card",
        isDragging && "dragging",
        isDragOver && "drag-over"
      )}
      aria-label={`조건 ${index + 1}`}
    >
      {/* Card Header */}
      <div className="flex items-center justify-between mb-3">
        <div className="flex items-center gap-2">
          <div
            className="cursor-grab active:cursor-grabbing text-slate-400 hover:text-slate-600"
            role="img" aria-label="드래그하여 순서 변경"
            aria-grabbed={isDragging}
          >
            <GripVertical className="w-4 h-4" />
          </div>
          <span className="text-xs font-medium text-slate-400">조건 {index + 1}</span>
          {!isDefaultScope && (
            <span className="se-cond-scope-badge">
              [{scopedTarget.label ?? seriesTargetLabel(scopedTarget.value)} · {scopedTimeframe.label ?? seriesTimeframeLabel(scopedTimeframe.value)}]
            </span>
          )}
        </div>
        <div className="flex items-center gap-1">
          <NegateToggle negate={condition.negate} label={`조건 ${index + 1} 부정(NOT)`} onChange={(negate) => onUpdate({ negate: negate ? true : undefined })} />
          <div className="ds-builder-mobile-order" aria-label={`조건 ${index + 1} 순서 변경`}>
            <button type="button" onClick={onMoveUp} disabled={!canMoveUp} className="focus-ring" aria-label={`조건 ${index + 1} 위로 이동`}>
              <ArrowUp className="w-4 h-4" />
            </button>
            <button type="button" onClick={onMoveDown} disabled={!canMoveDown} className="focus-ring" aria-label={`조건 ${index + 1} 아래로 이동`}>
              <ArrowDown className="w-4 h-4" />
            </button>
          </div>
          <button
            type="button"
            onClick={onRemove}
            className="p-1.5 text-slate-400 hover:text-red-500 hover:bg-[color-mix(in_srgb,var(--ds-danger)_10%,var(--ds-surface))] rounded-lg transition-colors focus-ring"
            aria-label={`조건 ${index + 1} 삭제`}
          >
            <Trash2 className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* 자기 자신과 비교 경고 */}
      {isSelfComparingCondition(condition) && (
        <div className="flex items-center gap-1.5 px-3 py-1.5 mb-2 text-xs text-[var(--ds-ink-secondary)] bg-[color-mix(in_srgb,var(--ds-danger)_10%,var(--ds-surface))] border border-[color-mix(in_srgb,var(--ds-danger)_45%,var(--ds-hairline))] rounded-lg">
          <AlertCircle className="w-3.5 h-3.5 flex-shrink-0 text-[var(--ds-danger)]" />
          <span>양쪽이 같은 지표입니다 — 조건이 절대 충족되지 않습니다. 오른쪽을 다른 지표로 변경하세요.</span>
        </div>
      )}

      {intradayOnlyHint ? (
        <p data-testid="intraday-only-indicator-hint" className="se-smart-chip se-smart-chip--warn">
          일봉에서는 작동하지 않아요 · 분봉으로 바꾸면 활성화됩니다
        </p>
      ) : null}

      {/* 3-column layout: Left | Operator | Right */}
      <div className="se-cond-operands-grid">
        {/* Left Operand */}
        <OperandEditor
          operand={condition.left}
          indicators={indicators}
          allowedTypes={leftTypes}
          location="strategy.entry.conditions[].indicator"
          avoidAlias={condition.right.type === "indicator" ? condition.right.indicatorAlias : undefined}
          onChange={updateLeft}
          label="왼쪽"
          runtimeParams={runtimeParams}
          weekdayMode={calendarRight}
        />

        {/* Operator */}
        <div className="se-cond-operator-cell">
          <select
            value={condition.operator}
            onChange={(e) => onUpdate({ operator: e.target.value as ConditionOperator })}
            className="px-3 py-2 text-sm font-semibold bg-[color-mix(in_srgb,var(--ds-primary)_12%,var(--ds-surface))] text-[var(--ds-ink)] border border-[color-mix(in_srgb,var(--ds-primary)_40%,var(--ds-hairline))] rounded-lg cursor-pointer focus-ring"
            aria-label="비교 연산자"
          >
            {calendarMode ? (
              <>
                {!CALENDAR_OPERATORS.includes(condition.operator) && (
                  <option value={condition.operator}>
                    {OPERATOR_SENTENCE_LABELS[condition.operator]}
                  </option>
                )}
                {CALENDAR_OPERATORS.map((op) => (
                  <option key={op} value={op}>
                    {CALENDAR_OPERATOR_LABELS[op] ?? OPERATOR_SENTENCE_LABELS[op]}
                  </option>
                ))}
              </>
            ) : getVisibleOperators(condition.operator).map((op) => (
              <option key={op.value} value={op.value}>
                {op.label}
              </option>
            ))}
          </select>
          <p className="se-cond-operator-help">
            {OPERATOR_HELP_TEXT[condition.operator]}
          </p>
        </div>

        {/* Right side: 구간(between) / 연속 봉 수(rising·falling) / 일반 우변 */}
        {isBetween ? (
          <div className="space-y-2 min-w-0">
            <OperandEditor
              operand={condition.low ?? { type: "value", value: 0 }}
              indicators={indicators}
              allowedTypes={RIGHT_OPERAND_TYPES}
              location="strategy.entry.conditions[].compare_low"
              onChange={(low) => onUpdate({ low })}
              label="하한"
              runtimeParams={runtimeParams}
              weekdayMode={calendarLeft}
            />
            <OperandEditor
              operand={condition.high ?? { type: "value", value: 100 }}
              indicators={indicators}
              allowedTypes={RIGHT_OPERAND_TYPES}
              location="strategy.entry.conditions[].compare_high"
              onChange={(high) => onUpdate({ high })}
              label="상한"
              runtimeParams={runtimeParams}
              weekdayMode={calendarLeft}
            />
          </div>
        ) : isTrend ? (
          <label className="flex flex-col gap-1 text-[11px] font-semibold text-slate-500">
            연속 봉 수
            <BarsInput
              value={condition.lookbackBars}
              min={2}
              label="연속 봉 수"
              placeholder="3"
              onChange={(lookbackBars) => onUpdate({ lookbackBars })}
            />
          </label>
        ) : (
          <OperandEditor
            operand={condition.right}
            indicators={indicators}
            allowedTypes={RIGHT_OPERAND_TYPES}
            location={`strategy.entry.conditions[].${condition.rhsKey ?? "compare_to"}`}
            avoidAlias={condition.left.type === "indicator" ? condition.left.indicatorAlias : undefined}
            onChange={updateRight}
            label="오른쪽"
            runtimeParams={runtimeParams}
            textEventField={textEventField}
            weekdayMode={calendarLeft}
          />
        )}
      </div>

      {!isBetween && !isTrend ? (
        <CompareOperationEditor
          operation={condition.compareOperation}
          scalar={condition.compareScalar}
          rightLabel={conditionOperandLabel(condition.right, indicators, runtimeParams)}
          onChange={onUpdate}
        />
      ) : null}

      {!isTrend ? (
        <details open={condition.slopeBars !== undefined} className="mt-3 text-[11px] font-medium text-slate-500">
          <summary className="cursor-pointer">고급 옵션</summary>
          <div className="mt-2 flex flex-wrap items-center gap-2">
            <span>기울기 기간(봉)</span>
            <BarsInput
              value={condition.slopeBars}
              min={2}
              label="기울기 기간(봉)"
              placeholder="예: 5"
              onChange={(slopeBars) => onUpdate({ slopeBars })}
            />
            <span>봉당 변화량</span>
          </div>
          {slopePreview ? (
            <div className="mt-2 flex flex-wrap items-center gap-2">
              <span data-testid="slope-live-preview" className="se-smart-chip se-smart-chip--info">
                {slopePreview}
              </span>
              {showSlopeUnitGuard ? (
                <span data-testid="slope-unit-mismatch-guard" className="se-smart-chip se-smart-chip--warn">
                  <span>{SLOPE_UNIT_MISMATCH_TEXT}</span>
                  <button
                    type="button"
                    className="se-smart-chip-btn"
                    onClick={() => onUpdate({ right: { type: "value", value: 0 } })}
                  >
                    {SLOPE_UNIT_MISMATCH_FIX_LABEL}
                  </button>
                </span>
              ) : null}
            </div>
          ) : null}
        </details>
      ) : null}

      <TemporalEditor condition={condition} onUpdate={onUpdate} />

      <ConditionScopeEditor
        scope={condition.candleScope}
        onChange={(candleScope) => onUpdate({ candleScope })}
        runtimeParams={runtimeParams}
      />

      {showStageAction ? (
        <TradingStageActionEditor
          action={condition.stageAction}
          runtimeParams={runtimeParams}
          onChange={(stageAction) => onUpdate({ stageAction })}
        />
      ) : nestedTradingNote ? (
        <p className="mt-3 text-[11px] text-slate-500" role="note">
          보유 중 동작(추가매수·분할매도)은 최상위 조건에서만 설정할 수 있습니다
        </p>
      ) : null}
    </div>
  );
}

export const COMPARE_OPERATION_OPTIONS: { value: "mul" | "div" | "add" | "sub"; label: string; defaultScalar: number }[] = [
  { value: "mul", label: "× 곱하기", defaultScalar: 1 },
  { value: "div", label: "÷ 나누기", defaultScalar: 1 },
  { value: "add", label: "+ 더하기", defaultScalar: 0 },
  { value: "sub", label: "- 빼기", defaultScalar: 0 },
];

/** 오른쪽 값에 숫자 하나를 곱·나눔·더함·뺀 값과 비교한다(compare_operation/compare_scalar). */
function CompareOperationEditor({
  operation,
  scalar,
  rightLabel,
  onChange,
}: {
  operation?: "mul" | "div" | "add" | "sub";
  scalar?: number;
  rightLabel: string;
  onChange: (compare: Pick<BuilderCondition, "compareOperation" | "compareScalar">) => void;
}) {
  const problem = compareOperationProblem(operation, scalar);
  const preview = compareOperationPreviewText(rightLabel, operation, scalar);
  return (
    <div className="mt-3 flex flex-wrap items-center gap-2 text-[11px] font-medium text-slate-500">
      <span>오른쪽 값 보정</span>
      <select
        value={operation ?? ""}
        onChange={(e) => {
          const next = COMPARE_OPERATION_OPTIONS.find((option) => option.value === e.target.value);
          onChange(next
            ? { compareOperation: next.value, compareScalar: scalar ?? next.defaultScalar }
            : { compareOperation: undefined, compareScalar: undefined });
        }}
        className="rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs text-slate-700 focus-ring"
        aria-label="오른쪽 값 보정 방식"
      >
        <option value="">없음</option>
        {COMPARE_OPERATION_OPTIONS.map((option) => (
          <option key={option.value} value={option.value}>{option.label}</option>
        ))}
      </select>
      {operation ? (
        <input
          type="number"
          step="any"
          value={scalar === undefined || !Number.isFinite(scalar) ? "" : scalar}
          onChange={(e) => onChange({ compareOperation: operation, compareScalar: e.target.value === "" ? undefined : Number(e.target.value) })}
          className="w-24 rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs text-slate-700 focus-ring"
          aria-label="오른쪽 값 보정 숫자"
          aria-invalid={problem ? true : undefined}
        />
      ) : null}
      {preview ? (
        <span data-testid="compare-op-preview" className="se-smart-chip se-smart-chip--info">
          {preview}
        </span>
      ) : null}
      {problem ? <span role="alert" className="text-[var(--ds-danger)]">{problem}</span> : null}
    </div>
  );
}

function normalizeCandleScope(scope?: BuilderCandleScope): BuilderCandleScope {
  return {
    ...DEFAULT_CANDLE_SCOPE,
    ...scope,
    offsetBars: scope?.offsetBars ?? DEFAULT_CANDLE_SCOPE.offsetBars,
  };
}

function normalizeStageAction(action?: BuilderStageAction): BuilderStageAction {
  return {
    ...DEFAULT_STAGE_ACTION,
    ...action,
    value: action?.value ?? DEFAULT_STAGE_ACTION.value,
  };
}

interface ConditionScopeEditorProps {
  scope?: BuilderCandleScope;
  onChange: (scope: BuilderCandleScope) => void;
  runtimeParams?: BuilderRuntimeParam[];
}

function ConditionScopeEditor({ scope, onChange, runtimeParams = [] }: ConditionScopeEditorProps) {
  const current = normalizeCandleScope(scope);
  // F7: 대상·봉 종류·사용할 봉·이전 봉 수가 참조면 그 전략 기본값으로 보이고, 못 풀면 사실대로 보인다.
  const target = refDisplay(current.seriesTarget, runtimeParams, "strategy.entry.conditions[].series_target");
  const timeframe = refDisplay(current.timeframe, runtimeParams, "strategy.entry.conditions[].series_timeframe");
  const reference = refDisplay(current.reference, runtimeParams, "strategy.entry.conditions[].candle_reference");
  // 직접 값이 목록 밖이면 보정된 값이 아니라 원문을 선택 칸에 보인다.
  const referenceValue = !reference.result.ref && typeof current.reference === "string" && !CANDLE_REFERENCE_OPTIONS.some((option) => option.value === current.reference)
    ? current.reference : reference.value;
  // F8: 이전 봉 수는 참조를 1 로 덮지 않는다(못 풀거나 숫자가 아니면 빈칸에 사실 문구).
  const offsetInput = numericInputDisplay(current.offsetBars, 1, runtimeParams, "strategy.entry.conditions[].candle_offset_bars");
  const offset = resolveParamRef("strategy.entry.conditions[].candle_offset_bars", current.offsetBars, runtimeParams);
  // F8: 참조가 선택지 밖 값이면(못 풀었거나 목록에 없음) 그 사실을 선택지로 보인다.
  const refOption = (raw: string | undefined, known: readonly { value: string }[], shownValue: string, key: string) => {
    const note = refOptionLabel(raw, runtimeParams, known.map((option) => option.value), `strategy.entry.conditions[].${key}`);
    return note ? <option value={shownValue}>{note}</option> : null;
  };
  const update = (updates: Partial<BuilderCandleScope>) => {
    onChange(normalizeCandleScope({ ...current, ...updates }));
  };
  // 기본값(현재 종목 · 실행 봉 · 최근 완성봉) 그대로면 접어 둔다 — 조건이
  // 서너 개만 돼도 3-셀렉트가 매번 펼쳐져 있으면 스크롤이 조건 목록을
  // 삼킨다. 기본값이 아니면(사용자가 손댄 조건) 펼쳐서 설정이 숨지 않게 한다.
  // 네이티브 <details> 라 상태 훅이 늘지 않는다(AGENTS 규칙 14).
  const isDefaultScope =
    current.seriesTarget === "self" &&
    current.timeframe === "context" &&
    current.reference === "last_closed";

  return (
    <details
      open={!isDefaultScope}
      className="mt-3 rounded-2xl border border-slate-200 bg-slate-50/70 p-3"
    >
      <summary className="flex cursor-pointer list-none flex-wrap items-center justify-between gap-2 [&::-webkit-details-marker]:hidden">
        <div>
          <div className="flex items-center gap-2 flex-wrap">
            <span className="text-xs font-semibold text-slate-700">비교 대상·봉 기준</span>
            <span className="se-cond-scope-badge">지수·타주기 병행</span>
          </div>
          <p className="mt-0.5 text-[11px] leading-5 text-slate-500">
            기본값(현재 종목 · 전략 실행 봉). KOSPI 등 지수나 다른 봉 주기를 함께 볼 때만 펼쳐서 바꾸세요.
          </p>
        </div>
        <span
          className={`rounded-full px-2 py-1 text-[10px] font-medium ring-1 ${
            isDefaultScope
              ? "bg-white text-slate-500 ring-slate-200"
              : "bg-[color-mix(in_srgb,var(--ds-sticker-sky)_18%,var(--ds-surface))] text-[var(--ds-ink-secondary)] ring-[color-mix(in_srgb,var(--ds-sticker-sky)_45%,var(--ds-hairline))]"
          }`}
        >
          {target.label ?? refOptionLabel(current.seriesTarget, runtimeParams, SERIES_TARGET_OPTIONS.map(o => o.value), "strategy.entry.conditions[].series_target") ?? seriesTargetLabel(target.value)} · {timeframe.label ?? seriesTimeframeLabel(timeframe.value)} · {reference.label ?? (offset.label ?? candleReferenceLabel(reference.value, String(offset.value)))}
        </span>
      </summary>

      {!isDefaultScope && (
        <p className="se-cond-scope-notice">
          ✓ 이 조건의 왼쪽·오른쪽 값(가격과 선택한 이평선·RSI 등 지표 모두)은 [{target.label ?? seriesTargetLabel(target.value)} · {timeframe.label ?? seriesTimeframeLabel(timeframe.value)}] 시세로 계산됩니다.
        </p>
      )}

      <div className="mt-2 grid gap-2 sm:grid-cols-3">
        <label className="text-[11px] font-medium text-slate-500">
          대상
          <select
            value={target.value}
            onChange={(e) => update({ seriesTarget: e.target.value })}
            className="mt-1 w-full min-w-0 max-w-full rounded-lg border border-slate-200 bg-white px-2 py-2 text-xs text-slate-700 focus-ring"
            aria-label="조건 대상 시장 또는 종목"
          >
            {refOption(current.seriesTarget, SERIES_TARGET_OPTIONS, target.value, "series_target")}
            <optgroup label="기본 (실행 종목)">
              {SERIES_TARGET_OPTIONS.filter((option) => option.value === "self").map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </optgroup>
            <optgroup label="국내 지수 (병행 필터)">
              {SERIES_TARGET_OPTIONS.filter((option) => ["kospi", "kosdaq", "kospi200"].includes(option.value)).map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </optgroup>
            <optgroup label="미국 지수 (병행 필터)">
              {SERIES_TARGET_OPTIONS.filter((option) => ["spx", "dji", "comp", "ndx"].includes(option.value)).map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </optgroup>
          </select>
        </label>

        <label className="text-[11px] font-medium text-slate-500">
          봉 종류
          <select
            value={timeframe.value}
            onChange={(e) => update({ timeframe: e.target.value as BuilderCandleTimeframe })}
            className="mt-1 w-full min-w-0 max-w-full rounded-lg border border-slate-200 bg-white px-2 py-2 text-xs text-slate-700 focus-ring"
            aria-label="조건 봉 종류"
          >
            {refOption(current.timeframe, SERIES_TIMEFRAME_OPTIONS, timeframe.value, "series_timeframe")}
            {SERIES_TIMEFRAME_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </label>

        <label className="text-[11px] font-medium text-slate-500">
          사용할 봉
          <select
            value={referenceValue}
            onChange={(e) => update({ reference: e.target.value as BuilderCandleReference })}
            className="mt-1 w-full min-w-0 max-w-full rounded-lg border border-slate-200 bg-white px-2 py-2 text-xs text-slate-700 focus-ring"
            aria-label="조건에서 사용할 캔들 시점"
          >
            {refOption(current.reference, CANDLE_REFERENCE_OPTIONS, referenceValue, "candle_reference")}
            {CANDLE_REFERENCE_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </label>
      </div>

      {reference.value === "forming" &&
      shouldShowFormingRepaintHint(reference.value, target.value, timeframe.value) ? (
        <p data-testid="forming-repaint-hint" className="se-smart-chip se-smart-chip--warn mt-2">
          진행 중인 봉은 마감 전까지 값이 바뀌어 신호가 흔들릴 수 있어요
        </p>
      ) : null}

      {reference.value === "forming" &&
      (target.value !== "self" || timeframe.value !== "context") ? (
        <p className="mt-2 rounded border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_10%,var(--ds-surface))] px-2 py-1.5 text-[11px] text-[var(--ds-ink-secondary)]">
          다른 종목/주기 계열에서 &lsquo;현재 그려지고 있는 봉&rsquo;은 <strong>실행 전용</strong>입니다 —
          저장된 봉은 마감본뿐이라 백테스트가 이 조건을 거부합니다. 백테스트로 검증하려면
          &lsquo;가장 최근 완성된 봉&rsquo;을 쓰세요.
        </p>
      ) : null}

      {reference.value === "closed_offset" ? (
        <label className="mt-2 block text-[11px] font-medium text-slate-500">
          {closedOffsetAxisLabel(
            target.label ?? seriesTargetLabel(target.value),
            timeframe.label ?? seriesTimeframeLabel(timeframe.value),
            target.value === "self" && timeframe.value === "context",
          )}
          <input
            type="number"
            min={1}
            value={offsetInput.value}
            placeholder={offsetInput.placeholder}
            onChange={(e) => update({ offsetBars: Math.max(1, Number(e.target.value) || 1) })}
            className="mt-1 w-full max-w-[180px] rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs text-slate-700 focus-ring"
            aria-label="최근 완성봉 기준 이전 봉 수"
          />
        </label>
      ) : null}
    </details>
  );
}

interface TradingStageActionEditorProps {
  runtimeParams?: BuilderRuntimeParam[];
  action?: BuilderStageAction;
  onChange: (action: BuilderStageAction) => void;
}

function TradingStageActionEditor({ action, onChange, runtimeParams = [] }: TradingStageActionEditorProps) {
  const current = normalizeStageAction(action);
  const update = (updates: Partial<BuilderStageAction>) => {
    onChange(normalizeStageAction({ ...current, ...updates }));
  };
  const sizing = numericInputDisplay(current.value, undefined, runtimeParams, "strategy.trading.conditions[].sizing_value");
  const needsValue = current.type !== "none" && current.sizingBasis !== "strategy_default";

  return (
    <div className="mt-3 rounded-2xl border border-[color-mix(in_srgb,var(--ds-success)_35%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-success)_8%,var(--ds-surface))] p-3">
      <div className="mb-2">
        <div className="text-xs font-semibold text-[var(--ds-ink)]">보유 중 조건 실행</div>
        <p className="mt-0.5 text-[11px] leading-5 text-[var(--ds-ink-secondary)]">
          진입 후 청산 전까지 이 조건이 충족될 때 추가매수 또는 분할매도를 실행합니다.
        </p>
      </div>

      <div className="grid gap-2 sm:grid-cols-3">
        <label className="text-[11px] font-medium text-[var(--ds-ink-secondary)]">
          동작
          <select
            value={current.type}
            onChange={(e) => update({ type: e.target.value as BuilderStageActionType })}
            className="mt-1 w-full rounded-lg border border-[color-mix(in_srgb,var(--ds-success)_35%,var(--ds-hairline))] bg-white px-2 py-2 text-xs text-slate-700 focus-ring"
            aria-label="트레이딩 스테이지 동작"
          >
            {Object.entries(STAGE_ACTION_LABELS).map(([value, label]) => (
              <option key={value} value={value}>
                {label}
              </option>
            ))}
          </select>
        </label>

        <label className="text-[11px] font-medium text-[var(--ds-ink-secondary)]">
          수량 기준
          <select
            value={current.sizingBasis}
            disabled={current.type === "none"}
            onChange={(e) => update({ sizingBasis: e.target.value as BuilderStageSizingBasis })}
            className="mt-1 w-full rounded-lg border border-[color-mix(in_srgb,var(--ds-success)_35%,var(--ds-hairline))] bg-white px-2 py-2 text-xs text-slate-700 focus-ring disabled:opacity-50"
            aria-label="트레이딩 스테이지 수량 기준"
          >
            {Object.entries(STAGE_SIZING_LABELS).map(([value, label]) => (
              <option key={value} value={value}>
                {label}
              </option>
            ))}
          </select>
        </label>

        <label className="text-[11px] font-medium text-[var(--ds-ink-secondary)]">
          값
          <input
            type="number"
            min={0}
            step="any"
            disabled={!needsValue}
            value={needsValue ? sizing.value : ""}
            placeholder={sizing.placeholder ?? (current.sizingBasis === "strategy_default" ? "워치봇 설정" : "0")}
            onChange={(e) => update({ value: Number(e.target.value) || 0 })}
            className="mt-1 w-full rounded-lg border border-[color-mix(in_srgb,var(--ds-success)_35%,var(--ds-hairline))] bg-white px-3 py-2 text-xs text-slate-700 focus-ring disabled:opacity-50"
            aria-label="트레이딩 스테이지 수량 값"
          />
        </label>
      </div>
    </div>
  );
}

// ============================================================
// Operand Select (reused for left/right)
// ============================================================

interface OperandEditorProps {
  operand: ConditionOperand;
  indicators: BuilderIndicator[];
  allowedTypes: ConditionOperandType[];
  avoidAlias?: string;
  onChange: (operand: ConditionOperand) => void;
  label: string;
  location: string;
  textEventField?: "side" | "order_id";
  runtimeParams?: BuilderRuntimeParam[];
  /** 반대편이 달력(요일)이면 숫자 대신 요일 이름으로 고르게 한다. */
  weekdayMode?: boolean;
}

function OperandEditor({
  operand,
  indicators,
  allowedTypes,
  avoidAlias,
  onChange,
  label,
  textEventField,
  location,
  runtimeParams = [],
  weekdayMode = false,
}: OperandEditorProps) {
  const canSelectIndicator = indicators.length > 0;
  const [numericDraft, setNumericDraft] = useState<string | null>(null);
  const rawShown = operandForDisplay(operand, indicators, runtimeParams, location, textEventField);
  const calendarFallback: ConditionOperand | null = operand.type === "calendar" &&
    (rawShown.operand.type !== "calendar" || rawShown.result.status !== "resolved")
    ? { type: "calendar", calendarField: operand.calendarField ?? "weekday" }
    : null;
  const shown = calendarFallback
    ? { ...rawShown, operand: calendarFallback, result: { ...rawShown.result, status: "resolved" as const, label: undefined } }
    : rawShown;
  const displayOperand = shown.operand;
  const effectiveType = displayOperand.type;
  const types = allowedTypes.includes(effectiveType) ? allowedTypes : [...allowedTypes, effectiveType];
  const valueNumber = numericInputDisplay(displayOperand.value, undefined, runtimeParams, location);
  // A failed resolution has no concrete operand to select. Keep the original binding
  // until an explicit edit, including when no indicator exists.
  const metadata = resolveParamRef(location.replace(/[^.]+$/, location.endsWith(".indicator") ? "output" : "compare_output"), operand.indicatorOutput, runtimeParams);
  const operandNote = shown.result.label ?? (displayOperand.type !== "indicator" ? metadata.label : undefined);
  const selectedWeekday = isWeekdayNumber(displayOperand.value) ? displayOperand.value : 1;
  const paramBindingMode =
    runtimeParams.length > 0 &&
    !weekdayMode &&
    textEventField !== "side" &&
    textEventField !== "order_id";
  const linkedParamRef =
    typeof operand.value === "string" && operand.value.startsWith("$") ? operand.value : null;
  const isLinkedParam = paramBindingMode && linkedParamRef !== null;
  const linkedParamOptionValue = linkedParamRef
    ? (() => {
        const name = linkedParamRef.startsWith("$params.")
          ? linkedParamRef.slice("$params.".length)
          : linkedParamRef.slice(1);
        return runtimeParams.some((param) => param.name === name) ? `$${name}` : linkedParamRef;
      })()
    : "";
  const resolvedLinkedNumber =
    typeof displayOperand.value === "number" && Number.isFinite(displayOperand.value)
      ? displayOperand.value
      : typeof operand.value === "number" && Number.isFinite(operand.value)
        ? operand.value
        : 0;
  const paramRefToggle = (
    <button
      type="button"
      data-testid="operand-param-ref-toggle"
      aria-label={`${label} 매개변수 연결`}
      aria-pressed={isLinkedParam}
      className={cn("ds-btn ds-btn--secondary ds-btn--sm", isLinkedParam && "is-active")}
      onClick={() => {
        if (!paramBindingMode) return;
        if (isLinkedParam) {
          onChange({ type: "value", value: resolvedLinkedNumber });
        } else {
          onChange({ type: "value", value: `$${runtimeParams[0].name}` });
        }
      }}
    >
      $
    </button>
  );
  const withParamToggle = (input: React.ReactNode) =>
    paramBindingMode ? (
      <div className="flex items-center gap-1 min-w-0">
        {input}
        {paramRefToggle}
      </div>
    ) : (
      input
    );

  const handleTypeChange = (type: ConditionOperandType) => {
    onChange(createDefaultOperand(type, indicators, avoidAlias));
  };

  return (
    <div className="space-y-1 min-w-0">
      <div className="flex items-center gap-2 min-w-0">
        <span className="min-w-[36px] text-[11px] font-semibold text-slate-500">
          {label}
        </span>
        <select
          value={effectiveType}
          onChange={(event) => handleTypeChange(event.target.value as ConditionOperandType)}
          className="min-w-0 flex-1 max-w-full rounded-lg border border-slate-200 bg-slate-50 px-2 py-1.5 text-xs text-slate-600 focus-ring"
          aria-label={`${label} 값 종류`}
        >
          {types.map((type) => (
            <option key={type} value={type} disabled={type === "indicator" && !canSelectIndicator}>
              {OPERAND_TYPE_LABELS[type]}
            </option>
          ))}
        </select>
      </div>

      {operandNote ? (
        <div className="space-y-1 min-w-0">
          <input
            type="text"
            value={typeof operand.value === "string" ? operand.value : ""}
            placeholder={operandNote}
            aria-label={`${label} 값`}
            className="w-full min-w-0 max-w-full rounded-lg border border-[color-mix(in_srgb,var(--ds-danger)_45%,var(--ds-hairline))] px-3 py-2 text-sm"
            onChange={event => onChange({ type: "value", value: event.target.value })}
          />
          <p className="text-[11px] text-[var(--ds-ink-secondary)]">{operandNote}</p>
        </div>
      ) : displayOperand.type === "value" ? (
        isLinkedParam ? (
          <div className="flex items-center gap-1 min-w-0">
            <select
              data-testid="operand-param-ref-select"
              aria-label={`${label} 런타임 매개변수`}
              value={linkedParamOptionValue}
              onChange={(event) => onChange({ type: "value", value: event.target.value })}
              className="min-w-0 flex-1 rounded-lg border border-[color-mix(in_srgb,var(--ds-success)_40%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-success)_12%,var(--ds-surface))] px-2 py-2 text-xs font-medium text-[var(--ds-ink)] focus-ring"
            >
              {runtimeParams.map((param) => (
                <option key={param.id ?? param.name} value={`$${param.name}`}>{`$${param.name}`}</option>
              ))}
              {runtimeParams.every((param) => `$${param.name}` !== linkedParamOptionValue) ? (
                <option value={linkedParamOptionValue}>{linkedParamRef}</option>
              ) : null}
            </select>
            {paramRefToggle}
          </div>
        ) : weekdayMode && !shown.result.ref ? (
          <select
            value={selectedWeekday}
            onChange={(event) => onChange({ type: "value", value: Number(event.target.value) })}
            className="w-full min-w-0 max-w-full rounded-lg border border-[color-mix(in_srgb,var(--ds-success)_40%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-success)_12%,var(--ds-surface))] px-3 py-2 text-center text-sm font-medium text-[var(--ds-ink)] focus-ring"
            aria-label={`${label} 요일`}
          >
            {Object.entries(WEEKDAY_FULL_LABELS).map(([n, name]) => (
              <option key={n} value={n}>{name} ({n})</option>
            ))}
          </select>
        ) : textEventField === "side" ? (
          <select
            value={String(displayOperand.value)}
            onChange={(event) => onChange({ type: "value", value: event.target.value })}
            className="w-full min-w-0 max-w-full rounded-lg border border-[color-mix(in_srgb,var(--ds-success)_40%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-success)_12%,var(--ds-surface))] px-3 py-2 text-center text-sm font-medium text-[var(--ds-ink)] focus-ring"
            aria-label={`${label} 체결 방향`}
          >
            {(() => {
              const note = refOptionLabel(operand.value as ParamValue | undefined, runtimeParams, ["BUY", "SELL"], location, { textEventField });
              return note ? <option value={String(displayOperand.value)}>{note}</option> : null;
            })()}
            <option value="BUY">BUY · 매수</option>
            <option value="SELL">SELL · 매도</option>
          </select>
        ) : textEventField !== "order_id" &&
          (typeof displayOperand.value === "boolean" || typeof displayOperand.value === "string") ? (
          // F8: 숫자가 아닌 값(문자·불리언, 또는 그런 값으로 풀린 참조)은 0 으로 바꾸지 않고 그대로 보인다.
          withParamToggle(
            <input
              type="text"
              value={String(displayOperand.value)}
              onChange={(event) => onChange({ type: "value", value: event.target.value })}
              className="w-full min-w-0 max-w-full rounded-lg border border-[color-mix(in_srgb,var(--ds-success)_40%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-success)_12%,var(--ds-surface))] px-3 py-2 text-center text-sm font-medium text-[var(--ds-ink)] focus-ring"
              aria-label={`${label} 값`}
            />,
          )
        ) : (
          withParamToggle(
            <input
              type="text"
              inputMode={textEventField === "order_id" ? "text" : "decimal"}
              // F6~F8: 참조는 그 전략 기본값으로 보이고, 못 풀면 0 대신 「참조: $이름(해석 불가)」를 칸에 적는다.
              value={textEventField === "order_id" ? String(displayOperand.value ?? "") : (numericDraft ?? String(valueNumber.value))}
              placeholder={textEventField === "order_id" ? undefined : valueNumber.placeholder}
              onChange={(event) => {
                const raw = event.target.value;
                if (textEventField === "order_id") {
                  onChange({ type: "value", value: raw });
                  return;
                }
                if (raw === "" || raw === "-" || raw === "." || raw === "-." || /^-?\d+\.$/.test(raw)) {
                  setNumericDraft(raw);
                  return;
                }
                const parsed = Number(raw);
                if (Number.isFinite(parsed)) {
                  setNumericDraft(null);
                  onChange({ type: "value", value: parsed });
                } else {
                  setNumericDraft(raw);
                }
              }}
              onBlur={() => {
                if (textEventField === "order_id" || numericDraft === null) return;
                const parsed = Number(numericDraft);
                if (numericDraft.trim() !== "" && Number.isFinite(parsed)) {
                  onChange({ type: "value", value: parsed });
                }
                setNumericDraft(null);
              }}
              className="w-full min-w-0 max-w-full rounded-lg border border-[color-mix(in_srgb,var(--ds-success)_40%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-success)_12%,var(--ds-surface))] px-3 py-2 text-center text-sm font-medium text-[var(--ds-ink)] focus-ring"
              aria-label={`${label} ${textEventField === "order_id" ? "주문번호" : "숫자 값"}`}
            />,
          )
        )
      ) : (
        <OperandSelect
          operand={displayOperand}
          indicators={indicators}
          onChange={(next) => onChange(shown.result.ref && next.type === "indicator" &&
            displayOperand.type === "indicator" && next.indicatorAlias === displayOperand.indicatorAlias
              ? { ...operand, indicatorOutput: next.indicatorOutput } : next)}
          label={label}
          runtimeParams={runtimeParams}
          location={location}
        />
      )}
    </div>
  );
}

interface OperandSelectProps {
  location: string;
  operand: ConditionOperand;
  indicators: BuilderIndicator[];
  onChange: (operand: ConditionOperand) => void;
  label: string;
  runtimeParams?: BuilderRuntimeParam[];
}

function OperandSelect({ operand, indicators, onChange, label, location, runtimeParams = [] }: OperandSelectProps) {
  // F7: 지표 별칭이 참조(`$이름`)면 표시용으로 풀고, 못 풀면 「참조: …(해석 불가)」로 보인다.
  const aliasShown = resolveParamRef("strategy.entry.conditions[].indicator", operand.indicatorAlias, runtimeParams, { indicatorAliases: indicators });
  const shownAlias = String(aliasShown.value ?? "");
  const aliasNote = operand.type === "indicator" ? aliasShown.label : null;
  const selectedIndicator = indicators.find(i => i.alias === shownAlias);
  const resolvedSelectedIndicatorId = selectedIndicator
    ? String(resolveParamForDisplay(selectedIndicator.indicatorId, runtimeParams, "strategy.indicators[].id"))
    : "";
  const indicatorDef = resolvedSelectedIndicatorId ? getIndicatorById(resolvedSelectedIndicatorId) : null;
  const output = resolveParamRef(location.replace(/[^.]+$/, location.endsWith(".indicator") ? "output" : "compare_output"), operand.indicatorOutput ?? "value", runtimeParams, { outputs: indicatorDef?.outputs.map(o => o.id) });
  const outputNote = output.label ?? (indicatorDef && !indicatorDef.outputs.some(o => o.id === (operand.indicatorOutput ?? "value")) ? `${operand.indicatorOutput ?? "value"}(목록에 없음)` : null);
  const hasMultiOutput = indicatorDef && (indicatorDef.outputs.length > 1 || outputNote);
  const indicatorNameCounts = useMemo(() => buildIndicatorNameCounts(indicators), [indicators]);

  if (operand.type === "price") {
    return (
      <select
        value={operand.priceField || "close"}
        onChange={(e) => onChange({
          type: "price",
          priceField: e.target.value as "close" | "open" | "high" | "low",
        })}
        className="w-full min-w-0 max-w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white focus-ring"
        aria-label={`${label} 가격 필드`}
      >
        {[...PRICE_FIELDS, { id: "price", name: "현재가" }, { id: "volume", name: "거래량" }].map((p) => (
          <option key={p.id} value={p.id}>{p.name}</option>
        ))}
      </select>
    );
  }

  if (operand.type === "fundamental") {
    return (
      <div className="space-y-1.5">
      <select
        value={operand.fundamentalField || "per"}
        onChange={(e) =>
          onChange({
            type: "fundamental",
            fundamentalField: e.target.value as ConditionOperand["fundamentalField"],
          })
        }
        className="w-full min-w-0 max-w-full px-3 py-2 text-sm border border-[color-mix(in_srgb,var(--ds-sticker-purple)_45%,var(--ds-hairline))] rounded-lg bg-[color-mix(in_srgb,var(--ds-sticker-purple)_12%,var(--ds-surface))] text-[var(--ds-ink)] focus-ring"
        aria-label={`${label} 펀더멘털 지표`}
      >
        {!FUNDAMENTAL_FIELD_OPTIONS.some(f => f.value === operand.fundamentalField) ? <option value={operand.fundamentalField}>{operand.fundamentalField}(목록에 없음)</option> : null}
        {FUNDAMENTAL_FIELD_OPTIONS.map((f) => (
          <option key={f.value} value={f.value}>{f.label}</option>
        ))}
      </select>
      <div data-testid="fundamental-pit-notice" role="note" className="text-xs rounded-md border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_12%,var(--ds-surface))] text-[var(--ds-ink)] px-2 py-1.5">
        <span className="font-semibold">{FUNDAMENTAL_PIT_BADGE}</span>
        <p className="mt-0.5">{FUNDAMENTAL_PIT_NOTICE}</p>
      </div>
      </div>
    );
  }

  if (operand.type === "session") {
    return (
      <select
        value={operand.sessionField || "high"}
        onChange={(e) =>
          onChange({
            type: "session",
            sessionField: e.target.value as ConditionOperand["sessionField"],
          })
        }
        className="w-full min-w-0 max-w-full px-3 py-2 text-sm border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] rounded-lg bg-[color-mix(in_srgb,var(--ds-warning)_12%,var(--ds-surface))] text-[var(--ds-ink)] focus-ring"
        aria-label={`${label} 당일 세션 항목`}
      >
        {!SESSION_FIELD_OPTIONS.some(f => f.value === operand.sessionField) ? <option value={operand.sessionField}>{operand.sessionField}(목록에 없음)</option> : null}
        {SESSION_FIELD_OPTIONS.map((f) => (
          <option key={f.value} value={f.value}>{f.label}</option>
        ))}
      </select>
    );
  }

  if (operand.type === "calendar") {
    return (
      <select
        value={operand.calendarField || "weekday"}
        onChange={() => onChange({ type: "calendar", calendarField: "weekday" })}
        className="w-full min-w-0 max-w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white focus-ring"
        aria-label={`${label} 달력 항목`}
      >
        <option value="weekday">거래일 요일 (1=월 … 7=일)</option>
      </select>
    );
  }

  if (operand.type === "event") {
    const selected = EVENT_FIELD_OPTIONS.find((field) => field.value === operand.eventField);
    return (
      <div>
        <select
          value={operand.eventField || "side"}
          onChange={(e) =>
            onChange({ type: "event", eventField: e.target.value as RuntimeEventField })
          }
          className="w-full min-w-0 max-w-full rounded-lg border border-[color-mix(in_srgb,var(--ds-sticker-sky)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-sticker-sky)_12%,var(--ds-surface))] px-3 py-2 text-sm text-[var(--ds-ink)] focus-ring"
          aria-label={`${label} 체결 사건 항목`}
        >
          {EVENT_FIELD_OPTIONS.map((field) => (
            <option key={field.value} value={field.value}>{field.label}</option>
          ))}
        </select>
        <p className="mt-1 text-[10px] leading-4 text-[var(--ds-ink-secondary)]">
          {selected?.description}
        </p>
      </div>
    );
  }

  // Multi-output: 지표+출력을 하나의 select로 통합 표시
  if (hasMultiOutput) {
    // Composite key: "alias::output"
    const currentKey = `${shownAlias}::${operand.indicatorOutput || "value"}`;

    return (
      <select
        value={currentKey}
        onChange={(e) => {
          const [alias, output] = e.target.value.split("::");
          onChange({
            type: "indicator",
            indicatorAlias: alias,
            indicatorOutput: output || "value",
          });
        }}
        className="w-full min-w-0 max-w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white focus-ring"
        aria-label={`${label} 지표 및 출력값`}
      >
        {aliasNote || outputNote ? <option value={currentKey}>{aliasNote ?? outputNote}</option> : null}
        {indicators.map((ind) => {
          const def = getIndicatorById(String(resolveParamForDisplay(ind.indicatorId, runtimeParams, "strategy.indicators[].id")));
          if (def && def.outputs.length > 1) {
            // 각 출력별로 옵션 생성
            return def.outputs.map((out) => (
              <option key={`${ind.alias}::${out.id}`} value={`${ind.alias}::${out.id}`}>
                {getIndicatorOptionLabel(ind, indicatorNameCounts)} {out.name}
              </option>
            ));
          }
          return (
            <option key={`${ind.alias}::value`} value={`${ind.alias}::value`}>
              {getIndicatorOptionLabel(ind, indicatorNameCounts)}
            </option>
          );
        })}
      </select>
    );
  }

  return (
    <select
      value={shownAlias}
      onChange={(e) => {
        const ind = indicators.find(i => i.alias === e.target.value);
        onChange({
          type: "indicator",
          indicatorAlias: e.target.value,
          indicatorOutput: ind?.output || "value",
        });
      }}
      className="w-full min-w-0 max-w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white focus-ring"
      aria-label={`${label} 지표`}
    >
      {aliasNote ? <option value={shownAlias}>{aliasNote}</option> : null}
      {indicators.map((ind) => (
        <option key={ind.alias} value={ind.alias}>
          {getIndicatorOptionLabel(ind, indicatorNameCounts)}
        </option>
      ))}
    </select>
  );
}

// ============================================================
// Candlestick Condition Card
// ============================================================

interface CandlestickConditionCardProps {
  condition: BuilderCondition;
  indicators: BuilderIndicator[];
  index: number;
  isDragging: boolean;
  isDragOver: boolean;
  onUpdate: (updates: Partial<BuilderCondition>) => void;
  onRemove: () => void;
  onDragStart: () => void;
  onDragOver: (e: React.DragEvent) => void;
  onDragEnd: () => void;
  onMoveUp: () => void;
  onMoveDown: () => void;
  canMoveUp: boolean;
  canMoveDown: boolean;
  /** F8: 캔들 기준의 참조를 일반 조건 카드와 같이 풀어 보이기 위한 전략 매개변수. */
  runtimeParams: BuilderRuntimeParam[];
}

function CandlestickConditionCard({
  condition,
  indicators,
  index,
  isDragging,
  isDragOver,
  onUpdate,
  onRemove,
  onDragStart,
  onDragOver,
  onDragEnd,
  onMoveUp,
  onMoveDown,
  canMoveUp,
  canMoveDown,
  runtimeParams,
}: CandlestickConditionCardProps) {
  const candlestickIndicators = indicators.filter(ind =>
    CANDLESTICK_PATTERNS.some(p => p.id === ind.indicatorId)
  );

  const selectedIndicator = indicators.find(i => i.alias === condition.candlestickAlias);
  const patternDef = selectedIndicator
    ? CANDLESTICK_PATTERNS.find(p => p.id === selectedIndicator.indicatorId)
    : null;

  return (
    <div
      draggable
      onDragStart={onDragStart}
      onDragOver={onDragOver}
      onDragEnd={onDragEnd}
      className={cn(
        "condition-card border-[color-mix(in_srgb,var(--ds-danger)_35%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-danger)_8%,var(--ds-surface))]",
        isDragging && "dragging",
        isDragOver && "drag-over"
      )}
      aria-label={`캔들스틱 조건 ${index + 1}`}
    >
      {/* Header */}
      <div className="flex items-center justify-between mb-3">
        <div className="flex items-center gap-2">
          <div
            className="cursor-grab active:cursor-grabbing text-slate-400 hover:text-slate-600"
            role="img" aria-label="드래그하여 순서 변경"
          >
            <GripVertical className="w-4 h-4" />
          </div>
          <span className="text-xs font-medium text-[color-mix(in_srgb,var(--ds-danger)_65%,var(--ds-ink))]" aria-hidden="true">&#x1F56F;&#xFE0F;</span>
          <span className="text-xs font-medium text-slate-400">캔들스틱 조건</span>
        </div>
        <div className="flex items-center gap-1">
          <NegateToggle negate={condition.negate} label={`캔들스틱 조건 ${index + 1} 부정(NOT)`} onChange={(negate) => onUpdate({ negate: negate ? true : undefined })} />
          <div className="ds-builder-mobile-order" aria-label={`캔들스틱 조건 ${index + 1} 순서 변경`}>
            <button type="button" onClick={onMoveUp} disabled={!canMoveUp} className="focus-ring" aria-label={`캔들스틱 조건 ${index + 1} 위로 이동`}>
              <ArrowUp className="w-4 h-4" />
            </button>
            <button type="button" onClick={onMoveDown} disabled={!canMoveDown} className="focus-ring" aria-label={`캔들스틱 조건 ${index + 1} 아래로 이동`}>
              <ArrowDown className="w-4 h-4" />
            </button>
          </div>
          <button
            type="button"
            onClick={onRemove}
            className="p-1.5 text-slate-400 hover:text-red-500 hover:bg-[color-mix(in_srgb,var(--ds-danger)_10%,var(--ds-surface))] rounded-lg transition-colors focus-ring"
            aria-label={`캔들스틱 조건 ${index + 1} 삭제`}
          >
            <Trash2 className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Pattern + Signal selection */}
      <div className="se-cond-operands-grid items-center">
        {/* Pattern select */}
        <select
          value={condition.candlestickAlias || ""}
          onChange={(e) => {
            const nextAlias = e.target.value;
            onUpdate({
              candlestickAlias: nextAlias,
              left: { ...condition.left, type: "indicator", indicatorAlias: nextAlias, indicatorOutput: "value" },
            });
          }}
          className="w-full min-w-0 max-w-full px-3 py-2 text-sm border border-[color-mix(in_srgb,var(--ds-danger)_35%,var(--ds-hairline))] rounded-lg bg-[var(--ds-surface)] text-[var(--ds-ink)] focus-ring"
          aria-label="캔들스틱 패턴"
        >
          {candlestickIndicators.length === 0 ? (
            <option value="">패턴 없음</option>
          ) : (
            candlestickIndicators.map((ind) => {
              const def = CANDLESTICK_PATTERNS.find(p => p.id === ind.indicatorId);
              return (
                <option key={ind.alias} value={ind.alias}>
                  {def ? def.nameKo : ind.alias}
                </option>
              );
            })
          )}
        </select>

        {/* Label */}
        <span className="text-xs font-medium text-slate-400 text-center px-2">패턴이</span>

        {/* Signal select */}
        <select
          value={condition.candlestickSignal || "detected"}
          onChange={(e) => onUpdate({ candlestickSignal: e.target.value as CandlestickSignal })}
          className={cn(
            "w-full px-3 py-2 text-sm font-medium border rounded-lg cursor-pointer focus-ring",
            condition.candlestickSignal === "bullish" && "bg-[color-mix(in_srgb,var(--ds-success)_12%,var(--ds-surface))] text-[var(--ds-ink)] border-[color-mix(in_srgb,var(--ds-success)_40%,var(--ds-hairline))]",
            condition.candlestickSignal === "bearish" && "bg-[color-mix(in_srgb,var(--ds-danger)_12%,var(--ds-surface))] text-[var(--ds-ink)] border-[color-mix(in_srgb,var(--ds-danger)_40%,var(--ds-hairline))]",
            (!condition.candlestickSignal || condition.candlestickSignal === "detected") && "bg-[var(--ds-surface-sunken)] text-[var(--ds-ink)] border-[var(--ds-hairline)]"
          )}
          aria-label="캔들스틱 신호"
        >
          {CANDLESTICK_SIGNAL_OPTIONS.map((opt) => (
            <option key={opt.value} value={opt.value}>
              {opt.label}
            </option>
          ))}
        </select>
      </div>

      {/* Pattern description */}
      {patternDef && (
        <p className="mt-2 text-xs text-slate-400">{patternDef.description}</p>
      )}

      <TemporalEditor condition={condition} onUpdate={onUpdate} />

      <ConditionScopeEditor
        scope={condition.candleScope}
        onChange={(candleScope) => onUpdate({ candleScope })}
        runtimeParams={runtimeParams}
      />
    </div>
  );
}
