"use client";

/**
 * 조건 편집기의 저장 형식·연산 의미는 유지한다. N13은 빠른 추가 패널의 표면을
 * shared theme token에 직접 귀속한다. OS 기반 dark variant나 바깥 광역 override로
 * 밝은 active tab을 덮는 방식은 저장 테마와 갈릴 수 있어 기각했다.
 */

import { useState, useCallback, useMemo } from "react";
import { ArrowDown, ArrowUp, Plus, Trash2, AlertCircle, GripVertical, Sparkles } from "@/generated/frontend-shared/ui/icons";
import { cn } from "@/lib/utils";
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
  OPERATOR_OPTIONS,
  OPERATOR_SENTENCE_LABELS,
  CONDITION_TEMPLATES,
  CANDLESTICK_TEMPLATES,
  CANDLESTICK_SIGNAL_LABELS,
  CANDLESTICK_SIGNAL_OPTIONS,
} from "@/generated/frontend-shared/strategy/builder-types";
import { CANDLESTICK_PATTERNS } from "@/generated/frontend-shared/strategy/constants";
import { numericInputDisplay, operandForDisplay, refDisplay, refOptionLabel, resolveParamRef } from "../builder-workspace-model";
import type { ParamValue } from "@/generated/frontend-shared/strategy/file-types";
import {
  CANDLE_REFERENCE_OPTIONS,
  PRICE_FIELDS,
  SERIES_TARGET_OPTIONS,
  SERIES_TIMEFRAME_OPTIONS,
  candleReferenceLabel,
  getIndicatorById,
  seriesTargetLabel,
  seriesTimeframeLabel,
} from "@/generated/frontend-shared/strategy/constants";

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
  eventFieldsEnabled?: boolean;
  /** `$buy_level` 같은 값 참조를 그 전략 매개변수 기본값으로 보이기 위한 목록(표시 전용). */
  runtimeParams?: BuilderRuntimeParam[];
}

const TEMPLATE_CATEGORY_LABELS: Record<string, string> = {
  oscillator: "오실레이터",
  crossover: "이동평균 교차",
  band: "밴드 전략",
  trend: "추세",
};

const CANDLE_CATEGORY_LABELS: Record<string, string> = {
  reversal: "반전 패턴",
  single: "단일 캔들",
  double: "이중 캔들",
  triple: "삼중 캔들",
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
  fundamental: "펀더멘털",
  calendar: "달력(요일)",
  session: "당일(세션)",
  event: "체결 사건",
};

const LEFT_OPERAND_TYPES: ConditionOperandType[] = ["price", "indicator", "fundamental", "session"];
const RIGHT_OPERAND_TYPES: ConditionOperandType[] = ["indicator", "price", "value", "fundamental", "session"];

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

function getIndicatorDisplayName(indicator: BuilderIndicator): string {
  if (indicator.displayName) return indicator.displayName;

  const def = getIndicatorById(indicator.indicatorId);
  if (!def) return indicator.alias;

  const baseName = def.nameKo;
  const mainParam = Object.values(indicator.params)[0];
  const paramStr = mainParam !== undefined ? `(${mainParam})` : "";
  return `${baseName}${paramStr}`;
}

function buildIndicatorNameCounts(indicators: BuilderIndicator[]): Map<string, number> {
  const counts = new Map<string, number>();
  indicators.forEach((indicator) => {
    const name = getIndicatorDisplayName(indicator);
    counts.set(name, (counts.get(name) ?? 0) + 1);
  });
  return counts;
}

