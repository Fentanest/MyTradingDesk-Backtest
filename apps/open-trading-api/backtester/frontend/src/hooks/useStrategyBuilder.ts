/**
 * Strategy Builder State Management Hook
 */

import { useReducer, useCallback, useMemo } from "react";
import type { KisStrategyFile } from "@/generated/frontend-shared/strategy/file-types";
import {
  DEFAULT_RISK_MANAGEMENT,
  DEFAULT_POSITION_SIZING,
} from "@/generated/frontend-shared/strategy/builder-types";
import type {
  BuilderState,
  BuilderAction,
  BuilderIndicator,
  BuilderCondition,
  BuilderConditionGroup,
  BuilderGraphTrigger,
  BuilderMetadata,
  PositionSizing,
  RiskManagement,
  StrategyOrderConfig,
  YamlStrategy,
} from "@/generated/frontend-shared/strategy/builder-types";
import { getIndicatorById, CANDLESTICK_PATTERNS } from "@/generated/frontend-shared/strategy/constants";
import { createInitialAlgorithmState, ensureAlgorithmState } from "@/generated/frontend-shared/strategy/algorithmGraph";
import { setGraphTriggers as updateGraphTriggers } from "@/generated/frontend-shared/strategy/runtimeSupport";
import { buildYamlStrategy, serializeYamlStrategy } from "@/generated/frontend-shared/strategy/yamlSerializer";
import { movingAverageValidationErrors } from "@/generated/frontend-shared/strategy/movingAverageValidation";
import { riskManagementErrors, strategyOrderErrors } from "@/generated/frontend-shared/strategy/riskValidation";
import { applyConditionUpdate, filterConditionsDeep, hasAnyCondition, stripNestedStageActions } from "@/lib/strategy-editor/conditionGroupHelpers";

// 캔들스틱 패턴 ID Set (빠른 lookup)
const CANDLESTICK_IDS = new Set(CANDLESTICK_PATTERNS.map(p => p.id));

// ── 지표 유형별 분류 Set (모듈 레벨 상수 — 매 호출마다 재생성 방지) ──
const MA_OVERLAY = new Set([
  "sma", "ema", "dema", "tema", "hma", "kama", "wma", "vidya",
  "alma", "lwma", "trima", "t3", "zlema", "frama",
]);
/** close 와 같은 가격 단위로 비교해도 되는 가격 오버레이(출력 `value`). */
const PRICE_OVERLAY = new Set([
  "sar", "supertrend", "vwap", "session_vwap", "vwma", "higher_tf_ema", "atr_trailing_stop",
  "maximum", "minimum", "midpoint", "midprice", "regression",
  "highest_high", "lowest_low", "high_pullback_level", "low_rebound_level", "high_breakout_level",
]);
const RANGE_0_100 = new Set([
  "rsi", "mfi", "ultosc", "schaff",
]);
const STOCH_LIKE = new Set(["stochastic", "stochrsi"]);
const SIGNAL_CROSS = new Set(["macd", "ppo", "tsi", "kvo", "kst"]);
const BAND = new Set(["bollinger", "keltner", "donchian", "accbands"]);
const RANGE_WIDE = new Set(["cci", "cmo"]);
const RANGE_NEG = new Set(["williams_r"]);
const DIRECTIONAL = new Set(["aroon", "vortex"]);
const TREND_STRENGTH = new Set(["adx", "adxr", "chop", "mass_index"]);
const ZERO_CROSS = new Set([
  "momentum", "roc", "apo", "ao", "cho", "trix", "dpo",
  "coppock", "fisher", "eom", "rvi", "bop", "augen",
  "change", "logr", "cmf", "force", "returns", "alpha",
]);
const FILTER_THRESHOLD = new Set([
  "natr", "volatility_ind", "beta",
]);
const RANGE_0_1 = new Set(["ibs"]);
const DISPARITY = new Set(["disparity"]);
const VOLUME_TREND = new Set(["obv", "ad", "adl", "volume_sma", "volume_ema", "turnover"]);
const INVESTOR_FLOW = new Set(["foreign_net_buy", "inst_net_buy", "retail_net_buy"]);
const REGIME_BULL_BEAR = new Set(["rsi_regime", "macd_divergence", "rsi_divergence", "stochastic_divergence", "higher_tf_rsi_regime"]);
/** 표준편차·분산은 가격 스케일과 무관하게 추세 방향(rising/falling)으로만 잡는다. */
const SCALE_FREE_TREND = new Set(["std", "variance"]);
/** ATR은 가격 수준에 비례하므로 고정 임계값 조건이 무의미 — 자동 생성 skip */
const SKIP_AUTO = new Set(["atr"]);

function mergeRiskManagement(input?: Partial<RiskManagement> | null): RiskManagement {
  // Imported legacy keys must fail document validation; never prune them.
  const risk = input;
  return {
    ...DEFAULT_RISK_MANAGEMENT,
    ...risk,
    stopLoss: { ...DEFAULT_RISK_MANAGEMENT.stopLoss, ...risk?.stopLoss },
    takeProfit: { ...DEFAULT_RISK_MANAGEMENT.takeProfit, ...risk?.takeProfit },
    trailingStop: { ...DEFAULT_RISK_MANAGEMENT.trailingStop, ...risk?.trailingStop },
    breakEven: { ...DEFAULT_RISK_MANAGEMENT.breakEven, ...risk?.breakEven },
    timeStop: { ...DEFAULT_RISK_MANAGEMENT.timeStop, ...risk?.timeStop },
    entryWindow: { ...DEFAULT_RISK_MANAGEMENT.entryWindow, ...risk?.entryWindow },
    profitProtect: { ...DEFAULT_RISK_MANAGEMENT.profitProtect, ...risk?.profitProtect },
    regimeGuard: { ...DEFAULT_RISK_MANAGEMENT.regimeGuard, ...risk?.regimeGuard },
    maxDailyBuysPerSymbol: risk?.maxDailyBuysPerSymbol ?? DEFAULT_RISK_MANAGEMENT.maxDailyBuysPerSymbol,
  };
}

