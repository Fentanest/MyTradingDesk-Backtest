"use client";

import { useState, useMemo, useCallback, useEffect } from "react";
import { Search, Plus, ChevronDown, ChevronRight, X, Settings2, Sparkles, Check, Lock, AlertTriangle } from "@/generated/frontend-shared/ui/icons";
import { cn } from "@/lib/utils";
import type {
  BuilderAlgorithmGraph,
  BuilderConditionGroup,
  BuilderIndicator,
  BuilderRuntimeParam,
  IndicatorCategory,
  IndicatorDefinition,
} from "@/generated/frontend-shared/strategy/builder-types";
import { OPERATOR_LABELS, POPULAR_INDICATORS, type ConditionOperator } from "@/generated/frontend-shared/strategy/builder-types";
import {
  CATEGORY_LABELS,
  CATEGORY_ORDER,
  getIndicatorsByCategory,
  searchIndicators,
  getIndicatorById,
  ALL_INDICATORS,
  BENCHMARK_TARGET_OPTIONS,
  DAILY_MOVING_AVERAGE_LIMIT_REASON,
} from "@/generated/frontend-shared/strategy/constants";
import { movingAveragePeriodMax } from "@/generated/frontend-shared/strategy/movingAverageValidation";
import { analyzePrimitiveStructure } from "@/lib/strategy-editor/primitiveRecommendations";
import { paramLabelKo } from "@/generated/frontend-shared/strategy/paramLabels";
import { numericInputDisplay, refDisplay, refOptionLabel, resolveParamForDisplay, resolveParamRef } from "../builder-workspace-model";
import type { ParamValue } from "@/generated/frontend-shared/strategy/file-types";

/** F7·F8: 선택 칸 값이 참조인데 선택지 밖이면(못 풀었거나 목록에 없음) 그 사실을 선택지로 보인다(첫 선택지로 바뀌어 보이지 않게). */
function RefNoteOption({ value, known, runtimeParams, location }: { location: string; value: ParamValue | undefined; known: readonly string[]; runtimeParams: BuilderRuntimeParam[] }) {
  const note = refOptionLabel(value, runtimeParams, known, location);
  return note ? <option value={refDisplay(value, runtimeParams, location).value}>{note}</option> : null;
}

interface IndicatorSelectorProps {
  signalTimeframe?: string;
  selectedIndicators: BuilderIndicator[];
  onAddIndicator: (indicator: BuilderIndicator) => void;
  onUpdateIndicator: (id: string, updates: Partial<BuilderIndicator>) => void;
  onRemoveIndicator: (id: string) => void;
  createIndicator: (indicatorId: string, alias?: string) => BuilderIndicator | null;
  strategyGoal: string;
  entry: BuilderConditionGroup;
  trading?: BuilderConditionGroup;
  exit: BuilderConditionGroup;
  graph: BuilderAlgorithmGraph;
  onOpenStage: (stage: "timing" | "entry" | "trading" | "exit") => void;
  /** `$period` 같은 매개변수 참조를 기본값으로 보이기 위한 전략 매개변수(표시 전용). */
  runtimeParams?: BuilderRuntimeParam[];
  /** 첫 렌더에서 펼칠 지표 id(미리보기·검증용). */
  initialExpandedIndicator?: string;
}

// 카테고리 아이콘
const CATEGORY_ICONS: Record<IndicatorCategory, string> = {
  moving_average: "📈",
  oscillator: "📊",
  trend: "📉",
  volume: "📦",
  volatility: "⚡",
  pattern: "🧩",
  misc: "🔧",
  candlestick: "🕯️",
};

