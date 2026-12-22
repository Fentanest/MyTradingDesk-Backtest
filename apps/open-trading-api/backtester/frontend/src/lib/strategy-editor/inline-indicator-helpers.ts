import type {
  BuilderCondition,
  BuilderConditionGroup,
  BuilderIndicator,
  ConditionOperand,
} from "@/generated/frontend-shared/strategy/builder-types";
import { getIndicatorById } from "@/generated/frontend-shared/strategy/constants";

export interface InlineIndicatorPreset {
  indicatorId: string;
  params?: Record<string, number>;
}

const MOVING_AVERAGE_IDS: readonly string[] = [
  "sma",
  "ema",
  "dema",
  "tema",
  "hma",
  "kama",
  "wma",
];

const OSCILLATOR_BOUND_IDS: readonly string[] = ["rsi", "mfi"];

const BAND_IDS: readonly string[] = ["bollinger", "keltner", "donchian"];

/**
 * Finds the first existing indicator matching a preset's indicator id and, when
 * given, all of its preset params. Presets without params (e.g. macd, bollinger)
 * match on indicator id alone.
 */
export function findMatchingPresetIndicator(
  indicators: readonly BuilderIndicator[],
  preset: InlineIndicatorPreset,
): BuilderIndicator | undefined {
  return indicators.find((indicator) => {
    if (indicator.indicatorId !== preset.indicatorId) return false;
    if (!preset.params) return true;
    return Object.entries(preset.params).every(
      ([key, value]) => Number(indicator.params?.[key]) === value,
    );
  });
}

function conditionUsesIndicator(condition: BuilderCondition, alias: string): boolean {
  return (
    condition.left?.indicatorAlias === alias ||
    condition.right?.indicatorAlias === alias ||
    condition.low?.indicatorAlias === alias ||
    condition.high?.indicatorAlias === alias ||
    condition.candlestickAlias === alias
  );
}

/** Recursively finds condition ids referencing an indicator alias in a group tree. */
export function findConditionIdsUsingIndicator(
  group: BuilderConditionGroup | undefined,
  alias: string,
): string[] {
  if (!group) return [];
  const ids: string[] = [];
  for (const condition of group.conditions ?? []) {
    if (conditionUsesIndicator(condition, alias)) ids.push(condition.id);
  }
  for (const child of group.groups ?? []) {
    ids.push(...findConditionIdsUsingIndicator(child, alias));
  }
  return ids;
}

/** Counts condition references to an alias across strategy stage groups. */
export function countIndicatorUsageAcrossGroups(
  groups: readonly (BuilderConditionGroup | undefined)[],
  alias: string,
): number {
  return groups.reduce(
    (total, group) => total + findConditionIdsUsingIndicator(group, alias).length,
    0,
  );
}

/**
 * True only for the untouched default condition card (`close > 0`) that the
 * editor seeds so a first quick indicator click can replace it in place.
 */
export function isPlaceholderCloseGtZeroCondition(condition: BuilderCondition): boolean {
  if (condition.isCandlestick) return false;
  if (condition.negate) return false;
  if (condition.temporal) return false;
  if (condition.slopeBars) return false;
  if (condition.compareOperation) return false;
  if (condition.left.type !== "price" || condition.left.priceField !== "close") return false;
  if (condition.operator !== "greater_than") return false;
  if (condition.right.type !== "value" || Number(condition.right.value) !== 0) return false;
  if (condition.candleScope) {
    const scope = condition.candleScope;
    if (
      !(
        scope.seriesTarget === "self" &&
        scope.timeframe === "context" &&
        scope.reference === "last_closed"
      )
    ) {
      return false;
    }
  }
  return true;
}

function indicatorOperand(indicator: BuilderIndicator, output: string): ConditionOperand {
  return {
    type: "indicator",
    indicatorAlias: indicator.alias,
    indicatorOutput: output,
  };
}

/** Builds a natural default condition for an indicator and strategy stage. */
export function buildConditionForIndicator(
  indicator: BuilderIndicator,
  stage: "entry" | "trading" | "exit" = "entry",
  allIndicators: readonly BuilderIndicator[] = [],
): BuilderCondition {
  void allIndicators;
  const id = `cond_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`;
  const isExit = stage === "exit";

  if (MOVING_AVERAGE_IDS.includes(indicator.indicatorId)) {
    return {
      id,
      left: { type: "price", priceField: "close" },
      operator: isExit ? "less_than" : "greater_than",
      right: indicatorOperand(indicator, "value"),
    };
  }

  if (OSCILLATOR_BOUND_IDS.includes(indicator.indicatorId)) {
    return {
      id,
      left: indicatorOperand(indicator, "value"),
      operator: isExit ? "greater_than" : "less_than",
      right: { type: "value", value: isExit ? 70 : 30 },
    };
  }

  if (indicator.indicatorId === "macd") {
    return {
      id,
      left: indicatorOperand(indicator, "value"),
      operator: isExit ? "cross_below" : "cross_above",
      right: indicatorOperand(indicator, "signal"),
    };
  }

  if (BAND_IDS.includes(indicator.indicatorId)) {
    return {
      id,
      left: { type: "price", priceField: "close" },
      operator: isExit ? "greater_than" : "less_than",
      right: indicatorOperand(indicator, isExit ? "upper" : "lower"),
    };
  }

  const def = getIndicatorById(indicator.indicatorId);
  const output =
    indicator.output ||
    def?.defaultOutput ||
    def?.outputs[0]?.id ||
    "value";
  return {
    id,
    left: indicatorOperand(indicator, output),
    operator: "greater_than",
    right: { type: "value", value: 0 },
  };
}