/** 결측을 기본값으로 메운다. `positionSizing` 은 optional 슬라이스라 필요하다. */
function mergePositionSizing(
  sizing?: Partial<PositionSizing> | null,
): PositionSizing {
  return { ...DEFAULT_POSITION_SIZING, ...sizing };
}

function normalizeTradingGroup(group?: BuilderState["trading"] | null) {
  return group ?? { logic: "AND" as const, conditions: [] };
}

// ============================================================
// Auto-Condition Generation Logic
// ============================================================

/**
 * 지표 추가 시 지능적인 기본 진입/청산 조건을 자동 생성합니다.
 * 모든 출력은 해당 지표 정의의 outputs 에 존재하는 id 만 사용하며, 가격 단위가 아닌
 * 지표는 종가(close)와 직접 비교하지 않습니다.
 */
export function generateAutoConditions(
  indicators: BuilderIndicator[]
): { entry: BuilderCondition[]; exit: BuilderCondition[] } {
  const entry: BuilderCondition[] = [];
  const exit: BuilderCondition[] = [];

  // 일반 지표와 캔들스틱 분리
  const regularIndicators = indicators.filter(ind => !CANDLESTICK_IDS.has(ind.indicatorId));
  const candlestickIndicators = indicators.filter(ind => CANDLESTICK_IDS.has(ind.indicatorId));

  // 같은 타입의 이동평균 찾기 (crossover 조건)
  const maIndicators: Record<string, BuilderIndicator[]> = {};
  regularIndicators.forEach(ind => {
    if (MA_OVERLAY.has(ind.indicatorId)) {
      if (!maIndicators[ind.indicatorId]) maIndicators[ind.indicatorId] = [];
      maIndicators[ind.indicatorId].push(ind);
    }
  });

  // MA 교차 조건 생성 (같은 타입 2개 이상이면)
  Object.values(maIndicators).forEach(mas => {
    if (mas.length >= 2) {
      const sorted = [...mas].sort((a, b) => {
        const ap = Number(a.params.period) || 20;
        const bp = Number(b.params.period) || 20;
        return ap - bp;
      });
      const fast = sorted[0];
      const slow = sorted[sorted.length - 1];
      entry.push({
        id: `auto_entry_${Date.now()}_ma`,
        left: { type: "indicator", indicatorAlias: fast.alias, indicatorOutput: "value" },
        operator: "cross_above",
        right: { type: "indicator", indicatorAlias: slow.alias, indicatorOutput: "value" },
      });
      exit.push({
        id: `auto_exit_${Date.now()}_ma`,
        left: { type: "indicator", indicatorAlias: fast.alias, indicatorOutput: "value" },
        operator: "cross_below",
        right: { type: "indicator", indicatorAlias: slow.alias, indicatorOutput: "value" },
      });
    }
  });

  // 일목균형표 전용
  const ichimokuInds = regularIndicators.filter(ind => ind.indicatorId === "ichimoku");
  ichimokuInds.forEach(ind => {
    const ts = Date.now() + Math.random();
    entry.push({
      id: `auto_entry_${ts}_ichi`,
      left: { type: "indicator", indicatorAlias: ind.alias, indicatorOutput: "tenkan" },
      operator: "cross_above",
      right: { type: "indicator", indicatorAlias: ind.alias, indicatorOutput: "kijun" },
    });
    exit.push({
      id: `auto_exit_${ts}_ichi`,
      left: { type: "indicator", indicatorAlias: ind.alias, indicatorOutput: "tenkan" },
      operator: "cross_below",
      right: { type: "indicator", indicatorAlias: ind.alias, indicatorOutput: "kijun" },
    });
  });

  regularIndicators.forEach(ind => {
    const ts = Date.now() + Math.random();
    const id = ind.indicatorId;

    if (id === "ichimoku") return;
    if (SKIP_AUTO.has(id)) return; // 자동 조건 생성 불가 지표 (사용자가 직접 설정)

    const indicatorOperand = (output = "value"): BuilderCondition["left"] => ({
      type: "indicator",
      indicatorAlias: ind.alias,
      indicatorOutput: output,
    });
    const valueOperand = (value: number): BuilderCondition["left"] => ({ type: "value", value });
    const pushLevel = (
      entryOp: BuilderCondition["operator"],
      entryValue: number,
      exitOp: BuilderCondition["operator"],
      exitValue: number,
      output = "value",
    ) => {
      entry.push({
        id: `auto_entry_${ts}_level`,
        left: indicatorOperand(output),
        operator: entryOp,
        right: valueOperand(entryValue),
      });
      exit.push({
        id: `auto_exit_${ts}_level`,
        left: indicatorOperand(output),
        operator: exitOp,
        right: valueOperand(exitValue),
      });
    };
    const pushTrend = (output = "value") => {
      entry.push({
        id: `auto_entry_${ts}_trend`,
        left: indicatorOperand(output),
        operator: "rising",
        right: valueOperand(0),
        lookbackBars: 3,
      });
      exit.push({
        id: `auto_exit_${ts}_trend`,
        left: indicatorOperand(output),
        operator: "falling",
        right: valueOperand(0),
        lookbackBars: 3,
      });
    };
    const pushCloseCross = (entryOutput: string, exitOutput: string) => {
      entry.push({
        id: `auto_entry_${ts}_price`,
        left: { type: "price", priceField: "close" },
        operator: "cross_above",
        right: indicatorOperand(entryOutput),
      });
      exit.push({
        id: `auto_exit_${ts}_price`,
        left: { type: "price", priceField: "close" },
        operator: "cross_below",
        right: indicatorOperand(exitOutput),
      });
    };

    // ── 1) 이동평균 / 오버레이 → 가격 교차 ──
    if (MA_OVERLAY.has(id)) {
      const sameType = maIndicators[id] || [];
      if (sameType.length <= 1) pushCloseCross("value", "value");
      return;
    }

    // ── 2) 가격 오버레이 → 가격 교차 (close 와 같은 가격 단위) ──
    if (PRICE_OVERLAY.has(id)) {
      pushCloseCross("value", "value");
      return;
    }

    // ── 3) 밴드 → 가격 vs 상하단 ──
    if (BAND.has(id)) {
      pushCloseCross("lower", "upper");
      return;
    }

    // ── 4) 봉 가격 → 시가(open) 교차 ──
    if (id === "price_source") {
      pushCloseCross("open", "open");
      return;
    }

    // ── 5) 최근 고저점 기준 밴드 → close vs 트리거 ──
    if (id === "recent_extrema_band") {
      pushCloseCross("high_trigger", "low_trigger");
      return;
    }

    // ── 6) 시초 범위 → close vs 상/하단 ──
    if (id === "opening_range") {
      pushCloseCross("high", "low");
      return;
    }

    // ── 7) 피봇 포인트 → high/low 출력 사용 ──
    if (id === "pivot") {
      pushCloseCross("high", "low");
      return;
    }

    // ── 8) 거래량 추세 → 일봉 단위라도 가격 비교 대신 추세 ──
    if (VOLUME_TREND.has(id)) {
      pushTrend("value");
      return;
    }

    // ── 9) 수급(순매수) → 0 기준 초과/하회 ──
    if (INVESTOR_FLOW.has(id)) {
      pushLevel("greater_than", 0, "less_than", 0);
      return;
    }

    // ── 10) 거래량 비율/스파이크 ──
    if (id === "volume_ratio") {
      pushLevel("greater_than", 1.5, "less_than", 0.8);
      return;
    }
    if (id === "volume_spike") {
      pushLevel("greater_equal", 1, "less_equal", 0);
      return;
    }

    // ── 11) 이격·수렴도 ──
    if (id === "ema_distance_pct") {
      pushLevel("cross_above", 0, "cross_below", 0);
      return;
    }
    if (id === "ma_gap_pct") {
      pushLevel("greater_than", 2, "less_than", 0.5, "gap_pct");
      return;
    }
    if (id === "range_compression") {
      pushLevel("less_than", 0.7, "greater_than", 1.2);
      return;
    }
    if (id === "higher_low_count") {
      pushLevel("greater_equal", 2, "less_equal", 0);
      return;
    }
    if (id === "lower_high_count") {
      pushLevel("less_equal", 0, "greater_equal", 2);
      return;
    }

    // ── 12) 레짐·다이버전스 ──
    if (REGIME_BULL_BEAR.has(id)) {
      entry.push({
        id: `auto_entry_${ts}_regime`,
        left: indicatorOperand("bull"),
        operator: "greater_equal",
        right: valueOperand(1),
      });
      exit.push({
        id: `auto_exit_${ts}_regime`,
        left: indicatorOperand("bear"),
        operator: "greater_equal",
        right: valueOperand(1),
      });
      return;
    }
    if (id === "supercycle_regime") {
      pushLevel("greater_equal", 1, "less_equal", 0, "active");
      return;
    }
    if (id === "adaptive_exit") {
      entry.push({
        id: `auto_entry_${ts}_exit`,
        left: indicatorOperand("bull_mode"),
        operator: "greater_equal",
        right: valueOperand(1),
      });
      exit.push({
        id: `auto_exit_${ts}_exit`,
        left: indicatorOperand("allow_exit"),
        operator: "greater_equal",
        right: valueOperand(1),
      });
      return;
    }
    if (id === "time_window_guard") {
      entry.push({
        id: `auto_entry_${ts}_window`,
        left: indicatorOperand("allow_entry"),
        operator: "greater_equal",
        right: valueOperand(1),
      });
      exit.push({
        id: `auto_exit_${ts}_window`,
        left: indicatorOperand("force_exit"),
        operator: "greater_equal",
        right: valueOperand(1),
      });
      return;
    }

    // ── 13) 연속 일수 → 3 이상 / 0 이하 ──
    if (id === "consecutive") {
      pushLevel("greater_equal", 3, "less_equal", 0);
      return;
    }

    // ── 14) 표준편차·분산 → 가격 스케일 독립 추세 ──
    if (SCALE_FREE_TREND.has(id)) {
      pushTrend("value");
      return;
    }

    // ── 15) 0~100 범위 오실레이터 → 과매도/과매수 ──
    if (RANGE_0_100.has(id)) {
      pushLevel("cross_above", 30, "cross_below", 70);
      return;
    }

    // ── 16) 스토캐스틱류 → %K 기준 과매도/과매수 ──
    if (STOCH_LIKE.has(id)) {
      pushLevel("cross_above", 20, "cross_below", 80, "k");
      return;
    }

    // ── 17) 시그널라인 교차 (MACD류) → value↔signal ──
    if (SIGNAL_CROSS.has(id)) {
      entry.push({
        id: `auto_entry_${ts}_sigx`,
        left: indicatorOperand("value"),
        operator: "cross_above",
        right: indicatorOperand("signal"),
      });
      exit.push({
        id: `auto_exit_${ts}_sigx`,
        left: indicatorOperand("value"),
        operator: "cross_below",
        right: indicatorOperand("signal"),
      });
      return;
    }

    // ── 18) ±100 범위 (CCI, CMO) → -100/+100 교차 ──
    if (RANGE_WIDE.has(id)) {
      pushLevel("cross_above", -100, "cross_below", 100);
      return;
    }

    // ── 19) Williams %R → -80/-20 교차 ──
    if (RANGE_NEG.has(id)) {
      pushLevel("cross_above", -80, "cross_below", -20);
      return;
    }

    // ── 20) 방향성 (Aroon, Vortex) → plus↔minus 교차 ──
    if (DIRECTIONAL.has(id)) {
      const plus = id === "aroon" ? "aroon_up" : "plus_vi";
      const minus = id === "aroon" ? "aroon_down" : "minus_vi";
      entry.push({
        id: `auto_entry_${ts}_dir`,
        left: indicatorOperand(plus),
        operator: "cross_above",
        right: indicatorOperand(minus),
      });
      exit.push({
        id: `auto_exit_${ts}_dir`,
        left: indicatorOperand(plus),
        operator: "cross_below",
        right: indicatorOperand(minus),
      });
      return;
    }

    // ── 21) 추세 강도 → 임계값 초과/하회 ──
    if (TREND_STRENGTH.has(id)) {
      const entryVal = id === "chop" ? 38.2 : (id === "mass_index" ? 27 : 25);
      const exitVal = id === "chop" ? 61.8 : (id === "mass_index" ? 26.5 : 20);
      if (id === "chop") {
        pushLevel("cross_below", entryVal, "cross_above", exitVal);
      } else {
        pushLevel("cross_above", entryVal, "cross_below", exitVal);
      }
      return;
    }

    // ── 22) 제로라인 교차 → 0 상향/하향 돌파 ──
    if (ZERO_CROSS.has(id)) {
      pushLevel("cross_above", 0, "cross_below", 0);
      return;
    }

    // ── 23) 필터/통계 → 임계값 기반 ──
    if (FILTER_THRESHOLD.has(id)) {
      let entryVal = 0;
      let exitVal = 0;
      switch (id) {
        case "natr": entryVal = 2.0; exitVal = 1.0; break;
        case "beta": entryVal = 1.0; exitVal = 0.8; break;
        case "volatility_ind": entryVal = 2; exitVal = 1; break;
      }
      pushLevel("greater_than", entryVal, "less_than", exitVal);
      return;
    }

    // ── 24) IBS (0~1 범위) → 과매도/과매수 ──
    if (RANGE_0_1.has(id)) {
      pushLevel("cross_above", 0.2, "cross_below", 0.8);
      return;
    }

    // ── 25) 이격도 → (현재가/N일이평)×100. 낮을수록 저평가 → 매수 신호 ──
    if (DISPARITY.has(id)) {
      pushLevel("cross_below", 95, "cross_above", 105);
      return;
    }

    // ── 26) 미분류 지표 → 정의된 기본 출력의 0 기준 초과/하회 (close 비교 금지) ──
    const definition = getIndicatorById(id);
    const out = definition?.defaultOutput || definition?.outputs[0]?.id || "value";
    pushLevel("greater_than", 0, "less_than", 0, out);
  });

  // 캔들스틱 조건 생성
  candlestickIndicators.forEach(ind => {
    const ts = Date.now() + Math.random();
    entry.push({
      id: `auto_entry_${ts}_candle`,
      isCandlestick: true,
      candlestickAlias: ind.alias,
      candlestickSignal: "bullish",
      left: { type: "indicator", indicatorAlias: ind.alias, indicatorOutput: "value" },
      operator: "greater_than",
      right: { type: "value", value: 0 },
    });
    exit.push({
      id: `auto_exit_${ts}_candle`,
      isCandlestick: true,
      candlestickAlias: ind.alias,
      candlestickSignal: "bearish",
      left: { type: "indicator", indicatorAlias: ind.alias, indicatorOutput: "value" },
      operator: "greater_than",
      right: { type: "value", value: 0 },
    });
  });

  return { entry, exit };
}

