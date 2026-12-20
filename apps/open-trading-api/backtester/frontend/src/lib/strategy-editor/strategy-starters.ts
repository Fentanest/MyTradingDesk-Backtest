import {
  DEFAULT_POSITION_SIZING,
  DEFAULT_RISK_MANAGEMENT,
  type BuilderCondition,
  type BuilderConditionGroup,
  type BuilderIndicator,
  type BuilderState,
  type ConditionOperand,
  type ConditionOperator,
} from "@/generated/frontend-shared/strategy/builder-types";
import { createInitialAlgorithmState } from "@/generated/frontend-shared/strategy/algorithmGraph";
import { generateStrategySlug } from "./intent-summary";

export type StarterKind = "trend" | "mean_reversion" | "volatility_trailing" | "blank" | "pullback";

export interface StarterCard {
  kind: StarterKind;
  title: string;
  description: string;
  badge: string;
}

export const STARTER_CARDS: readonly StarterCard[] = [
  {
    kind: "trend",
    title: "단기선이 장기선을 넘으면 매수",
    description: "5일선이 20일선을 위로 넘으면 매수하고 아래로 넘으면 매도합니다.",
    badge: "골든크로스",
  },
  {
    kind: "pullback",
    title: "오르던 주가가 20일선까지 쉬면 매수",
    description: "20일선이 60일선 위인 흐름에서 20일선을 되찾으면 매수합니다.",
    badge: "눌림목 매수",
  },
  {
    kind: "volatility_trailing",
    title: "20일 최고가를 넘으면 매수",
    description: "최근 20봉 고점을 돌파하면 매수하고 손절·익절·추적 청산으로 보호합니다.",
    badge: "신고가 돌파",
  },
  {
    kind: "mean_reversion",
    title: "많이 빠진 뒤 되돌 때 매수",
    description: "RSI가 30 아래에서 다시 올라서면 매수하고 70 아래로 내려오면 청산합니다.",
    badge: "과매도 반등",
  },
  {
    kind: "blank",
    title: "처음부터 직접 만들기",
    description: "지표와 조건을 직접 추가해 내 전략을 만듭니다.",
    badge: "빈 전략",
  },
];

const condition = (
  id: string,
  left: ConditionOperand,
  operator: ConditionOperator,
  right: ConditionOperand,
): BuilderCondition => ({ id, left, operator, right });

const group = (logic: "AND" | "OR", conditions: BuilderCondition[]): BuilderConditionGroup => ({ logic, conditions });

function indicator(
  id: string,
  indicatorId: string,
  alias: string,
  params: Record<string, number | string>,
  output = "value",
): BuilderIndicator {
  return { id, indicatorId, alias, params, output };
}

function buildState(params: {
  name: string;
  description: string;
  category: string;
  existingIds: string[];
  indicators: BuilderIndicator[];
  entry: BuilderConditionGroup;
  exit: BuilderConditionGroup;
  risk?: BuilderState["risk"];
}): BuilderState {
  const id = generateStrategySlug(params.name, params.existingIds);
  const metadata = {
    id,
    name: params.name,
    description: params.description,
    category: params.category,
    tags: [] as string[],
    author: "user",
  };
  const risk = params.risk ?? structuredClone(DEFAULT_RISK_MANAGEMENT);
  const seed = {
    metadata,
    indicators: params.indicators,
    entry: params.entry,
    trading: group("AND", []),
    exit: params.exit,
    risk,
  };
  return {
    metadata,
    indicators: params.indicators,
    entry: params.entry,
    trading: group("AND", []),
    exit: params.exit,
    risk,
    positionSizing: structuredClone(DEFAULT_POSITION_SIZING),
    algorithm: createInitialAlgorithmState(seed),
  };
}