function getIndicatorOptionLabel(indicator: BuilderIndicator, counts: Map<string, number>): string {
  const displayName = getIndicatorDisplayName(indicator);
  return (counts.get(displayName) ?? 0) > 1 ? `${displayName} · ${indicator.alias}` : displayName;
}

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
  eventFieldsEnabled = false,
  runtimeParams = [],
}: ConditionBuilderProps) {
  const [showTemplates, setShowTemplates] = useState(false);
  const [showCandlestickTemplates, setShowCandlestickTemplates] = useState(false);
  const [draggedIndex, setDraggedIndex] = useState<number | null>(null);
  const [dragOverIndex, setDragOverIndex] = useState<number | null>(null);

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
    setShowTemplates(false);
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
    setShowCandlestickTemplates(false);
  }, [indicators, createIndicator, onAddIndicator, onAddCondition]);

  const handleAddEmptyCondition = useCallback(() => {
    const firstIndicator = indicators[0];

    const newCondition: BuilderCondition = {
      id: `cond_${Date.now()}`,
      left: createDefaultOperand("price", indicators),
      operator: "greater_than",
      right: firstIndicator ? createDefaultOperand("indicator", indicators) : createDefaultOperand("value", indicators),
    };
    onAddCondition(newCondition);
  }, [indicators, onAddCondition]);

  const handleDragStart = useCallback((index: number) => {
    setDraggedIndex(index);
  }, []);

  const handleDragOver = useCallback((e: React.DragEvent, index: number) => {
    e.preventDefault();
    if (draggedIndex !== null && draggedIndex !== index) {
      setDragOverIndex(index);
    }
  }, [draggedIndex]);

  const handleDragEnd = useCallback(() => {
    if (draggedIndex !== null && dragOverIndex !== null && draggedIndex !== dragOverIndex) {
      const newConditions = [...conditionGroup.conditions];
      const [removed] = newConditions.splice(draggedIndex, 1);
      newConditions.splice(dragOverIndex, 0, removed);
      onReorderConditions(newConditions);
    }
    setDraggedIndex(null);
    setDragOverIndex(null);
  }, [draggedIndex, dragOverIndex, conditionGroup.conditions, onReorderConditions]);

  const handleMoveCondition = useCallback((index: number, offset: -1 | 1) => {
    const target = index + offset;
    if (target < 0 || target >= conditionGroup.conditions.length) return;
    const newConditions = [...conditionGroup.conditions];
    const [moved] = newConditions.splice(index, 1);
    newConditions.splice(target, 0, moved);
    onReorderConditions(newConditions);
  }, [conditionGroup.conditions, onReorderConditions]);

  const handleLeftChange = useCallback(
    (conditionId: string, operand: ConditionOperand) => {
      onUpdateCondition(conditionId, { left: operand });
    },
    [onUpdateCondition]
  );

  const handleOperatorChange = useCallback(
    (conditionId: string, operator: ConditionOperator) => {
      onUpdateCondition(conditionId, { operator });
    },
    [onUpdateCondition]
  );

  const handleRightChange = useCallback(
    (conditionId: string, operand: ConditionOperand) => {
      onUpdateCondition(conditionId, { right: operand });
    },
    [onUpdateCondition]
  );

  const hasNoIndicators = indicators.length === 0;
  const tradingActionTypes = useMemo(() => {
    return new Set(
      conditionGroup.conditions
        .map((condition) => condition.stageAction?.type)
        .filter((type): type is Exclude<BuilderStageActionType, "none"> => Boolean(type) && type !== "none"),
    );
  }, [conditionGroup.conditions]);
  const hasMixedTradingActions = stage === "trading" && tradingActionTypes.size > 1;

  return (
    <div className="ds-builder-editor space-y-4">
      {/* Header */}
      <div className="flex items-center justify-between">
        <h4 className="text-subheading text-slate-800 flex items-center gap-2">
          {title}
          {conditionGroup.conditions.length > 0 && (
            <span className="px-1.5 py-0.5 text-xs bg-primary/10 text-[color-mix(in_srgb,var(--ds-primary)_70%,var(--ds-ink))] rounded">
              {conditionGroup.conditions.length}
            </span>
          )}
        </h4>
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

      {/* No Indicators Warning */}
      {hasNoIndicators && (
        <div className="flex items-center gap-2 px-3 py-2 text-xs text-slate-500 bg-slate-50 rounded-lg" role="alert">
          <AlertCircle className="w-4 h-4 text-slate-400" />
          <span>가격과 숫자 조건은 지표 없이 바로 만들 수 있습니다. 이평선·RSI 같은 지표 비교가 필요하면 지표 단계에서 먼저 지표를 추가하세요.</span>
        </div>
      )}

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

      {/* Conditions List - Card based */}
      <div className="space-y-3">
        {conditionGroup.conditions.map((cond, index) => (
          <div key={cond.id}>
            {/* Logic connector between cards */}
            {index > 0 && (
              <div className="flex items-center gap-3 py-2" aria-hidden="true">
                <div className="flex-1 border-t border-slate-200" />
                <span className="px-3 py-1 text-xs font-semibold text-slate-400 bg-slate-100 rounded-full">
                  {conditionGroup.logic}
                </span>
                <div className="flex-1 border-t border-slate-200" />
              </div>
            )}

            {/* Condition Card */}
            {cond.isCandlestick ? (
              <CandlestickConditionCard
                condition={cond}
                indicators={indicators}
                index={index}
                isDragging={draggedIndex === index}
                isDragOver={dragOverIndex === index}
                onUpdateSignal={(signal) => onUpdateCondition(cond.id, { candlestickSignal: signal })}
                onUpdateAlias={(alias) => onUpdateCondition(cond.id, { candlestickAlias: alias })}
                onUpdateCandleScope={(candleScope) => onUpdateCondition(cond.id, { candleScope })}
                onRemove={() => onRemoveCondition(cond.id)}
                onDragStart={() => handleDragStart(index)}
                onDragOver={(e) => handleDragOver(e, index)}
                onDragEnd={handleDragEnd}
                onMoveUp={() => handleMoveCondition(index, -1)}
                onMoveDown={() => handleMoveCondition(index, 1)}
                canMoveUp={index > 0}
                canMoveDown={index < conditionGroup.conditions.length - 1}
                runtimeParams={runtimeParams}
              />
            ) : (
              <ConditionCard
                condition={cond}
                indicators={indicators}
                index={index}
                isDragging={draggedIndex === index}
                isDragOver={dragOverIndex === index}
                onLeftChange={(op) => handleLeftChange(cond.id, op)}
                onOperatorChange={(op) => handleOperatorChange(cond.id, op)}
                onRightChange={(op) => handleRightChange(cond.id, op)}
                onUpdateCandleScope={(candleScope) => onUpdateCondition(cond.id, { candleScope })}
                onUpdateCompare={(compare) => onUpdateCondition(cond.id, compare)}
                onUpdateStageAction={(stageAction) => onUpdateCondition(cond.id, { stageAction })}
                stage={stage}
                onRemove={() => onRemoveCondition(cond.id)}
                onDragStart={() => handleDragStart(index)}
                onDragOver={(e) => handleDragOver(e, index)}
                onDragEnd={handleDragEnd}
                onMoveUp={() => handleMoveCondition(index, -1)}
                onMoveDown={() => handleMoveCondition(index, 1)}
                canMoveUp={index > 0}
                canMoveDown={index < conditionGroup.conditions.length - 1}
                eventFieldsEnabled={eventFieldsEnabled}
                runtimeParams={runtimeParams}
              />
            )}
          </div>
        ))}

        {/* Empty State */}
        {conditionGroup.conditions.length === 0 && (
          <div className="text-center py-8 text-slate-400 border-2 border-dashed border-slate-200 rounded-lg">
            <p className="text-sm">조건이 없습니다</p>
            <p className="text-xs mt-1">아래에서 템플릿을 선택하거나 직접 추가하세요</p>
          </div>
        )}
      </div>

      {/* Add Condition Section */}
      <div className="space-y-2">
        {/* Add Buttons Row */}
        <div className="flex items-center gap-2">
          <button
            onClick={() => { setShowTemplates(!showTemplates || showCandlestickTemplates); setShowCandlestickTemplates(false); }}
            className={cn(
              "flex-1 flex items-center justify-center gap-1.5 py-2 text-xs font-medium border rounded-lg transition-all focus-ring",
              showTemplates && !showCandlestickTemplates
                ? "border-primary bg-primary-bg text-[color-mix(in_srgb,var(--ds-primary)_70%,var(--ds-ink))]"
                : "border-slate-200 text-slate-500 hover:border-primary hover:text-primary"
            )}
            aria-expanded={showTemplates && !showCandlestickTemplates}
            aria-label="빠른 추가 패널 토글"
          >
            <Sparkles className="w-3.5 h-3.5" />
            <span>빠른 추가</span>
          </button>
          <button
            onClick={handleAddEmptyCondition}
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
        {(showTemplates || showCandlestickTemplates) && (
          <div
            className="overflow-hidden rounded-lg border border-[var(--ds-hairline)] bg-[var(--ds-surface)]"
            data-testid="builder-condition-surface"
          >
            {/* Tab bar: 지표 조건 | 캔들스틱 패턴 */}
            <div className="flex border-b border-[var(--ds-hairline)] bg-[var(--ds-surface-sunken)]">
              <button
                onClick={() => { setShowTemplates(true); setShowCandlestickTemplates(false); }}
                className={cn(
                  "flex-1 px-3 py-2 text-xs font-medium transition-colors",
                  !showCandlestickTemplates
                    ? "border-b-2 border-primary bg-[var(--ds-surface)] text-primary"
                    : "text-slate-500 hover:text-slate-700"
                )}
              >
                지표 조건
              </button>
              <button
                onClick={() => { setShowCandlestickTemplates(true); setShowTemplates(true); }}
                className={cn(
                  "flex-1 px-3 py-2 text-xs font-medium transition-colors",
                  showCandlestickTemplates
                    ? "border-b-2 border-rose-500 bg-[var(--ds-surface)] text-[var(--ds-ink)]"
                    : "text-slate-500 hover:text-slate-700"
                )}
              >
                캔들스틱 패턴
              </button>
            </div>

            {/* Indicator Templates Content */}
            {!showCandlestickTemplates && (
              <div className="p-2 space-y-1.5 max-h-[280px] overflow-y-auto scrollbar-thin">
                {hasNoIndicators && (
                  <div className="text-center py-3 text-xs text-slate-400">
                    지표 탭에서 먼저 지표를 추가하세요
                  </div>
                )}
                {!hasNoIndicators && Object.entries(templatesByCategory).map(([cat, templates]) => (
                  <div key={cat}>
                    <div className="px-2 py-1 text-[10px] font-semibold text-slate-400 uppercase tracking-wider">
                      {TEMPLATE_CATEGORY_LABELS[cat] || cat}
                    </div>
                    {templates.map((template) => (
                      <button
                        key={template.id}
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

            {/* Candlestick Templates Content */}
            {showCandlestickTemplates && (
              <div className="p-2 space-y-1.5 max-h-[280px] overflow-y-auto scrollbar-thin">
                {Object.entries(candleTemplatesByCategory).map(([cat, templates]) => (
                  <div key={cat}>
                    <div className="px-2 py-1 text-[10px] font-semibold text-slate-400 uppercase tracking-wider">
                      {CANDLE_CATEGORY_LABELS[cat] || cat}
                    </div>
                    {templates.map((template) => (
                      <button
                        key={template.id}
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
  onLeftChange: (operand: ConditionOperand) => void;
  onOperatorChange: (operator: ConditionOperator) => void;
  onRightChange: (operand: ConditionOperand) => void;
  onUpdateCandleScope: (scope: BuilderCandleScope) => void;
  onUpdateCompare: (compare: Pick<BuilderCondition, "compareOperation" | "compareScalar">) => void;
  onUpdateStageAction: (action: BuilderStageAction) => void;
  stage: "entry" | "trading" | "exit";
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
}

function ConditionCard({
  condition,
  indicators,
  index,
  isDragging,
  isDragOver,
  onLeftChange,
  onOperatorChange,
  onRightChange,
  onUpdateCandleScope,
  onUpdateCompare,
  onUpdateStageAction,
  stage,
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
  const updateLeft = (operand: ConditionOperand) => {
    onLeftChange(operand);
    if (operand.type === "event" && operand.eventField === "side") {
      onOperatorChange("equals");
      onRightChange({ type: "value", value: "SELL" });
    } else if (operand.type === "event" && operand.eventField === "order_id") {
      onOperatorChange("equals");
      onRightChange({ type: "value", value: "" });
    } else if (
      operand.type === "event" &&
      (operand.eventField === "fill_qty" || operand.eventField === "fill_price") &&
      condition.right.type === "value" &&
      typeof condition.right.value === "string"
    ) {
      onRightChange({ type: "value", value: 0 });
    }
  };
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
      role="listitem"
      aria-label={`조건 ${index + 1}`}
    >
      {/* Card Header */}
      <div className="flex items-center justify-between mb-3">
        <div className="flex items-center gap-2">
          <div
            className="cursor-grab active:cursor-grabbing text-slate-400 hover:text-slate-600"
            aria-label="드래그하여 순서 변경"
            aria-grabbed={isDragging}
          >
            <GripVertical className="w-4 h-4" />
          </div>
          <span className="text-xs font-medium text-slate-400">조건 {index + 1}</span>
        </div>
        <div className="flex items-center gap-1">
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
      {condition.left.type === "indicator" &&
        condition.right.type === "indicator" &&
        condition.left.indicatorAlias &&
        condition.left.indicatorAlias === condition.right.indicatorAlias && (
          <div className="flex items-center gap-1.5 px-3 py-1.5 mb-2 text-xs text-[var(--ds-ink-secondary)] bg-[color-mix(in_srgb,var(--ds-danger)_10%,var(--ds-surface))] border border-[color-mix(in_srgb,var(--ds-danger)_45%,var(--ds-hairline))] rounded-lg">
            <AlertCircle className="w-3.5 h-3.5 flex-shrink-0 text-[var(--ds-danger)]" />
            <span>양쪽이 같은 지표입니다 — 조건이 절대 충족되지 않습니다. 오른쪽을 다른 지표로 변경하세요.</span>
          </div>
        )}

      {/* 3-column layout: Left | Operator | Right */}
      <div className="grid grid-cols-1 sm:grid-cols-[1fr_auto_1fr] gap-2 items-start">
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
        />

        {/* Operator */}
        <div className="flex flex-col items-center gap-1 pt-5">
          <select
            value={condition.operator}
            onChange={(e) => onOperatorChange(e.target.value as ConditionOperator)}
            className="px-3 py-2 text-sm font-semibold bg-blue-50 dark:bg-blue-900/20 text-blue-700 dark:text-blue-400 border border-blue-200 dark:border-blue-800 rounded-lg cursor-pointer focus-ring"
            aria-label="비교 연산자"
          >
            {OPERATOR_OPTIONS.map((op) => (
              <option key={op.value} value={op.value}>
                {OPERATOR_SENTENCE_LABELS[op.value]}
              </option>
            ))}
          </select>
          <p className="max-w-[200px] text-center text-xs leading-5 text-slate-500">
            {OPERATOR_HELP_TEXT[condition.operator]}
          </p>
        </div>

        {/* Right Operand */}
        <OperandEditor
          operand={condition.right}
          indicators={indicators}
          allowedTypes={RIGHT_OPERAND_TYPES}
          location={`strategy.entry.conditions[].${condition.rhsKey ?? "compare_to"}`}
          avoidAlias={condition.left.type === "indicator" ? condition.left.indicatorAlias : undefined}
          onChange={onRightChange}
          label="오른쪽"
          runtimeParams={runtimeParams}
          textEventField={textEventField}
        />
      </div>

      <CompareOperationEditor
        operation={condition.compareOperation}
        scalar={condition.compareScalar}
        onChange={onUpdateCompare}
      />

      <ConditionScopeEditor
        scope={condition.candleScope}
        onChange={onUpdateCandleScope}
        runtimeParams={runtimeParams}
      />

      {stage === "trading" ? (
        <TradingStageActionEditor
          action={condition.stageAction}
          runtimeParams={runtimeParams}
          onChange={onUpdateStageAction}
        />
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
export function compareOperationProblem(operation?: string, scalar?: number): string | null {
  if (!operation) return scalar === undefined ? null : "보정 방식을 고르거나 숫자를 지우세요.";
  if (scalar === undefined || !Number.isFinite(scalar)) return "보정 숫자를 입력하세요.";
  if (operation === "div" && scalar === 0) return "0으로 나눌 수 없습니다.";
  return null;
}

function CompareOperationEditor({
  operation,
  scalar,
  onChange,
}: {
  operation?: "mul" | "div" | "add" | "sub";
  scalar?: number;
  onChange: (compare: Pick<BuilderCondition, "compareOperation" | "compareScalar">) => void;
}) {
  const problem = compareOperationProblem(operation, scalar);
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
          <div className="text-xs font-semibold text-slate-700">캔들 기준</div>
          <p className="mt-0.5 text-[11px] leading-5 text-slate-500">
            조건을 어느 시장/봉/시점으로 판단할지 명확히 고릅니다.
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

      <div className="mt-2 grid gap-2 sm:grid-cols-3">
        <label className="text-[11px] font-medium text-slate-500">
          대상
          <select
            value={target.value}
            onChange={(e) => update({ seriesTarget: e.target.value })}
            className="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2 py-2 text-xs text-slate-700 focus-ring"
            aria-label="조건 대상 시장 또는 종목"
          >
            {refOption(current.seriesTarget, SERIES_TARGET_OPTIONS, target.value, "series_target")}
            {SERIES_TARGET_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </label>

        <label className="text-[11px] font-medium text-slate-500">
          봉 종류
          <select
            value={timeframe.value}
            onChange={(e) => update({ timeframe: e.target.value as BuilderCandleTimeframe })}
            className="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2 py-2 text-xs text-slate-700 focus-ring"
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
            className="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2 py-2 text-xs text-slate-700 focus-ring"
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
      (target.value !== "self" || timeframe.value !== "context") ? (
        <p className="mt-2 rounded border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_10%,var(--ds-surface))] px-2 py-1.5 text-[11px] text-[var(--ds-ink-secondary)]">
          다른 종목/주기 계열에서 &lsquo;현재 그려지고 있는 봉&rsquo;은 <strong>실행 전용</strong>입니다 —
          저장된 봉은 마감본뿐이라 백테스트가 이 조건을 거부합니다. 백테스트로 검증하려면
          &lsquo;가장 최근 완성된 봉&rsquo;을 쓰세요.
        </p>
      ) : null}

      {reference.value === "closed_offset" ? (
        <label className="mt-2 block text-[11px] font-medium text-slate-500">
          최근 완성봉으로부터 몇 봉 전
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
}: OperandEditorProps) {
  const canSelectIndicator = indicators.length > 0;
  const shown = operandForDisplay(operand, indicators, runtimeParams, location, textEventField);
  const displayOperand = shown.operand;
  const effectiveType = displayOperand.type;
  const types = allowedTypes.includes(effectiveType) ? allowedTypes : [...allowedTypes, effectiveType];
  const valueNumber = numericInputDisplay(displayOperand.value, undefined, runtimeParams, location);
  // A failed resolution has no concrete operand to select. Keep the original binding
  // until an explicit edit, including when no indicator exists.
  const metadata = resolveParamRef(location.replace(/[^.]+$/, location.endsWith(".indicator") ? "output" : "compare_output"), operand.indicatorOutput, runtimeParams);
  const operandNote = shown.result.label ?? (displayOperand.type !== "indicator" ? metadata.label : undefined);
  if (operandNote) return <input type="text" value="" placeholder={operandNote}
    aria-label={`${label} 값`} className="w-full rounded-lg border px-3 py-2 text-sm"
    onChange={event => onChange({ type: "value", value: event.target.value })} />;

  const handleTypeChange = (type: ConditionOperandType) => {
    onChange(createDefaultOperand(type, indicators, avoidAlias));
  };

  return (
    <div className="space-y-1">
      <div className="flex items-center gap-2">
        <span className="min-w-[36px] text-[11px] font-semibold text-slate-500">
          {label}
        </span>
        <select
          value={effectiveType}
          onChange={(event) => handleTypeChange(event.target.value as ConditionOperandType)}
          className="flex-1 rounded-lg border border-slate-200 bg-slate-50 px-2 py-1.5 text-xs text-slate-600 focus-ring"
          aria-label={`${label} 값 종류`}
        >
          {types.map((type) => (
            <option key={type} value={type} disabled={type === "indicator" && !canSelectIndicator}>
              {OPERAND_TYPE_LABELS[type]}
            </option>
          ))}
        </select>
      </div>

      {displayOperand.type === "value" ? (
        textEventField === "side" ? (
          <select
            value={String(displayOperand.value)}
            onChange={(event) => onChange({ type: "value", value: event.target.value })}
            className="w-full rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-center text-sm font-medium text-emerald-700 focus-ring dark:border-emerald-800 dark:bg-emerald-900/20 dark:text-emerald-400"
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
          <input
            type="text"
            value={String(displayOperand.value)}
            onChange={(event) => onChange({ type: "value", value: event.target.value })}
            className="w-full rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-center text-sm font-medium text-emerald-700 focus-ring dark:border-emerald-800 dark:bg-emerald-900/20 dark:text-emerald-400"
            aria-label={`${label} 값`}
          />
        ) : (
          <input
            type={textEventField === "order_id" ? "text" : "number"}
            // F6~F8: 참조는 그 전략 기본값으로 보이고, 못 풀면 0 대신 「참조: $이름(해석 불가)」를 칸에 적는다.
            value={textEventField === "order_id" ? String(displayOperand.value ?? "") : valueNumber.value}
            placeholder={textEventField === "order_id" ? undefined : valueNumber.placeholder}
            onChange={(event) =>
              onChange({
                type: "value",
                value:
                  textEventField === "order_id"
                    ? event.target.value
                    : parseFloat(event.target.value) || 0,
              })
            }
            className="w-full rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-center text-sm font-medium text-emerald-700 focus-ring dark:border-emerald-800 dark:bg-emerald-900/20 dark:text-emerald-400"
            aria-label={`${label} ${textEventField === "order_id" ? "주문번호" : "숫자 값"}`}
          />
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
  const indicatorDef = selectedIndicator ? getIndicatorById(selectedIndicator.indicatorId) : null;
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
        className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white focus-ring"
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
      <select
        value={operand.fundamentalField || "per"}
        onChange={(e) =>
          onChange({
            type: "fundamental",
            fundamentalField: e.target.value as ConditionOperand["fundamentalField"],
          })
        }
        className="w-full px-3 py-2 text-sm border border-violet-200 dark:border-violet-800 rounded-lg bg-violet-50 dark:bg-violet-900/20 text-violet-700 dark:text-violet-300 focus-ring"
        aria-label={`${label} 펀더멘털 지표`}
      >
        {!FUNDAMENTAL_FIELD_OPTIONS.some(f => f.value === operand.fundamentalField) ? <option value={operand.fundamentalField}>{operand.fundamentalField}(목록에 없음)</option> : null}
        {FUNDAMENTAL_FIELD_OPTIONS.map((f) => (
          <option key={f.value} value={f.value}>{f.label}</option>
        ))}
      </select>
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
        className="w-full px-3 py-2 text-sm border border-amber-200 dark:border-amber-800 rounded-lg bg-amber-50 dark:bg-amber-900/20 text-amber-700 dark:text-amber-300 focus-ring"
        aria-label={`${label} 당일 세션 항목`}
      >
        {!SESSION_FIELD_OPTIONS.some(f => f.value === operand.sessionField) ? <option value={operand.sessionField}>{operand.sessionField}(목록에 없음)</option> : null}
        {SESSION_FIELD_OPTIONS.map((f) => (
          <option key={f.value} value={f.value}>{f.label}</option>
        ))}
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
          className="w-full rounded-lg border border-cyan-200 bg-cyan-50 px-3 py-2 text-sm text-cyan-800 focus-ring dark:border-cyan-800 dark:bg-cyan-900/20 dark:text-cyan-300"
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
        className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white focus-ring"
        aria-label={`${label} 지표 및 출력값`}
      >
        {aliasNote || outputNote ? <option value={currentKey}>{aliasNote ?? outputNote}</option> : null}
        {indicators.map((ind) => {
          const def = getIndicatorById(ind.indicatorId);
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
      className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white focus-ring"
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
  onUpdateSignal: (signal: CandlestickSignal) => void;
  onUpdateAlias: (alias: string) => void;
  onUpdateCandleScope: (scope: BuilderCandleScope) => void;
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
  onUpdateSignal,
  onUpdateAlias,
  onUpdateCandleScope,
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
        "condition-card border-rose-200 dark:border-rose-800 bg-rose-50/30 dark:bg-rose-900/10",
        isDragging && "dragging",
        isDragOver && "drag-over"
      )}
      role="listitem"
      aria-label={`캔들스틱 조건 ${index + 1}`}
    >
      {/* Header */}
      <div className="flex items-center justify-between mb-3">
        <div className="flex items-center gap-2">
          <div
            className="cursor-grab active:cursor-grabbing text-slate-400 hover:text-slate-600"
            aria-label="드래그하여 순서 변경"
          >
            <GripVertical className="w-4 h-4" />
          </div>
          <span className="text-xs font-medium text-[color-mix(in_srgb,var(--ds-danger)_65%,var(--ds-ink))]" aria-hidden="true">&#x1F56F;&#xFE0F;</span>
          <span className="text-xs font-medium text-slate-400">캔들스틱 조건</span>
        </div>
        <div className="flex items-center gap-1">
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
      <div className="grid grid-cols-1 sm:grid-cols-[1fr_auto_1fr] gap-2 items-center">
        {/* Pattern select */}
        <select
          value={condition.candlestickAlias || ""}
          onChange={(e) => onUpdateAlias(e.target.value)}
          className="w-full px-3 py-2 text-sm border border-rose-200 dark:border-rose-800 rounded-lg bg-white focus-ring"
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
          onChange={(e) => onUpdateSignal(e.target.value as CandlestickSignal)}
          className={cn(
            "w-full px-3 py-2 text-sm font-medium border rounded-lg cursor-pointer focus-ring",
            condition.candlestickSignal === "bullish" && "bg-green-50 text-green-700 border-green-200 dark:bg-green-900/20 dark:text-green-400 dark:border-green-800",
            condition.candlestickSignal === "bearish" && "bg-red-50 text-red-700 border-red-200 dark:bg-red-900/20 dark:text-red-400 dark:border-red-800",
            (!condition.candlestickSignal || condition.candlestickSignal === "detected") && "bg-gray-50 text-gray-700 border-gray-200"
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

      <ConditionScopeEditor
        scope={condition.candleScope}
        onChange={onUpdateCandleScope}
        runtimeParams={runtimeParams}
      />
    </div>
  );
}