// ============================================================
// Initial State
// ============================================================

export const INITIAL_STATE: BuilderState = {
  metadata: {
    id: "",
    name: "새 전략",
    description: "직접 만든 전략입니다",
    category: "custom",
    tags: [],
    author: "user",
  },
  indicators: [],
  entry: {
    logic: "AND",
    conditions: [],
  },
  trading: {
    logic: "AND",
    conditions: [],
  },
  exit: {
    logic: "AND",
    conditions: [],
  },
  risk: mergeRiskManagement(),
  positionSizing: mergePositionSizing(),
  algorithm: createInitialAlgorithmState({
    metadata: {
      id: "",
      name: "새 전략",
      description: "직접 만든 전략입니다",
      category: "custom",
      tags: [],
      author: "user",
    },
    indicators: [],
    entry: {
      logic: "AND",
      conditions: [],
    },
    trading: {
      logic: "AND",
      conditions: [],
    },
    exit: {
      logic: "AND",
      conditions: [],
    },
    risk: mergeRiskManagement(),
  }),
};

// ============================================================
// Reducer
// ============================================================

/** 조건 그룹 전체(중첩 groups[]·negate 포함)를 한 번에 바꾸는 편집기 전용 액션. */
export type BuilderGroupAction =
  | { type: "SET_ENTRY_GROUP"; payload: BuilderConditionGroup }
  | { type: "SET_TRADING_GROUP"; payload: BuilderConditionGroup }
  | { type: "SET_EXIT_GROUP"; payload: BuilderConditionGroup };