/** 새 전략 시작 카드 → 초기 `BuilderState`. */
export function buildStarterState(kind: StarterKind, existingIds: readonly string[] = []): BuilderState {
  const existing = [...existingIds];
  if (kind === "trend") {
    const indicators = [
      indicator("sma_fast_1", "sma", "sma_fast", { period: 5, source: "close" }),
      indicator("sma_slow_1", "sma", "sma_slow", { period: 20, source: "close" }),
    ];
    return buildState({
      name: "이동평균 추세 돌파",
      description: "5일선이 20일선을 상향돌파하면 매수하고 하향돌파하면 매도합니다.",
      category: "trend",
      existingIds: existing,
      indicators,
      entry: group("AND", [
        condition(
          "entry_golden_cross",
          { type: "indicator", indicatorAlias: "sma_fast", indicatorOutput: "value" },
          "cross_above",
          { type: "indicator", indicatorAlias: "sma_slow", indicatorOutput: "value" },
        ),
      ]),
      exit: group("AND", [
        condition(
          "exit_dead_cross",
          { type: "indicator", indicatorAlias: "sma_fast", indicatorOutput: "value" },
          "cross_below",
          { type: "indicator", indicatorAlias: "sma_slow", indicatorOutput: "value" },
        ),
      ]),
    });
  }
  if (kind === "pullback") {
    const indicators = [
      indicator("sma_20_1", "sma", "sma_mid", { period: 20, source: "close" }),
      indicator("sma_60_1", "sma", "sma_long", { period: 60, source: "close" }),
    ];
    return buildState({
      name: "눌림목 매수 전략",
      description: "20일선이 60일선 위인 상승 흐름에서 주가가 20일선을 다시 위로 넘으면 매수합니다.",
      category: "trend",
      existingIds: existing,
      indicators,
      entry: group("AND", [
        condition(
          "entry_uptrend",
          { type: "indicator", indicatorAlias: "sma_mid", indicatorOutput: "value" },
          "greater_than",
          { type: "indicator", indicatorAlias: "sma_long", indicatorOutput: "value" },
        ),
        condition(
          "entry_pullback_reclaim",
          { type: "price", priceField: "close" },
          "cross_above",
          { type: "indicator", indicatorAlias: "sma_mid", indicatorOutput: "value" },
        ),
      ]),
      exit: group("AND", [
        condition(
          "exit_pullback_break",
          { type: "price", priceField: "close" },
          "cross_below",
          { type: "indicator", indicatorAlias: "sma_mid", indicatorOutput: "value" },
        ),
      ]),
    });
  }
  if (kind === "mean_reversion") {
    const indicators = [
      indicator("rsi_1", "rsi", "rsi_1", { period: 14, source: "close" }),
    ];
    return buildState({
      name: "과매도 반등 전략",
      description: "RSI가 30 아래에서 다시 올라서면 매수하고 70 아래로 내려오면 청산합니다.",
      category: "mean_reversion",
      existingIds: existing,
      indicators,
      entry: group("AND", [
        condition(
          "entry_rsi_rebound",
          { type: "indicator", indicatorAlias: "rsi_1", indicatorOutput: "value" },
          "cross_above",
          { type: "value", value: 30 },
        ),
      ]),
      exit: group("AND", [
        condition(
          "exit_rsi_fade",
          { type: "indicator", indicatorAlias: "rsi_1", indicatorOutput: "value" },
          "cross_below",
          { type: "value", value: 70 },
        ),
      ]),
    });
  }
  if (kind === "volatility_trailing") {
    const indicators = [
      indicator("recent_high_1", "highest_high", "recent_high", { lookback_bars: 20, offset_bars: 1 }),
    ];
    const risk = structuredClone(DEFAULT_RISK_MANAGEMENT);
    risk.stopLoss = { ...risk.stopLoss, enabled: true, percent: 4 };
    risk.takeProfit = { ...risk.takeProfit, enabled: true, percent: 10 };
    risk.trailingStop = { ...risk.trailingStop, enabled: true, percent: 5 };
    return buildState({
      name: "변동성 돌파 트레일링",
      description: "최근 20봉 고점을 상향돌파하면 매수하고 손절·익절·고점 추적 청산으로 보호합니다.",
      category: "volatility",
      existingIds: existing,
      indicators,
      entry: group("AND", [
        condition(
          "entry_high_breakout",
          { type: "price", priceField: "close" },
          "cross_above",
          { type: "indicator", indicatorAlias: "recent_high", indicatorOutput: "value" },
        ),
      ]),
      exit: group("AND", []),
      risk,
    });
  }
  return buildState({
    name: "새 전략",
    description: "직접 만든 전략입니다",
    category: "custom",
    existingIds: existing,
    indicators: [],
    entry: group("AND", []),
    exit: group("AND", []),
  });
}