export function IndicatorSelector({
  signalTimeframe = "1d",
  selectedIndicators,
  onAddIndicator,
  onUpdateIndicator,
  onRemoveIndicator,
  createIndicator,
  strategyGoal,
  entry,
  trading,
  exit,
  graph,
  onOpenStage,
  runtimeParams = [],
  initialExpandedIndicator = undefined,
}: IndicatorSelectorProps) {
  const [searchQuery, setSearchQuery] = useState("");
  const [expandedIndicator, setExpandedIndicator] = useState<string | null>(initialExpandedIndicator ?? null);
  const [showAddPanel, setShowAddPanel] = useState(false);
  const [expandedCategories, setExpandedCategories] = useState<Set<IndicatorCategory>>(new Set(["moving_average"]));
  const [recentlyAdded, setRecentlyAdded] = useState<string | null>(null);
  // alias 편집 중인 로컬 값 (커밋 전 입력 중 상태)
  const [pendingAliases, setPendingAliases] = useState<Record<string, string>>({});

  useEffect(() => {
    if (!showAddPanel) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setShowAddPanel(false);
        setSearchQuery("");
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [showAddPanel]);

  // 이미 추가된 지표 ID 목록
  const addedIndicatorIds = useMemo(() => {
    return new Set(selectedIndicators.map(ind => String(resolveParamForDisplay(ind.indicatorId, runtimeParams, "strategy.indicators[].id"))));
  }, [selectedIndicators, runtimeParams]);

  // 인기 지표 정의들
  const popularIndicatorDefs = useMemo(() => {
    return POPULAR_INDICATORS
      .map(id => getIndicatorById(id))
      .filter((def): def is IndicatorDefinition => def !== undefined);
  }, []);

  // Filtered indicators for search
  const filteredIndicators = useMemo(() => {
    if (searchQuery.trim()) {
      return searchIndicators(searchQuery);
    }
    return [];
  }, [searchQuery]);

  const recommendations = useMemo(() => {
    const normalizedGoal = strategyGoal.toLocaleLowerCase("ko-KR");
    const categories = new Set(
      selectedIndicators
        .map((indicator) => getIndicatorById(String(resolveParamForDisplay(indicator.indicatorId, runtimeParams, "strategy.indicators[].id")))?.category)
        .filter((category): category is IndicatorCategory => Boolean(category)),
    );
    const goalIds = [
      /(변동|손절|리스크|volatility|stop)/.test(normalizedGoal) ? "atr" : null,
      /(거래량|수급|volume|liquidity)/.test(normalizedGoal) ? "volume_ratio" : null,
      /(모멘텀|과매수|과매도|momentum|reversal)/.test(normalizedGoal) ? "rsi" : null,
      /(추세|trend|돌파|breakout)/.test(normalizedGoal) ? "ema" : null,
    ];
    const ids = [...goalIds, ...(selectedIndicators.length === 0
      ? ["sma", "rsi", "volume_ratio"]
      : [
          !categories.has("moving_average") && !categories.has("trend") ? "ema" : null,
          !categories.has("oscillator") ? "rsi" : null,
          !categories.has("volume") ? "volume_ratio" : null,
          !categories.has("volatility") ? "atr" : null,
        ])];
    return ids
      .filter((id): id is string => id !== null && !addedIndicatorIds.has(id))
      .filter((id, index, rows) => rows.indexOf(id) === index)
      .map((id) => getIndicatorById(id))
      .filter((indicator): indicator is IndicatorDefinition => Boolean(indicator));
  }, [addedIndicatorIds, selectedIndicators, strategyGoal, runtimeParams]);

  const primitiveAnalysis = useMemo(
    () => analyzePrimitiveStructure({ goal: strategyGoal, entry, trading, exit, graph }),
    [entry, exit, graph, strategyGoal, trading],
  );
  const currentConditionCount = entry.conditions.length
    + (trading?.conditions.length ?? 0)
    + exit.conditions.length;

  // Handle add indicator - 패널은 열어둔 채로 계속 추가 가능
  const handleAddIndicator = useCallback(
    (def: IndicatorDefinition) => {
      const newIndicator = createIndicator(def.id);
      if (newIndicator) {
        onAddIndicator(newIndicator);
        // 추가됨 피드백 표시
        setRecentlyAdded(def.id);
        setTimeout(() => setRecentlyAdded(null), 1500);
        // 패널은 닫지 않음 - 여러 개 연속 추가 가능
        setSearchQuery("");
      }
    },
    [createIndicator, onAddIndicator]
  );

  // Handle param change
  const handleParamChange = useCallback(
    (indicatorId: string, paramName: string, value: number | string) => {
      const stored = selectedIndicators.find((item) => item.id === indicatorId);
      // 종류가 참조(`$kospi_ma_type`)여도 판정은 표시용으로 푼 종류로 한다(저장 값은 그대로).
      const indicator = stored && { ...stored, indicatorId: String(resolveParamForDisplay(stored.indicatorId, runtimeParams, "strategy.indicators[].id")) };
      if (indicator && paramName === "period" &&
          getIndicatorById(indicator.indicatorId)?.category === "moving_average" &&
          // 상한을 모르면(일봉: 실행 시 확보 봉 수로 판정) 여기서 막지 않는다 — 임의 값(500)을 확보량처럼 쓰지 않는다.
          Number(value) > (movingAveragePeriodMax(indicator, { entry, trading, exit, algorithm: { graph } }, signalTimeframe) ?? Number.POSITIVE_INFINITY)) return;
      onUpdateIndicator(indicatorId, {
        params: {
          ...selectedIndicators.find((i) => i.id === indicatorId)?.params,
          [paramName]: value,
        },
      });
    },
    [onUpdateIndicator, selectedIndicators, entry, trading, exit, graph, signalTimeframe, runtimeParams]
  );

  // Handle output change
  const handleOutputChange = useCallback(
    (indicatorId: string, output: string) => {
      onUpdateIndicator(indicatorId, { output });
    },
    [onUpdateIndicator]
  );

  const handleBenchmarkTargetChange = useCallback(
    (indicatorId: string, benchmarkTarget: BuilderIndicator["benchmarkTarget"]) => {
      onUpdateIndicator(indicatorId, { benchmarkTarget });
    },
    [onUpdateIndicator]
  );

  // 사용할 이평선(종류) 변경: 같은 이동평균 계열 안에서 지표 종류만 교체.
  // period 등 공통 파라미터는 유지되고, output만 새 정의 기본값으로 맞춘다.
  const handleMaTypeChange = useCallback(
    (id: string, newIndicatorId: string) => {
      const newDef = getIndicatorById(newIndicatorId);
      onUpdateIndicator(id, {
        indicatorId: newIndicatorId,
        output: newDef?.defaultOutput || "value",
      });
    },
    [onUpdateIndicator]
  );

  // 이동평균 계열 종류 목록(SMA/EMA/…) — "사용할 이평선" 드롭다운에 노출.
  const movingAverageTypes = useMemo(() => getIndicatorsByCategory("moving_average"), []);

  // displayName 변경 핸들러 — alias(내부 key)는 건드리지 않음
  const handleDisplayNameChange = useCallback(
    (indicatorId: string, value: string) => {
      setPendingAliases((prev) => ({ ...prev, [indicatorId]: value }));
    },
    []
  );

  const handleDisplayNameBlur = useCallback(
    (indicatorId: string) => {
      const pending = pendingAliases[indicatorId];
      if (pending === undefined) return;
      onUpdateIndicator(indicatorId, { displayName: pending.trim() || undefined });
      setPendingAliases((prev) => {
        const next = { ...prev };
        delete next[indicatorId];
        return next;
      });
    },
    [pendingAliases, onUpdateIndicator]
  );

  // Toggle category accordion
  const toggleCategory = useCallback((cat: IndicatorCategory) => {
    setExpandedCategories(prev => {
      const next = new Set(prev);
      if (next.has(cat)) {
        next.delete(cat);
      } else {
        next.add(cat);
      }
      return next;
    });
  }, []);

  return (
    <div className="ds-builder-editor space-y-4">
      <section className="ds-builder-primitives" aria-label="조건 구성과 지표 추천">
        <div className="ds-row ds-builder-primitives__head">
          <div>
            <div className="ds-eyebrow">조건 구성 요소</div>
            <div className="ds-data-md">지표 {ALL_INDICATORS.length}종을 조건과 연산으로 조합</div>
          </div>
          <span className="ds-badge ds-badge--muted">추가한 조건은 전략에 저장됩니다</span>
        </div>
        <div className="ds-builder-primitive-groups">
          <div><span>논리·제어</span><b>조건</b><b>모두 충족</b><b>하나 이상 충족</b><b>반대 비교</b></div>
          <div><span>비교</span><b>&gt;</b><b>&lt;</b><b>≥</b><b>≤</b><b>상향돌파</b><b>하향돌파</b></div>
          <div><span>수학·입력</span><b>값</b><b>가격</b><b>지표 출력</b><b>시장 시리즈</b></div>
        </div>
        <div className="ds-caption">현재 조건 {currentConditionCount}개</div>
        <div className="ds-builder-primitive-groups">
          <div><span>비교 연산자</span>{primitiveAnalysis.inventory.operators.length > 0 ? primitiveAnalysis.inventory.operators.map((operator) => <b key={operator}>{OPERATOR_LABELS[operator as ConditionOperator] ?? "연산자 확인 필요"}</b>) : <b>미선택</b>}</div>
          <div><span>비교 대상</span>{primitiveAnalysis.inventory.operandTypes.length > 0 ? primitiveAnalysis.inventory.operandTypes.map((operand) => <b key={operand}>{({price:"가격",indicator:"지표",value:"값",fundamental:"재무",session:"거래 시간",event:"체결 정보"} as Record<string,string>)[operand] ?? "대상 확인 필요"}</b>) : <b>미선택</b>}</div>
          <div><span>조건 연결</span>{primitiveAnalysis.inventory.groupLogic.map((logic) => <b key={logic}>{logic === "OR" ? "하나 이상 충족" : "모두 충족"}</b>)}{primitiveAnalysis.inventory.hasLoop ? <b>보유 중 반복</b> : null}{primitiveAnalysis.inventory.hasArithmeticExpression ? <b>계산식</b> : null}</div>
        </div>
        {primitiveAnalysis.recommendations.length > 0 ? (
          <div className="ds-builder-recommendations">
            <span className="ds-data-sm">추가로 필요한 조건과 연결</span>
            {primitiveAnalysis.recommendations.map((recommendation) => (
              <div key={recommendation.id} className="ds-card ds-card--sunken" style={{ padding: 10 }}>
                <div className="ds-row" style={{ flexWrap: "wrap" }}>
                  <span className="ds-badge ds-badge--muted">{recommendation.family}</span>
                  <strong className="ds-data-sm">{recommendation.title}</strong>
                  {recommendation.target ? (
                    <button
                      type="button"
                      className="ds-btn ds-btn--utility ds-btn--sm"
                      onClick={() => onOpenStage(recommendation.target!)}
                    >
                      편집 열기
                    </button>
                  ) : null}
                </div>
                <p className="ds-caption">{recommendation.detail}</p>
              </div>
            ))}
          </div>
        ) : null}
        {recommendations.length > 0 ? (
          <div className="ds-builder-recommendations">
            <span className="ds-data-sm">현재 구성에 보완하면 좋은 지표군</span>
            {recommendations.map((indicator) => (
              <button
                key={indicator.id}
                type="button"
                className="ds-btn ds-btn--utility ds-btn--sm"
                onClick={() => handleAddIndicator(indicator)}
              >
                <Plus className="ds-icon ds-icon--sm" />
                {indicator.nameKo}
              </button>
            ))}
          </div>
        ) : null}
      </section>
      {/* Selected Indicators - Show First */}
      <div>
        <div className="flex items-center justify-between mb-3">
          <h4 className="text-sm font-semibold text-slate-800">
            사용 중인 지표
            {selectedIndicators.length > 0 && (
              <span className="ml-2 px-1.5 py-0.5 text-xs bg-primary/10 text-[color-mix(in_srgb,var(--ds-primary)_70%,var(--ds-ink))] rounded">
                {selectedIndicators.length}
              </span>
            )}
          </h4>
          <button
            onClick={() => setShowAddPanel(!showAddPanel)}
            className={cn(
              "flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-lg transition-colors",
              showAddPanel
                ? "bg-blue-500 text-white"
                : "bg-primary/10 text-[color-mix(in_srgb,var(--ds-primary)_70%,var(--ds-ink))] hover:bg-primary/15"
            )}
          >
            <Plus className="w-3.5 h-3.5" />
            지표 추가
          </button>
        </div>

        {/* Selected Indicators List */}
        {selectedIndicators.length > 0 ? (
          <div className="space-y-2">
            {selectedIndicators.map((ind) => {
              // F7: 지표 종류가 매개변수 참조면 그 전략 기본값으로 풀어 카드를 그린다. 못 풀면 숨기지 않고 사실대로 보인다.
              const shownType = refDisplay(ind.indicatorId, runtimeParams);
              const def = getIndicatorById(shownType.value);
              if (!def || shownType.label) {
                return (
                  <div key={ind.id} className="flex items-center justify-between gap-3 rounded-lg border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_10%,var(--ds-surface))] px-3 py-2.5 text-sm" data-testid="indicator-unresolved">
                    <div className="min-w-0">
                      <div className="font-medium text-[var(--ds-ink)]">
                        {shownType.label ?? (shownType.result.ref ? `참조: ${shownType.result.ref} = ${shownType.value}(해석 불가)` : `지표 종류 확인 불가: ${shownType.value}`)}
                      </div>
                      <div className="font-mono text-xs text-[var(--ds-ink-secondary)]">{ind.displayName || ind.alias}</div>
                    </div>
                    <button
                      onClick={() => onRemoveIndicator(ind.id)}
                      className="p-1.5 text-slate-400 hover:text-red-500 hover:bg-[color-mix(in_srgb,var(--ds-danger)_10%,var(--ds-surface))] rounded-lg transition-colors focus-ring"
                      aria-label={`${ind.displayName || ind.alias} 지표 삭제`}
                    >
                      <X className="w-4 h-4" />
                    </button>
                  </div>
                );
              }

              const isExpanded = expandedIndicator === ind.id;
              const output = resolveParamRef("strategy.indicators[].output", ind.output, runtimeParams, { outputs: def.outputs.map(o => o.id) });
              const outputNote = output.label ?? (def.outputs.some(o => o.id === ind.output) ? null : `${ind.output}(목록에 없음)`);
              const periodMax = movingAveragePeriodMax({ ...ind, indicatorId: def.id }, { entry, trading, exit, algorithm: { graph } }, signalTimeframe);
              // 일봉 이동평균 판별은 고정 상수(240) 없이 — 상한이 지표 목록의 기본 상한과 다르거나(확보 봉 수 N) 모를 때(undefined).
              // P17 계약(movingAveragePeriodMax: 확보 봉 수 N 또는 미상 undefined)과 그 이전 계약 모두에서 같은 판별이 된다.
              const catalogPeriodMax = def.params.find((param) => param.name === "period")?.max;
              const dailyLimited = def.category === "moving_average" && periodMax !== catalogPeriodMax;

              return (
                <div
                  key={ind.id}
                  className="border border-slate-200 rounded-lg overflow-hidden bg-white"
                >
                  {/* Header */}
                  <div className="flex items-center justify-between px-3 py-2.5 hover:bg-slate-50 transition-colors">
                    <button
                      type="button"
                      aria-expanded={isExpanded}
                      className="flex items-center gap-3 flex-1 min-w-0 text-left cursor-pointer focus-ring rounded-lg"
                      onClick={() => setExpandedIndicator(isExpanded ? null : ind.id)}
                    >
                      <div className="flex items-center justify-center w-8 h-8 rounded-lg bg-slate-100">
                        {isExpanded ? (
                          <ChevronDown className="w-4 h-4 text-slate-500" />
                        ) : (
                          <ChevronRight className="w-4 h-4 text-slate-500" />
                        )}
                      </div>
                      <div className="flex-1 min-w-0">
                        <div className="font-medium text-sm text-slate-900 flex items-center gap-1.5">
                          {def.nameKo}
                          {def.leanUnsupported && (
                            <span className="inline-flex items-center gap-0.5 px-1.5 py-0.5 text-[10px] font-medium bg-[color-mix(in_srgb,var(--ds-warning)_16%,var(--ds-surface))] text-[var(--ds-ink-secondary)] rounded" title="현재 백테스터 미지원 (p1 실행만 가능)">
                              <AlertTriangle className="w-3 h-3" />
                              백테스트 미지원
                            </span>
                          )}
                        </div>
                        <div className="text-xs text-slate-500 flex items-center gap-2">
                          <span className="font-mono">{ind.alias}</span>
                          {Object.keys(ind.params).length > 0 && (
                            <span className="text-slate-400">
                              ({Object.entries(ind.params).map(([k, v]) => `${paramLabelKo(k).label} ${(() => { const r = resolveParamRef(`strategy.indicators[].params.${k}`, v, runtimeParams); return r.label ?? (typeof r.value === "object" ? JSON.stringify(r.value) : String(r.value)); })()}`).join(", ")})
                            </span>
                          )}
                        </div>
                      </div>
                    </button>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onRemoveIndicator(ind.id);
                      }}
                      className="p-1.5 text-slate-400 hover:text-red-500 hover:bg-[color-mix(in_srgb,var(--ds-danger)_10%,var(--ds-surface))] rounded-lg transition-colors focus-ring"
                      aria-label={`${def.nameKo} 지표 삭제`}
                    >
                      <X className="w-4 h-4" />
                    </button>
                  </div>

                  {/* Expanded Content */}
                  {output.label && <p className="text-xs text-[color-mix(in_srgb,var(--ds-warning)_65%,var(--ds-ink))]">{output.label}</p>}
                  {isExpanded && (
                    <div className="px-3 py-3 space-y-3 border-t border-slate-100 bg-slate-50/50">
                      {/* Display Name + internal alias badge */}
                      <div>
                        <label className="block text-xs font-medium text-slate-600 mb-1.5">
                          표시 이름
                        </label>
                        <input
                          type="text"
                          value={pendingAliases[ind.id] ?? (ind.displayName ?? "")}
                          placeholder={ind.alias}
                          onChange={(e) => handleDisplayNameChange(ind.id, e.target.value)}
                          onBlur={() => handleDisplayNameBlur(ind.id)}
                          className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white focus:ring-2 focus:ring-blue-500 focus:border-transparent"
                        />
                        <p className="mt-1 text-xs text-slate-400">
                          지표 키: <span className="font-mono text-slate-500">{ind.alias}</span>
                        </p>
                      </div>

                      {/* 사용할 이평선(종류) — 이동평균 계열 지표만 노출(SMA/EMA/…) */}
                      {def.category === "moving_average" && (
                        <div>
                          <label className="block text-xs font-medium text-slate-600 mb-1.5">
                            사용할 이평선 (종류)
                          </label>
                          <select
                            value={def.id}
                            onChange={(e) => handleMaTypeChange(ind.id, e.target.value)}
                            className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white"
                          >
                            {movingAverageTypes.map((d) => (
                              <option key={d.id} value={d.id}>
                                {d.nameKo} ({d.id.toUpperCase()})
                              </option>
                            ))}
                          </select>
                          <p className="mt-1 text-xs text-slate-400">
                            기간(period)은 아래 파라미터에서 조정합니다.
                          </p>
                        </div>
                      )}

                      {/* Parameters */}
                      {def.params.length > 0 && (
                        <div>
                          <label className="block text-xs font-medium text-slate-600 mb-1.5">
                            파라미터
                          </label>
                          <div className="grid grid-cols-2 gap-2">
                            {def.params.map((param) => {
                              const paramRefMode = param.type !== "string" && runtimeParams.length > 0;
                              const rawParamValue = ind.params[param.name];
                              const isLinkedParam = typeof rawParamValue === "string" && rawParamValue.startsWith("$");
                              const linkedOptionValue = isLinkedParam
                                ? (() => {
                                    const name = String(rawParamValue).startsWith("$params.")
                                      ? String(rawParamValue).slice("$params.".length)
                                      : String(rawParamValue).slice(1);
                                    return runtimeParams.some((runtimeParam) => runtimeParam.name === name)
                                      ? `$${name}`
                                      : String(rawParamValue);
                                  })()
                                : "";
                              const linkedRestoreNumber = (() => {
                                const shown = numericInputDisplay(
                                  rawParamValue,
                                  param.default as number,
                                  runtimeParams,
                                  `strategy.indicators[].params.${param.name}`,
                                );
                                return typeof shown.value === "number" && Number.isFinite(shown.value)
                                  ? shown.value
                                  : Number(param.default ?? 0);
                              })();
                              const paramRefToggle = (
                                <button
                                  type="button"
                                  data-testid={`indicator-param-ref-toggle-${param.name}`}
                                  aria-label={`${paramLabelKo(param.name).label} 매개변수 연결`}
                                  aria-pressed={isLinkedParam}
                                  className={cn("ds-btn ds-btn--secondary ds-btn--sm", isLinkedParam && "is-active")}
                                  onClick={() =>
                                    handleParamChange(
                                      ind.id,
                                      param.name,
                                      isLinkedParam ? linkedRestoreNumber : `$${runtimeParams[0].name}`,
                                    )
                                  }
                                >
                                  $
                                </button>
                              );
                              return (
                              <div key={param.name}>
                                <label
                                  className="block text-xs text-slate-500 mb-1"
                                  title={param.description || paramLabelKo(param.name).hint}
                                >
                                  {paramLabelKo(param.name).label}
                                </label>
                                {param.type === "string" ? (
                                  // String 타입: select 또는 text input
                                  param.options ? (
                                    <select
                                      value={refDisplay(ind.params[param.name] ?? param.default, runtimeParams, `strategy.indicators[].params.${param.name}`).value}
                                      onChange={(e) =>
                                        handleParamChange(ind.id, param.name, e.target.value)
                                      }
                                      className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white"
                                    >
                                      <RefNoteOption location={`strategy.indicators[].params.${param.name}`} value={ind.params[param.name] ?? param.default} known={[...param.options.map((opt) => String(opt.value)), ...(param.name === "source" ? selectedIndicators.filter((other) => other.id !== ind.id && other.alias).map((other) => String(other.alias)) : [])]} runtimeParams={runtimeParams} />
                                      {param.options.map((opt) => (
                                        <option key={opt.value} value={opt.value}>
                                          {opt.label}
                                        </option>
                                      ))}
                                      {param.name === "source" && (
                                        <optgroup label="다른 지표 (지표 위 지표)">
                                          {selectedIndicators
                                            .filter((other) => other.id !== ind.id && other.alias)
                                            .map((other) => (
                                              <option key={other.alias} value={other.alias}>
                                                {other.alias} ({other.indicatorId})
                                              </option>
                                            ))}
                                        </optgroup>
                                      )}
                                    </select>
                                  ) : param.name === "direction" ? (
                                    <select
                                      value={refDisplay(ind.params[param.name] ?? param.default, runtimeParams, `strategy.indicators[].params.${param.name}`).value}
                                      onChange={(e) =>
                                        handleParamChange(ind.id, param.name, e.target.value)
                                      }
                                      className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white"
                                    >
                                      <RefNoteOption location={`strategy.indicators[].params.${param.name}`} value={ind.params[param.name] ?? param.default} known={["up", "down"]} runtimeParams={runtimeParams} />
                                      <option value="up">상승</option>
                                      <option value="down">하락</option>
                                    </select>
                                  ) : param.name === "anchor_side" ? (
                                    <select
                                      value={refDisplay(ind.params[param.name] ?? param.default, runtimeParams, `strategy.indicators[].params.${param.name}`).value}
                                      onChange={(e) =>
                                        handleParamChange(ind.id, param.name, e.target.value)
                                      }
                                      className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white"
                                    >
                                      <RefNoteOption location={`strategy.indicators[].params.${param.name}`} value={ind.params[param.name] ?? param.default} known={["high", "low"]} runtimeParams={runtimeParams} />
                                      <option value="high">최근 최고가 기준</option>
                                      <option value="low">최근 최저가 기준</option>
                                    </select>
                                  ) : param.name === "other_side_mode" ? (
                                    <select
                                      value={refDisplay(ind.params[param.name] ?? param.default, runtimeParams, `strategy.indicators[].params.${param.name}`).value}
                                      onChange={(e) =>
                                        handleParamChange(ind.id, param.name, e.target.value)
                                      }
                                      className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white"
                                    >
                                      <RefNoteOption location={`strategy.indicators[].params.${param.name}`} value={ind.params[param.name] ?? param.default} known={["ratio", "absolute"]} runtimeParams={runtimeParams} />
                                      <option value="ratio">기준값 비례</option>
                                      <option value="absolute">절대 퍼센트</option>
                                    </select>
                                  ) : (
                                    <input
                                      type="text"
                                      value={refDisplay(ind.params[param.name] ?? param.default ?? "", runtimeParams, `strategy.indicators[].params.${param.name}`).label ? "" : refDisplay(ind.params[param.name] ?? param.default ?? "", runtimeParams, `strategy.indicators[].params.${param.name}`).value}
                                      placeholder={refDisplay(ind.params[param.name] ?? param.default ?? "", runtimeParams, `strategy.indicators[].params.${param.name}`).label}
                                      onChange={(e) =>
                                        handleParamChange(ind.id, param.name, e.target.value)
                                      }
                                      className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white"
                                    />
                                  )
                                ) : paramRefMode && isLinkedParam ? (
                                  <div className="flex items-center gap-1 min-w-0">
                                    <select
                                      data-testid={`indicator-param-ref-select-${param.name}`}
                                      aria-label={`${paramLabelKo(param.name).label} 런타임 매개변수`}
                                      value={linkedOptionValue}
                                      onChange={(e) => handleParamChange(ind.id, param.name, e.target.value)}
                                      className="w-full min-w-0 px-2 py-2 text-sm border border-slate-200 rounded-lg bg-white"
                                    >
                                      {runtimeParams.map((runtimeParam) => (
                                        <option key={runtimeParam.id ?? runtimeParam.name} value={`$${runtimeParam.name}`}>
                                          {`$${runtimeParam.name}`}
                                        </option>
                                      ))}
                                      {runtimeParams.every((runtimeParam) => `$${runtimeParam.name}` !== linkedOptionValue) ? (
                                        <option value={linkedOptionValue}>{String(rawParamValue)}</option>
                                      ) : null}
                                    </select>
                                    {paramRefToggle}
                                  </div>
                                ) : paramRefMode ? (
                                  <div className="flex items-center gap-1 min-w-0">
                                    <input
                                      type="number"
                                      // F6: `$atr_period` 같은 참조는 지표 기본값(14)이 아니라 그 전략 매개변수 기본값(10)으로 보인다.
                                      // F8: 참조가 숫자로 풀리면 그 값, 못 풀거나 숫자가 아니면 지표 기본값으로 덮지 않고 사실 문구.
                                      value={numericInputDisplay(ind.params[param.name], param.default as number, runtimeParams, `strategy.indicators[].params.${param.name}`).value}
                                      placeholder={numericInputDisplay(ind.params[param.name], param.default as number, runtimeParams, `strategy.indicators[].params.${param.name}`).placeholder}
                                      onChange={(e) => {
                                        const v = parseFloat(e.target.value);
                                        if (!isNaN(v)) handleParamChange(ind.id, param.name, v);
                                      }}
                                      min={param.min}
                                      max={param.name === "period" ? periodMax : param.max}
                                      aria-invalid={param.name === "period" && dailyLimited && periodMax !== undefined && Number(ind.params.period) > periodMax}
                                      step={param.step ?? 1}
                                      className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white"
                                    />
                                    {paramRefToggle}
                                  </div>
                                ) : (
                                  // Number 타입
                                  <input
                                    type="number"
                                    // F6: `$atr_period` 같은 참조는 지표 기본값(14)이 아니라 그 전략 매개변수 기본값(10)으로 보인다.
                                    // F8: 참조가 숫자로 풀리면 그 값, 못 풀거나 숫자가 아니면 지표 기본값으로 덮지 않고 사실 문구.
                                    value={numericInputDisplay(ind.params[param.name], param.default as number, runtimeParams, `strategy.indicators[].params.${param.name}`).value}
                                    placeholder={numericInputDisplay(ind.params[param.name], param.default as number, runtimeParams, `strategy.indicators[].params.${param.name}`).placeholder}
                                    onChange={(e) => {
                                      const v = parseFloat(e.target.value);
                                      if (!isNaN(v)) handleParamChange(ind.id, param.name, v);
                                    }}
                                    min={param.min}
                                    max={param.name === "period" ? periodMax : param.max}
                                    aria-invalid={param.name === "period" && dailyLimited && periodMax !== undefined && Number(ind.params.period) > periodMax}
                                    step={param.step ?? 1}
                                    className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white"
                                  />
                                )}
                                {param.name === "period" && dailyLimited && (
                                  <p className="mt-1 text-xs text-slate-500">{periodMax !== undefined ? `상한 ${periodMax}봉` : DAILY_MOVING_AVERAGE_LIMIT_REASON}</p>
                                )}
                              </div>
                              );
                            })}
                          </div>
                        </div>
                      )}

                      {(["beta", "alpha"].includes(def.id)) && (
                        <div>
                          <label className="block text-xs font-medium text-slate-600 mb-1.5">
                            벤치마크
                          </label>
                          <select
                            value={ind.benchmarkTarget || "auto"}
                            onChange={(event) =>
                              handleBenchmarkTargetChange(
                                ind.id,
                                event.target.value as BuilderIndicator["benchmarkTarget"],
                              )
                            }
                            className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white"
                          >
                            {BENCHMARK_TARGET_OPTIONS.map((option) => (
                              <option key={option.value} value={option.value}>
                                {option.label}
                              </option>
                            ))}
                          </select>
                          <p className="mt-1 text-xs text-slate-400">
                            자동 선택은 코스피·코스닥 종목을 해당 지수, 미국 종목을 S&amp;P 500과 비교합니다.
                            같은 시장의 지수만 선택할 수 있습니다.
                          </p>
                          {def.id === "alpha" ? (
                            <p className="mt-1 text-xs text-slate-400">
                              무위험수익률 0, 연율화하지 않은 봉당 %입니다.
                            </p>
                          ) : null}
                        </div>
                      )}

                      {/* Output Selection (including retained unsupported outputs) */}
                      {(def.outputs.length > 1 || outputNote) && (
                        <div>
                          <label className="block text-xs font-medium text-slate-600 mb-1.5">
                            출력값
                          </label>
                          <select
                            value={ind.output}
                            aria-label="지표 출력값"
                            onChange={(e) => handleOutputChange(ind.id, e.target.value)}
                            className="w-full px-3 py-2 text-sm border border-slate-200 rounded-lg bg-white"
                          >
                            {outputNote ? <option value={ind.output}>{outputNote}</option> : null}
                            {def.outputs.map((out) => (
                              <option key={out.id} value={out.id}>
                                {out.name}
                              </option>
                            ))}
                          </select>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        ) : (
          <div className="text-center py-8 border-2 border-dashed border-slate-200 rounded-lg">
            <Settings2 className="w-8 h-8 text-slate-300 mx-auto mb-2" />
            <p className="text-sm text-slate-500">추가된 지표가 없습니다</p>
            <p className="text-xs text-slate-400 mt-1">위 버튼을 눌러 지표를 추가하세요</p>
          </div>
        )}
      </div>

      {/* Add Indicator Panel */}
      {showAddPanel && (
        <div className="border border-[color-mix(in_srgb,var(--ds-primary)_40%,var(--ds-hairline))] rounded-lg bg-[color-mix(in_srgb,var(--ds-primary)_6%,var(--ds-surface))] p-4">
          <div className="flex items-center justify-between mb-3">
            <h4 className="text-sm font-semibold text-slate-800">
              지표 선택
              <span className="ml-2 text-xs font-normal text-slate-500">여러 개 추가 가능</span>
            </h4>
            <div className="flex items-center gap-2">
              <button
                onClick={() => {
                  setShowAddPanel(false);
                  setSearchQuery("");
                }}
                className="px-3 py-1 text-xs font-medium bg-blue-500 text-white rounded-lg hover:bg-blue-600 transition-colors"
              >
                완료
              </button>
              <button
                onClick={() => {
                  setShowAddPanel(false);
                  setSearchQuery("");
                }}
                className="p-1 text-slate-400 hover:text-slate-600"
                aria-label="지표 선택 패널 닫기"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
          </div>

          {/* Search */}
          <div className="relative mb-4">
            <Search className="absolute left-3 top-1/2 -translate-y-1/2 w-4 h-4 text-slate-400" />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="지표 검색..."
              className="w-full pl-10 pr-4 py-2 border border-slate-200 rounded-lg bg-white text-sm focus:outline-none focus:ring-2 focus:ring-blue-500"
              autoFocus
              aria-label="지표 검색"
            />
            {searchQuery && (
              <button
                onClick={() => setSearchQuery("")}
                className="absolute right-3 top-1/2 -translate-y-1/2 text-slate-400 hover:text-slate-600"
              >
                <X className="w-4 h-4" />
              </button>
            )}
          </div>

          {/* Search Results */}
          {searchQuery.trim() && (
            <div className="space-y-1 max-h-48 overflow-y-auto mb-4">
              {filteredIndicators.slice(0, 20).map((def) => {
                const isAdded = addedIndicatorIds.has(def.id);
                const isJustAdded = recentlyAdded === def.id;
                const isUnimplemented = def.implemented === false;

                return (
                  <button
                    key={def.id}
                    onClick={() => !isUnimplemented && handleAddIndicator(def)}
                    disabled={isUnimplemented}
                    className={cn(
                      "w-full flex items-center gap-3 px-3 py-2 text-left rounded-lg border transition-all",
                      isUnimplemented
                        ? "bg-slate-50 border-slate-200 opacity-50 cursor-not-allowed"
                        : isJustAdded
                        ? "bg-[color-mix(in_srgb,var(--ds-success)_12%,var(--ds-surface))] border-[var(--ds-success)]"
                        : isAdded
                        ? "bg-slate-50 border-slate-200"
                        : "bg-white border-slate-200 hover:border-blue-400 hover:bg-[color-mix(in_srgb,var(--ds-primary)_8%,var(--ds-surface))]"
                    )}
                  >
                    {isUnimplemented ? (
                      <Lock className="w-4 h-4 text-slate-400 flex-shrink-0" />
                    ) : isJustAdded ? (
                      <Check className="w-4 h-4 text-green-500 flex-shrink-0" />
                    ) : (
                      <Plus className="w-4 h-4 text-blue-500 flex-shrink-0" />
                    )}
                    <div className="flex-1 min-w-0">
                      <div className={cn(
                        "font-medium text-sm",
                        isUnimplemented ? "text-slate-400" : isJustAdded ? "text-[var(--ds-ink)]" : "text-slate-900"
                      )}>
                        {def.nameKo}
                        {isJustAdded && <span className="ml-2 text-xs">추가됨!</span>}
                      </div>
                      <div className="text-xs text-slate-500">{def.name}</div>
                    </div>
                    {isUnimplemented ? (
                      <span className="text-xs text-slate-400">사용 불가</span>
                    ) : def.leanUnsupported ? (
                      <span className="flex items-center gap-1 text-xs text-[color-mix(in_srgb,var(--ds-warning)_65%,var(--ds-ink))]" title="현재 백테스터 미지원 (p1 실행만 가능)">
                        <AlertTriangle className="w-3 h-3" />
                        백테스트 미지원
                      </span>
                    ) : isAdded && !isJustAdded ? (
                      <span className="text-xs text-slate-400">+1 더 추가</span>
                    ) : null}
                  </button>
                );
              })}
              {filteredIndicators.length === 0 && (
                <p className="text-sm text-slate-500 text-center py-4">
                  검색 결과가 없습니다
                </p>
              )}
            </div>
          )}

          {/* Popular Indicators Grid (when not searching) */}
          {!searchQuery.trim() && (
            <>
              <div className="mb-4">
                <div className="flex items-center gap-2 mb-2">
                  <Sparkles className="w-4 h-4 text-amber-500" />
                  <span className="text-xs font-semibold text-slate-600">인기 지표</span>
                  <span className="text-xs text-slate-400">(클릭하면 추가)</span>
                </div>
                <div className="grid grid-cols-2 sm:grid-cols-3 gap-2">
                  {popularIndicatorDefs.map((def) => {
                    const isAdded = addedIndicatorIds.has(def.id);
                    const isJustAdded = recentlyAdded === def.id;

                    return (
                      <button
                        key={def.id}
                        onClick={() => handleAddIndicator(def)}
                        className={cn(
                          "flex flex-col items-center justify-center gap-1 p-3 rounded-lg border transition-all group relative",
                          isJustAdded
                            ? "bg-[color-mix(in_srgb,var(--ds-success)_12%,var(--ds-surface))] border-[var(--ds-success)]"
                            : isAdded
                            ? "bg-[color-mix(in_srgb,var(--ds-primary)_6%,var(--ds-surface))] border-[color-mix(in_srgb,var(--ds-primary)_40%,var(--ds-hairline))]"
                            : "bg-white border-slate-200 hover:border-blue-400 hover:bg-[color-mix(in_srgb,var(--ds-primary)_8%,var(--ds-surface))]"
                        )}
                      >
                        {isJustAdded && (
                          <span className="absolute -top-1 -right-1 w-5 h-5 bg-green-500 rounded-full flex items-center justify-center">
                            <Check className="w-3 h-3 text-white" />
                          </span>
                        )}
                        {isAdded && !isJustAdded && (
                          <span className="absolute -top-1 -right-1 w-5 h-5 bg-blue-500 rounded-full flex items-center justify-center text-[10px] text-white font-bold">
                            {selectedIndicators.filter(i => String(resolveParamForDisplay(i.indicatorId, runtimeParams, "strategy.indicators[].id")) === def.id).length}
                          </span>
                        )}
                        <span className={cn(
                          "text-sm font-medium group-hover:text-blue-600",
                          isJustAdded ? "text-[var(--ds-ink)]" : "text-slate-900"
                        )}>
                          {def.nameKo}
                        </span>
                        <span className="text-xs text-slate-400">{def.name}</span>
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Category Accordion */}
              <div className="space-y-1 max-h-64 overflow-y-auto">
                {CATEGORY_ORDER.map((cat) => {
                  const categoryIndicators = getIndicatorsByCategory(cat);
                  const isExpanded = expandedCategories.has(cat);

                  return (
                    <div key={cat} className="border border-slate-200 rounded-lg overflow-hidden">
                      <button
                        onClick={() => toggleCategory(cat)}
                        className="w-full flex items-center justify-between px-3 py-2.5 bg-white hover:bg-slate-50 transition-colors"
                      >
                        <div className="flex items-center gap-2">
                          <span>{CATEGORY_ICONS[cat]}</span>
                          <span className="text-sm font-medium text-slate-700">
                            {CATEGORY_LABELS[cat]}
                          </span>
                          <span className="px-1.5 py-0.5 text-xs bg-slate-100 text-slate-500 rounded">
                            {categoryIndicators.length}
                          </span>
                        </div>
                        {isExpanded ? (
                          <ChevronDown className="w-4 h-4 text-slate-400" />
                        ) : (
                          <ChevronRight className="w-4 h-4 text-slate-400" />
                        )}
                      </button>

                      {isExpanded && (
                        <div className="p-2 bg-slate-50 space-y-1 max-h-40 overflow-y-auto">
                          {categoryIndicators.map((def) => {
                            const isAdded = addedIndicatorIds.has(def.id);
                            const isJustAdded = recentlyAdded === def.id;
                            const count = selectedIndicators.filter(i => String(resolveParamForDisplay(i.indicatorId, runtimeParams, "strategy.indicators[].id")) === def.id).length;
                            const isUnimplemented = def.implemented === false;

                            return (
                              <button
                                key={def.id}
                                onClick={() => !isUnimplemented && handleAddIndicator(def)}
                                disabled={isUnimplemented}
                                className={cn(
                                  "w-full flex items-center gap-2 px-2 py-1.5 text-left rounded transition-colors",
                                  isUnimplemented
                                    ? "opacity-50 cursor-not-allowed"
                                    : isJustAdded
                                    ? "bg-[color-mix(in_srgb,var(--ds-success)_14%,var(--ds-surface))]"
                                    : "hover:bg-white"
                                )}
                              >
                                {isUnimplemented ? (
                                  <Lock className="w-3.5 h-3.5 text-slate-400 flex-shrink-0" />
                                ) : isJustAdded ? (
                                  <Check className="w-3.5 h-3.5 text-green-500 flex-shrink-0" />
                                ) : (
                                  <Plus className="w-3.5 h-3.5 text-blue-500 flex-shrink-0" />
                                )}
                                <span className={cn(
                                  "text-sm",
                                  isUnimplemented ? "text-slate-400" : isJustAdded ? "text-[var(--ds-ink)] font-medium" : "text-slate-700"
                                )}>
                                  {def.nameKo}
                                </span>
                                {isUnimplemented ? (
                                  <span className="text-[10px] text-slate-400 ml-auto">사용 불가</span>
                                ) : def.leanUnsupported ? (
                                  <span className="flex items-center gap-0.5 text-[10px] text-[color-mix(in_srgb,var(--ds-warning)_65%,var(--ds-ink))] ml-auto" title="현재 백테스터 미지원">
                                    <AlertTriangle className="w-3 h-3" />
                                  </span>
                                ) : isAdded && !isJustAdded ? (
                                  <span className="px-1.5 py-0.5 text-[10px] bg-primary/10 text-[color-mix(in_srgb,var(--ds-primary)_70%,var(--ds-ink))] rounded">
                                    {count}개
                                  </span>
                                ) : null}
                                {!isUnimplemented && (
                                  <span className="text-xs text-slate-400 ml-auto">{def.name}</span>
                                )}
                              </button>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
}