export function builderReducer(state: BuilderState, action: BuilderAction | BuilderGroupAction): BuilderState {
  switch (action.type) {
    case "SET_METADATA":
      return {
        ...state,
        metadata: { ...state.metadata, ...action.payload },
      };

    case "ADD_INDICATOR":
      return {
        ...state,
        indicators: [...state.indicators, action.payload],
      };

    case "ADD_INDICATOR_WITH_AUTO": {
      const newIndicators = [...state.indicators, action.payload];
      const allAuto = (!hasAnyCondition(state.entry) && !hasAnyCondition(state.exit)) ||
        (!state.entry.groups?.length && !state.exit.groups?.length &&
         state.entry.conditions.every(c => c.id.startsWith("auto_")) &&
         state.exit.conditions.every(c => c.id.startsWith("auto_")));

      if (allAuto) {
        // 전체 auto 상태 → 모든 지표로 재생성
        const auto = generateAutoConditions(newIndicators);
        return {
          ...state,
          indicators: newIndicators,
          entry: { ...state.entry, conditions: auto.entry },
          exit: { ...state.exit, conditions: auto.exit },
        };
      }

      // 수동 조건이 섞여 있음 → 새 지표에 대한 조건만 추가
      const added = generateAutoConditions([action.payload]);
      return {
        ...state,
        indicators: newIndicators,
        entry: { ...state.entry, conditions: [...state.entry.conditions, ...added.entry] },
        exit: { ...state.exit, conditions: [...state.exit.conditions, ...added.exit] },
      };
    }

    case "UPDATE_INDICATOR": {
      // alias는 내부 key — 변경 불가. displayName 등 다른 필드만 업데이트.
      const updates = { ...action.payload.updates };
      delete (updates as Partial<BuilderIndicator>).alias; // alias 변경 무시

      const updatedIndicators = state.indicators.map((ind) =>
        ind.id === action.payload.id ? { ...ind, ...updates } : ind
      );
      const previous = state.indicators.find((ind) => ind.id === action.payload.id);
      const algorithm =
        previous && updates.benchmarkTarget !== undefined
          ? {
              ...state.algorithm,
              graph: {
                ...state.algorithm.graph,
                nodes: state.algorithm.graph.nodes.map((node) =>
                  node.kind === "indicator" && node.data?.alias === previous.alias
                    ? {
                        ...node,
                        data: {
                          ...node.data,
                          benchmark_target: updates.benchmarkTarget,
                        },
                      }
                    : node,
                ),
              },
            }
          : state.algorithm;
      return { ...state, indicators: updatedIndicators, algorithm };
    }

    case "REMOVE_INDICATOR": {
      const removedAlias = state.indicators.find((i) => i.id === action.payload)?.alias;
      const usesOtherAlias = (c: BuilderCondition) =>
        c.left.indicatorAlias !== removedAlias &&
        c.right.indicatorAlias !== removedAlias &&
        c.low?.indicatorAlias !== removedAlias &&
        c.high?.indicatorAlias !== removedAlias &&
        c.candlestickAlias !== removedAlias;
      const remainingIndicators = state.indicators.filter((ind) => ind.id !== action.payload);

      // 조건이 모두 auto-generated이면 재생성, 아니면 해당 지표 참조 조건만 제거
      const entryAllAutoR = !state.entry.groups?.length && state.entry.conditions.every(c => c.id.startsWith("auto_"));
      const exitAllAutoR = !state.exit.groups?.length && state.exit.conditions.every(c => c.id.startsWith("auto_"));

      if (entryAllAutoR && exitAllAutoR) {
        const auto = generateAutoConditions(remainingIndicators);
        return {
          ...state,
          indicators: remainingIndicators,
          entry: { ...state.entry, conditions: auto.entry },
          exit: { ...state.exit, conditions: auto.exit },
        };
      }

      return {
        ...state,
        indicators: remainingIndicators,
        entry: filterConditionsDeep(state.entry, usesOtherAlias),
        trading: filterConditionsDeep(normalizeTradingGroup(state.trading), usesOtherAlias),
        exit: filterConditionsDeep(state.exit, usesOtherAlias),
      };
    }

    case "SET_ENTRY_GROUP":
      return { ...state, entry: action.payload };

    case "SET_TRADING_GROUP":
      return { ...state, trading: stripNestedStageActions(action.payload) };

    case "SET_EXIT_GROUP":
      return { ...state, exit: action.payload };

    case "ADD_ENTRY_CONDITION":
      return {
        ...state,
        entry: {
          ...state.entry,
          conditions: [...state.entry.conditions, action.payload],
        },
      };

    case "UPDATE_ENTRY_CONDITION":
      return {
        ...state,
        entry: {
          ...state.entry,
          conditions: state.entry.conditions.map((c) =>
            c.id === action.payload.id ? applyConditionUpdate(c, action.payload.updates) : c
          ),
        },
      };

    case "REMOVE_ENTRY_CONDITION":
      return {
        ...state,
        entry: {
          ...state.entry,
          conditions: state.entry.conditions.filter((c) => c.id !== action.payload),
        },
      };

    case "REORDER_ENTRY_CONDITIONS":
      return {
        ...state,
        entry: {
          ...state.entry,
          conditions: action.payload,
        },
      };

    case "SET_ENTRY_LOGIC":
      return {
        ...state,
        entry: { ...state.entry, logic: action.payload },
      };

    case "ADD_TRADING_CONDITION":
      return {
        ...state,
        trading: {
          ...normalizeTradingGroup(state.trading),
          conditions: [...normalizeTradingGroup(state.trading).conditions, action.payload],
        },
      };

    case "UPDATE_TRADING_CONDITION":
      return {
        ...state,
        trading: {
          ...normalizeTradingGroup(state.trading),
          conditions: normalizeTradingGroup(state.trading).conditions.map((c) =>
            c.id === action.payload.id ? applyConditionUpdate(c, action.payload.updates) : c
          ),
        },
      };

    case "REMOVE_TRADING_CONDITION":
      return {
        ...state,
        trading: {
          ...normalizeTradingGroup(state.trading),
          conditions: normalizeTradingGroup(state.trading).conditions.filter((c) => c.id !== action.payload),
        },
      };

    case "REORDER_TRADING_CONDITIONS":
      return {
        ...state,
        trading: {
          ...normalizeTradingGroup(state.trading),
          conditions: action.payload,
        },
      };

    case "SET_TRADING_LOGIC":
      return {
        ...state,
        trading: { ...normalizeTradingGroup(state.trading), logic: action.payload },
      };

    case "ADD_EXIT_CONDITION":
      return {
        ...state,
        exit: {
          ...state.exit,
          conditions: [...state.exit.conditions, action.payload],
        },
      };

    case "UPDATE_EXIT_CONDITION":
      return {
        ...state,
        exit: {
          ...state.exit,
          conditions: state.exit.conditions.map((c) =>
            c.id === action.payload.id ? applyConditionUpdate(c, action.payload.updates) : c
          ),
        },
      };

    case "REMOVE_EXIT_CONDITION":
      return {
        ...state,
        exit: {
          ...state.exit,
          conditions: state.exit.conditions.filter((c) => c.id !== action.payload),
        },
      };

    case "REORDER_EXIT_CONDITIONS":
      return {
        ...state,
        exit: {
          ...state.exit,
          conditions: action.payload,
        },
      };

    case "SET_EXIT_LOGIC":
      return {
        ...state,
        exit: { ...state.exit, logic: action.payload },
      };

    case "SET_POSITION_SIZING":
      return {
        ...state,
        positionSizing: {
          ...mergePositionSizing(state.positionSizing),
          ...action.payload,
        },
      };
    case "SET_GRAPH_TRIGGERS":
      return {
        ...state,
        algorithm: {
          ...state.algorithm,
          graph: updateGraphTriggers(state.algorithm.graph, action.payload),
        },
      };
    case "SET_MAX_POSITION_SIZE":
      return { ...state, maxPositionSize: action.payload };

    case "SET_STRATEGY_ORDER": {
      // 시장가(기본)는 키를 만들지 않는다 — 기존 전략 YAML 은 바이트 그대로다.
      const { strategyOrder: _previous, ...rest } = state;
      return action.payload ? { ...rest, strategyOrder: action.payload } : rest;
    }

    case "SET_WATCH_BOT": {
      const { signalTimeframe: _previous, ...rest } = state;
      const signalTimeframe = action.payload?.signal_timeframe;
      return { ...rest, watchBot: action.payload, ...(signalTimeframe ? { signalTimeframe } : {}) };
    }

    case "SET_RISK":
      return {
        ...state,
        risk: { ...state.risk, ...action.payload },
      };

    case "AUTO_GENERATE_CONDITIONS":
      return {
        ...state,
        entry: {
          ...state.entry,
          conditions: action.payload.entry,
        },
        exit: {
          ...state.exit,
          conditions: action.payload.exit,
        },
      };

    case "LOAD_STATE": {
      const loaded = action.payload;
      const seenIds = new Set<string>();
      const fixedIndicators = loaded.indicators.map((ind) => {
        if (seenIds.has(ind.id)) {
          return { ...ind, id: `${ind.indicatorId}_${Date.now()}_${Math.random().toString(36).substr(2, 5)}` };
        }
        seenIds.add(ind.id);
        return ind;
      });

      return {
        ...loaded,
        indicators: fixedIndicators,
        trading: normalizeTradingGroup(loaded.trading),
        risk: mergeRiskManagement(loaded.risk),
        positionSizing: mergePositionSizing(loaded.positionSizing),
        algorithm: ensureAlgorithmState(
          {
            metadata: loaded.metadata,
            indicators: fixedIndicators,
            entry: loaded.entry,
            trading: normalizeTradingGroup(loaded.trading),
            exit: loaded.exit,
            risk: mergeRiskManagement(loaded.risk),
          },
          loaded.algorithm,
        ),
      };
    }

    case "RESET":
      return INITIAL_STATE;

    default:
      return state;
  }
}

// ============================================================
// Hook
// ============================================================

export function useStrategyBuilder(initialState?: BuilderState, onRiskNotice?: (message: string, warning: boolean) => void) {
  const [state, dispatch] = useReducer(
    builderReducer,
    initialState
      ? {
          ...initialState,
          risk: mergeRiskManagement(initialState.risk),
          positionSizing: mergePositionSizing(initialState.positionSizing),
          trading: normalizeTradingGroup(initialState.trading),
          algorithm: ensureAlgorithmState(
            {
              metadata: initialState.metadata,
              indicators: initialState.indicators,
              entry: initialState.entry,
              trading: normalizeTradingGroup(initialState.trading),
              exit: initialState.exit,
              risk: mergeRiskManagement(initialState.risk),
            },
            initialState.algorithm,
          ),
        }
      : INITIAL_STATE,
  );

  // ============================================================
  // Metadata Actions
  // ============================================================

  const setMetadata = useCallback((updates: Partial<BuilderMetadata>) => {
    dispatch({ type: "SET_METADATA", payload: updates });
  }, []);

  // ============================================================
  // Indicator Actions
  // ============================================================

  const addIndicator = useCallback((indicator: BuilderIndicator) => {
    dispatch({ type: "ADD_INDICATOR", payload: indicator });
  }, []);

  /** 지표 추가 + 진입/청산 조건 자동 재생성 (조건이 비어있거나 모두 auto인 경우) */
  const addIndicatorWithAutoConditions = useCallback((indicator: BuilderIndicator) => {
    dispatch({ type: "ADD_INDICATOR_WITH_AUTO", payload: indicator });
  }, []);

  const updateIndicator = useCallback(
    (id: string, updates: Partial<BuilderIndicator>) => {
      dispatch({ type: "UPDATE_INDICATOR", payload: { id, updates } });
    },
    []
  );

  const removeIndicator = useCallback((id: string) => {
    dispatch({ type: "REMOVE_INDICATOR", payload: id });
  }, []);

  // ============================================================
  // Entry Condition Actions
  // ============================================================

  const addEntryCondition = useCallback((condition: BuilderCondition) => {
    dispatch({ type: "ADD_ENTRY_CONDITION", payload: condition });
  }, []);

  const updateEntryCondition = useCallback(
    (id: string, updates: Partial<BuilderCondition>) => {
      dispatch({ type: "UPDATE_ENTRY_CONDITION", payload: { id, updates } });
    },
    []
  );

  const removeEntryCondition = useCallback((id: string) => {
    dispatch({ type: "REMOVE_ENTRY_CONDITION", payload: id });
  }, []);

  const setEntryGroup = useCallback((group: BuilderConditionGroup) => {
    dispatch({ type: "SET_ENTRY_GROUP", payload: group });
  }, []);

  const setTradingGroup = useCallback((group: BuilderConditionGroup) => {
    dispatch({ type: "SET_TRADING_GROUP", payload: group });
  }, []);

  const setExitGroup = useCallback((group: BuilderConditionGroup) => {
    dispatch({ type: "SET_EXIT_GROUP", payload: group });
  }, []);

  const setEntryLogic = useCallback((logic: "AND" | "OR") => {
    dispatch({ type: "SET_ENTRY_LOGIC", payload: logic });
  }, []);

  const reorderEntryConditions = useCallback((conditions: BuilderCondition[]) => {
    dispatch({ type: "REORDER_ENTRY_CONDITIONS", payload: conditions });
  }, []);

  // ============================================================
  // Trading Stage Condition Actions
  // ============================================================

  const addTradingCondition = useCallback((condition: BuilderCondition) => {
    dispatch({ type: "ADD_TRADING_CONDITION", payload: condition });
  }, []);

  const updateTradingCondition = useCallback(
    (id: string, updates: Partial<BuilderCondition>) => {
      dispatch({ type: "UPDATE_TRADING_CONDITION", payload: { id, updates } });
    },
    []
  );

  const removeTradingCondition = useCallback((id: string) => {
    dispatch({ type: "REMOVE_TRADING_CONDITION", payload: id });
  }, []);

  const setTradingLogic = useCallback((logic: "AND" | "OR") => {
    dispatch({ type: "SET_TRADING_LOGIC", payload: logic });
  }, []);

  const reorderTradingConditions = useCallback((conditions: BuilderCondition[]) => {
    dispatch({ type: "REORDER_TRADING_CONDITIONS", payload: conditions });
  }, []);

  // ============================================================
  // Exit Condition Actions
  // ============================================================

  const addExitCondition = useCallback((condition: BuilderCondition) => {
    dispatch({ type: "ADD_EXIT_CONDITION", payload: condition });
  }, []);

  const updateExitCondition = useCallback(
    (id: string, updates: Partial<BuilderCondition>) => {
      dispatch({ type: "UPDATE_EXIT_CONDITION", payload: { id, updates } });
    },
    []
  );

  const removeExitCondition = useCallback((id: string) => {
    dispatch({ type: "REMOVE_EXIT_CONDITION", payload: id });
  }, []);

  const setExitLogic = useCallback((logic: "AND" | "OR") => {
    dispatch({ type: "SET_EXIT_LOGIC", payload: logic });
  }, []);

  const reorderExitConditions = useCallback((conditions: BuilderCondition[]) => {
    dispatch({ type: "REORDER_EXIT_CONDITIONS", payload: conditions });
  }, []);

  // ============================================================
  // Risk Management Actions
  // ============================================================

  const setRisk = useCallback((updates: Partial<RiskManagement>) => {
    dispatch({ type: "SET_RISK", payload: updates });
  }, []);

  const setPositionSizing = useCallback((updates: Partial<PositionSizing>) => {
    dispatch({ type: "SET_POSITION_SIZING", payload: updates });
  }, []);

  const setStrategyOrder = useCallback((value: StrategyOrderConfig | undefined) => {
    dispatch({ type: "SET_STRATEGY_ORDER", payload: value });
  }, []);

  const setMaxPositionSize = useCallback((value: number | undefined) => {
    dispatch({ type: "SET_MAX_POSITION_SIZE", payload: value });
  }, []);

  const setWatchBot = useCallback((value: KisStrategyFile["watch_bot"]) => {
    dispatch({ type: "SET_WATCH_BOT", payload: value });
  }, []);

  const setGraphTriggers = useCallback((triggers: BuilderGraphTrigger[]) => {
    dispatch({ type: "SET_GRAPH_TRIGGERS", payload: triggers });
  }, []);

  // ============================================================
  // State Actions
  // ============================================================

  const loadState = useCallback((newState: BuilderState) => {
    dispatch({ type: "LOAD_STATE", payload: newState });
  }, [onRiskNotice]);

  const reset = useCallback(() => {
    dispatch({ type: "RESET" });
  }, []);

  // ============================================================
  // YAML Conversion
  // ============================================================

  const toYaml = useMemo((): YamlStrategy => buildYamlStrategy(state), [state]);

  const toYamlString = useMemo((): string => {
    return serializeYamlStrategy(toYaml);
  }, [toYaml]);

  // ============================================================
  // Validation
  // ============================================================

  // 실제 출력될 risk(꺼진 블록의 가져온 값 포함)로 검사 — 저장·내보내기 공통.
  const riskErrors = useMemo(() => riskManagementErrors(state.risk, toYaml.risk), [state.risk, toYaml]);

  const orderErrors = useMemo(() => strategyOrderErrors(state.strategyOrder), [state.strategyOrder]);

  const validationErrors = useMemo((): string[] => {
    const errors: string[] = [];
    if (!state.metadata.name.trim()) {
      errors.push("전략 이름을 입력하세요");
    }
    // BD-15: 지표 없이 가격·숫자만 비교하는 전략도 실행 엔진이 받는다(Rust validate 는 지표를 요구하지 않음).
    if (!hasAnyCondition(state.entry)) {
      errors.push("진입 조건을 추가하세요");
    }
    if (!hasAnyCondition(state.exit)) {
      errors.push("청산 조건을 추가하세요");
    }
    errors.push(...riskErrors, ...orderErrors);
    return [...errors, ...movingAverageValidationErrors(state)];
  }, [orderErrors, riskErrors, state]);

  const isValid = validationErrors.length === 0;

  // ============================================================
  // Helper: Create Indicator with Defaults
  // ============================================================

  const createIndicator = useCallback(
    (indicatorId: string, customAlias?: string): BuilderIndicator | null => {
      const def = getIndicatorById(indicatorId);
      if (!def) return null;

      const defaultParams: Record<string, number | string> = {};
      def.params.forEach((p) => {
        defaultParams[p.name] = p.default;
      });

      const existingCount = state.indicators.filter((i) => i.indicatorId === indicatorId).length;
      const existingAliases = new Set(state.indicators.map((i) => i.alias));

      // alias는 항상 안전한 내부 식별자로 자동 생성 (사용자 입력 무관)
      const baseAlias = `${indicatorId}_${existingCount + 1}`;
      const resolveAlias = (base: string): string => {
        if (!existingAliases.has(base)) return base;
        let n = 2;
        while (existingAliases.has(`${base}_${n}`)) n++;
        return `${base}_${n}`;
      };
      const alias = resolveAlias(baseAlias);
      // customAlias는 displayName으로 사용 (표시용)
      const displayName = customAlias !== alias ? customAlias : undefined;

      // 고유 ID 생성: timestamp + random string (중복 방지)
      const uniqueId = `${indicatorId}_${Date.now()}_${Math.random().toString(36).substr(2, 5)}`;

      return {
        id: uniqueId,
        indicatorId,
        alias,
        ...(displayName ? { displayName } : {}),
        ...(["beta", "alpha"].includes(indicatorId) ? { benchmarkTarget: "auto" as const } : {}),
        params: defaultParams,
        output: def.defaultOutput,
      };
    },
    [state.indicators]
  );

  // ============================================================
  // Return
  // ============================================================

  return {
    state,
    // Metadata
    setMetadata,
    // Indicators
    addIndicator,
    addIndicatorWithAutoConditions,
    updateIndicator,
    removeIndicator,
    createIndicator,
    // Entry Conditions
    addEntryCondition,
    updateEntryCondition,
    removeEntryCondition,
    reorderEntryConditions,
    setEntryLogic,
    setEntryGroup,
    setTradingGroup,
    setExitGroup,
    // Trading Stage Conditions
    addTradingCondition,
    updateTradingCondition,
    removeTradingCondition,
    reorderTradingConditions,
    setTradingLogic,
    // Exit Conditions
    addExitCondition,
    updateExitCondition,
    removeExitCondition,
    reorderExitConditions,
    setExitLogic,
    // Risk
    setRisk,
    setPositionSizing,
    setMaxPositionSize,
    setStrategyOrder,
    setWatchBot,
    setGraphTriggers,
    // State
    loadState,
    reset,
    // YAML
    toYaml,
    riskErrors,
    orderErrors,
    toYamlString,
    executableLegacy: {
      indicators: state.indicators,
      entry: state.entry,
      trading: normalizeTradingGroup(state.trading),
      exit: state.exit,
      risk: state.risk,
      warnings: [],
      usesGraphIndicators: false,
      usesGraphEntry: false,
      usesGraphTrading: false,
      usesGraphExit: false,
    },
    // Validation
    isValid,
    validationErrors,
  };
}

export type UseStrategyBuilderReturn = ReturnType<typeof useStrategyBuilder>;
