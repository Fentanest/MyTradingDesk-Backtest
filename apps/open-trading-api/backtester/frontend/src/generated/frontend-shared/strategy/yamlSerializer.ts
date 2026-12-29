import { resolveParamRef } from "./resolveParamRef";
import yaml from "js-yaml";
import { canonicalizeHhmm, isValidOrEmptyHhmm, normalizeDocument, operator_normalization } from "./yamlNormalization";
import type { KisStrategyFile, ParamValue } from "./file-types";

import type {
  BuilderCondition,
  BuilderConditionGroup,
  BuilderState,
  YamlCondition,
  YamlConditionGroup,
  YamlIndicator,
  YamlStrategy,
  YamlCandlestick,
  PositionSizing,
  YamlPositionSizing,
  YamlVolatilityTarget,
  RiskManagement,
} from "./builder-types";
import { DEFAULT_RISK_MANAGEMENT } from "./builder-types";
import { CANDLESTICK_IDS } from "./constants";
import { groupHasContent } from "./condition-group";
import { serializeConditionExtras } from "./condition-metadata";

function serializeParamValue(value: ParamValue): ParamValue {
  if (typeof value === "number") {
    return value;
  }
  return value;
}

function convertConditionToYaml(
  condition: BuilderCondition,
  candlestickAliases: Set<string>,
): YamlCondition {
  const left = condition.left;
  const right = condition.right;

  if (condition.isCandlestick && condition.candlestickAlias) {
    return {
      candlestick: condition.candlestickAlias,
      signal: condition.candlestickSignal || "detected",
      ...serializeConditionScope(condition),
      ...serializeConditionExtras(condition),
    };
  }

  if (
    left.type === "indicator" &&
    left.indicatorAlias &&
    candlestickAliases.has(left.indicatorAlias)
  ) {
    let signal: "bullish" | "bearish" | "detected" = "detected";
    if (right.type === "value" && right.value !== undefined) {
      if (condition.operator === "greater_than" && right.value === 0) {
        signal = "bullish";
      } else if (condition.operator === "less_than" && right.value === 0) {
        signal = "bearish";
      }
    }
    return {
      candlestick: left.indicatorAlias,
      signal,
      ...serializeConditionScope(condition),
      ...serializeConditionExtras(condition),
    };
  }

  let indicatorName = "";
  let compareTo: string | number | boolean = 0;
  let output: string | undefined = left.indicatorOutput !== "value" ? left.indicatorOutput : undefined;
  let compareOutput: string | undefined = right.indicatorOutput !== "value" ? right.indicatorOutput : undefined;

  if (left.type === "value") {
    indicatorName = String(left.value ?? "");
  } else if (left.type === "indicator") {
    indicatorName = left.indicatorAlias || "";
    if (left.indicatorOutput !== undefined && left.indicatorOutput !== "value") {
      output = left.indicatorOutput;
    }
  } else if (left.type === "price") {
    indicatorName = left.priceField || "close";
  } else if (left.type === "fundamental") {
    // 테마 E §1.5: serialize as the `fund.<field>` token the backend resolves.
    indicatorName = `fund.${left.fundamentalField || "per"}`;
  } else if (left.type === "session") {
    indicatorName = `session.${left.sessionField || "high"}`;
  } else if (left.type === "event") {
    indicatorName = `event.${left.eventField || "side"}`;
  } else if (left.type === "calendar") {
    indicatorName = left.calendarField || "weekday";
  }

  if (right.type === "indicator") {
    compareTo = right.indicatorAlias || "";
    if (right.indicatorOutput !== undefined && right.indicatorOutput !== "value") {
      compareOutput = right.indicatorOutput;
    }
  } else if (right.type === "value") {
    compareTo = right.value ?? 0;
  } else if (right.type === "price") {
    compareTo = right.priceField || "close";
  } else if (right.type === "fundamental") {
    compareTo = `fund.${right.fundamentalField || "per"}`;
  } else if (right.type === "session") {
    compareTo = `session.${right.sessionField || "high"}`;
  } else if (right.type === "event") {
    compareTo = `event.${right.eventField || "side"}`;
  } else if (right.type === "calendar") {
    compareTo = right.calendarField || "weekday";
  }

  const operatorMap: Record<string, string> = {
    greater_than: "greater_than",
    less_than: "less_than",
    greater_equal: "greater_equal",
    less_equal: "less_equal",
    cross_above: "cross_above",
    cross_below: "cross_below",
    equals: "equals",
  };

  const operator = operator_normalization(condition.operator, "condition.operator");
  const isEmptyRightValue =
    right.type === "value" &&
    (right.value === undefined || (typeof right.value === "string" && right.value.trim() === ""));
  const rhs: Partial<YamlCondition> =
    operator === "rising" || operator === "falling"
      ? { lookback_bars: condition.lookbackBars }
      : operator === "between"
        ? {
            ...operandBound("compare_low", condition.low),
            ...operandBound("compare_high", condition.high),
          }
        : {
            ...(isEmptyRightValue ? {} : condition.rhsKey === "value" ? { value: compareTo } : { compare_to: compareTo }),
            compare_scalar: condition.compareScalar,
            compare_operation: condition.compareOperation,
          };

  return {
    indicator: indicatorName,
    operator,
    ...rhs,
    output,
    ...(operator === "between" || operator === "rising" || operator === "falling" ? {} : { compare_output: compareOutput }),
    ...serializeConditionScope(condition),
    ...serializeConditionExtras(condition),
  };
}

/** between 양끝 피연산자 → compare_low/compare_high(+_output). 우변과 같은 토큰 규칙. */
function operandBound(key: "compare_low" | "compare_high", operand: BuilderCondition["right"] | undefined): Partial<YamlCondition> {
  if (!operand) return {};
  if (operand.type === "value" && (operand.value === undefined || (typeof operand.value === "string" && operand.value.trim() === ""))) {
    return {};
  }
  let token: string | number | boolean = 0;
  if (operand.type === "indicator") token = operand.indicatorAlias || "";
  else if (operand.type === "value") token = operand.value ?? 0;
  else if (operand.type === "price") token = operand.priceField || "close";
  else if (operand.type === "fundamental") token = `fund.${operand.fundamentalField || "per"}`;
  else if (operand.type === "session") token = `session.${operand.sessionField || "high"}`;
  else if (operand.type === "event") token = `event.${operand.eventField || "side"}`;
  else if (operand.type === "calendar") token = operand.calendarField || "weekday";
  const output = operand.indicatorOutput !== "value" ? operand.indicatorOutput : undefined;
  return { [key]: token, ...(output !== undefined ? { [`${key}_output`]: output } : {}) };
}

function convertGroupToYaml(group: BuilderConditionGroup, candlestickAliases: Set<string>): YamlConditionGroup {
  return {
    logic: group.logic,
    ...(group.negate !== undefined ? { negate: group.negate } : {}),
    conditions: group.conditions.map((condition) => convertConditionToYaml(condition, candlestickAliases)),
    ...(group.groups !== undefined ? { groups: group.groups.map((child) => convertGroupToYaml(child, candlestickAliases)) } : {}),
  };
}

export function buildYamlStrategy(state: BuilderState): YamlStrategy {
  const indicatorItems = state.indicators.filter((indicator) => !CANDLESTICK_IDS.has(indicator.indicatorId));
  const candlestickItems = state.indicators.filter((indicator) => CANDLESTICK_IDS.has(indicator.indicatorId));

  const yamlIndicators: YamlIndicator[] = indicatorItems.map((indicator) => ({
    id: indicator.indicatorId,
    alias: indicator.alias,
    note: indicator.note,
    ...(indicator.displayName !== undefined ? { name: indicator.displayName } : {}),
    params: Object.fromEntries(
      Object.entries(indicator.params).map(([key, value]) => [key, serializeParamValue(value)]),
    ),
    output: indicator.output !== "value" ? indicator.output : undefined,
    ...(indicator.benchmarkTarget !== undefined || ["beta", "alpha"].includes(indicator.indicatorId)
      ? { benchmark_target: indicator.benchmarkTarget ?? "auto" }
      : {}),
  }));

  const yamlCandlesticks: YamlCandlestick[] = candlestickItems.map((indicator) => ({
    id: indicator.indicatorId,
    alias: indicator.alias,
  }));

  const candlestickAliases = new Set(candlestickItems.map((item) => item.alias));
  const graphEntrypoints = state.algorithm.graph.entrypoints;
  const graphNodes =
    state.algorithm.builderMode === "stage_builder"
      ? graphEntrypoints.map((entrypoint, index) => {
          const existing = state.algorithm.graph.nodes.find(
            (node) => node.kind === "trigger" && node.id === entrypoint.id,
          );
          return (
            existing || {
              id: entrypoint.id,
              kind: "trigger" as const,
              title: entrypoint.trigger,
              position: { x: 60, y: 90 + index * 110 },
              data: { mode: "trigger", trigger: entrypoint.trigger },
            }
          );
        })
      : state.algorithm.graph.nodes;
  const graphEdges =
    state.algorithm.builderMode === "stage_builder"
      ? []
      : state.algorithm.graph.edges;

  const result: YamlStrategy = {
    version: "1.2",
    watch_bot: serializeWatchBot(state.watchBot),
    metadata: {
      ...state.metadataExtras,
      name: state.metadata.name,
      description: state.metadata.description,
      author: state.metadata.author,
      tags: state.metadata.tags,
    },
    strategy: {
      id: state.metadata.id || state.metadata.name.toLowerCase().replace(/\s+/g, "_"),
      category: state.metadata.category,
      version: state.strategyVersion,
      builder_mode: state.algorithm.builderMode,
      position_sizing: serializePositionSizing(state.positionSizing),
      order: state.strategyOrder,
      param_groups:
        state.algorithm.paramGroups.length > 0
          ? state.paramGroupsAsMap
            ? Object.fromEntries(state.algorithm.paramGroups.map(({id, ...group}) => [id, group]))
            : state.algorithm.paramGroups
          : undefined,
      params:
        state.algorithm.runtimeParams.length > 0
          ? Object.fromEntries(
              state.algorithm.runtimeParams.map((param) => [
                param.name,
                {
                  default: param.defaultValue,
                  type: param.type,
                  options: param.options,
                  label: param.label,
                  title: param.title,
                  description: param.description,
                  runtime_input: param.runtimeInput,
                  group: param.groupId,
                  min: param.min,
                  max: param.max,
                  step: param.step,
                },
              ]),
            )
          : undefined,
      state:
        state.algorithm.stateVariables.length > 0 || state.stateScope !== undefined
          ? {
              scope: state.stateScope,
              variables: state.algorithm.stateVariables.map((variable) => ({
                id: variable.id,
                name: variable.name,
                value_type: variable.valueType,
                initial_value: variable.initialValue,
                scope: variable.scope,
              })),
            }
          : undefined,
      graph: {
        entry_trigger: graphEntrypoints[0]?.trigger || state.algorithm.graph.entryTrigger,
        entrypoints: graphEntrypoints,
        nodes: graphNodes,
        edges: graphEdges,
      },
      indicators: yamlIndicators,
      candlesticks: yamlCandlesticks.length > 0 ? yamlCandlesticks : undefined,
      entry: convertGroupToYaml(state.entry, candlestickAliases),
      trading:
        state.trading && groupHasContent(state.trading)
          ? convertGroupToYaml(state.trading, candlestickAliases)
          : undefined,
      exit: convertGroupToYaml(state.exit, candlestickAliases),
    },
    risk: {
      max_position_size: state.maxPositionSize,
      stop_loss: state.risk.stopLoss.enabled
        ? state.risk.stopLoss.basis === "atr"
          ? { enabled: true, basis: "atr" as const, atr_period: state.risk.stopLoss.atrPeriod ?? undefined, atr_multiplier: state.risk.stopLoss.atrMultiplier ?? undefined }
          : {
              enabled: true,
              percent: state.risk.stopLoss.percent,
              // 기본값(entry_pct)이면 키를 적지 않는다 — 기존 전략의 내보내기
              // 결과가 바이트 그대로 유지되어야 한다.
              ...(state.risk.stopLoss.basis === "equity_pct"
                ? { basis: "equity_pct" as const }
                : {}),
            }
        : undefined,
      take_profit: state.risk.takeProfit.enabled
        ? state.risk.takeProfit.basis === "atr"
          ? { enabled: true, basis: "atr" as const, atr_period: state.risk.takeProfit.atrPeriod ?? undefined, atr_multiplier: state.risk.takeProfit.atrMultiplier ?? undefined }
          : state.risk.takeProfit.basis === "r_multiple"
            ? { enabled: true, basis: "r_multiple" as const, r_multiple: state.risk.takeProfit.rMultiple ?? undefined }
            : { enabled: true, percent: state.risk.takeProfit.percent }
        : undefined,
      trailing_stop: state.risk.trailingStop.enabled
        ? {
            enabled: true,
            ...(state.risk.trailingStop.basis === "atr"
              ? { basis: "atr" as const, atr_period: state.risk.trailingStop.atrPeriod ?? undefined, atr_multiplier: state.risk.trailingStop.atrMultiplier ?? undefined }
              : { percent: state.risk.trailingStop.percent }),
            bull_percent: state.risk.trailingStop.bullPercent ?? undefined,
            activation_profit_pct: state.risk.trailingStop.activationProfitPct ?? undefined,
          }
        : undefined,
      break_even: state.risk.breakEven.enabled
        ? { enabled: true, percent: state.risk.breakEven.percent }
        : undefined,
      time_stop: state.risk.timeStop.enabled
        ? {
            enabled: true,
            force_exit_at_hhmm: canonicalizeHhmm(state.risk.timeStop.forceExitAtHhmm),
            max_bars: state.risk.timeStop.maxBars ?? undefined,
            max_days: state.risk.timeStop.maxDays ?? undefined,
          }
        : state.risk.timeStop.maxBars != null || state.risk.timeStop.maxDays != null
          ? {
              enabled: false,
              max_bars: state.risk.timeStop.maxBars ?? undefined,
              max_days: state.risk.timeStop.maxDays ?? undefined,
            }
          : undefined,
      entry_window: state.risk.entryWindow.enabled
        ? {
            enabled: true,
            allow_entry_after_hhmm: canonicalizeHhmm(state.risk.entryWindow.allowEntryAfterHhmm),
            allow_entry_before_hhmm: canonicalizeHhmm(state.risk.entryWindow.allowEntryBeforeHhmm),
            allow_overnight: state.risk.entryWindow.allowOvernight,
          }
        : undefined,
      profit_protect: state.risk.profitProtect.enabled
        ? {
            enabled: true,
            activation_profit_pct: state.risk.profitProtect.activationProfitPct,
            protect_profit_pct: state.risk.profitProtect.protectProfitPct,
          }
        : undefined,
      regime_guard: state.risk.regimeGuard.enabled
        ? {
            enabled: true,
            bull_floor: state.risk.regimeGuard.bullFloor,
            regime_lookback: state.risk.regimeGuard.regimeLookback,
            rsi_period: state.risk.regimeGuard.rsiPeriod,
            trend_period: state.risk.regimeGuard.trendPeriod,
            bull_sell_fraction: state.risk.regimeGuard.bullSellFraction ?? undefined,
          }
        : undefined,
      max_daily_buys_per_symbol: state.risk.maxDailyBuysPerSymbol ?? undefined,
      reentry_cooldown: state.risk.reentryCooldown
        ? {
            enabled: state.risk.reentryCooldown.enabled,
            bars: state.risk.reentryCooldown.bars ?? undefined,
            after: state.risk.reentryCooldown.after ?? undefined,
          }
        : undefined,
      max_scale_in_count: state.risk.maxScaleInCount ?? undefined,
      max_open_positions: state.risk.maxOpenPositions ?? undefined,
      daily_loss_limit_pct: state.risk.dailyLossLimitPct ?? undefined,
      max_drawdown_limit_pct: state.risk.maxDrawdownLimitPct ?? undefined,
      min_cash_reserve_pct: state.risk.minCashReservePct ?? undefined,
      volatility_target: serializeVolatilityTarget(state.risk.volatilityTarget),
    },
    ui: {
      ...state.uiExtras,
      canvas: {
        ...state.uiExtras?.canvas,
        ...state.algorithm.canvas,
        positions: Object.fromEntries(
          graphNodes.map((node) => [node.id, node.position]),
        ),
      },
    },
  };
  const rules = {
    stop_loss: { enabled: state.risk.stopLoss.enabled, percent: state.risk.stopLoss.percent, basis: state.risk.stopLoss.basis },
    take_profit: { enabled: state.risk.takeProfit.enabled, percent: state.risk.takeProfit.percent, basis: state.risk.takeProfit.basis },
    trailing_stop: { enabled: state.risk.trailingStop.enabled, percent: state.risk.trailingStop.percent, basis: state.risk.trailingStop.basis, bull_percent: state.risk.trailingStop.bullPercent, activation_profit_pct: state.risk.trailingStop.activationProfitPct },
    break_even: { enabled: state.risk.breakEven.enabled, percent: state.risk.breakEven.percent, basis: state.risk.breakEven.basis },
    time_stop: {
      enabled: state.risk.timeStop.enabled,
      force_exit_at_hhmm:
        !state.risk.timeStop.enabled && !isValidOrEmptyHhmm(state.risk.timeStop.forceExitAtHhmm)
          ? undefined
          : canonicalizeHhmm(state.risk.timeStop.forceExitAtHhmm),
    },
    entry_window: {
      enabled: state.risk.entryWindow.enabled,
      allow_entry_after_hhmm:
        !state.risk.entryWindow.enabled && !isValidOrEmptyHhmm(state.risk.entryWindow.allowEntryAfterHhmm)
          ? undefined
          : canonicalizeHhmm(state.risk.entryWindow.allowEntryAfterHhmm),
      allow_entry_before_hhmm:
        !state.risk.entryWindow.enabled && !isValidOrEmptyHhmm(state.risk.entryWindow.allowEntryBeforeHhmm)
          ? undefined
          : canonicalizeHhmm(state.risk.entryWindow.allowEntryBeforeHhmm),
      allow_overnight: state.risk.entryWindow.allowOvernight,
    },
    profit_protect: { enabled: state.risk.profitProtect.enabled, activation_profit_pct: state.risk.profitProtect.activationProfitPct, protect_profit_pct: state.risk.profitProtect.protectProfitPct },
    regime_guard: { enabled: state.risk.regimeGuard.enabled, bull_floor: state.risk.regimeGuard.bullFloor, regime_lookback: state.risk.regimeGuard.regimeLookback, rsi_period: state.risk.regimeGuard.rsiPeriod, trend_period: state.risk.regimeGuard.trendPeriod, bull_sell_fraction: state.risk.regimeGuard.bullSellFraction },
  };
  for (const [name, keys] of Object.entries(state.riskDeclaredKeys || {})) {
    const rule = rules[name as keyof typeof rules];
    // 가져온 문서가 적은 키(꺼진 블록 포함)를 다시 적되, 켜진 블록이 쓰는 키(예: 켠 뒤의 필수 값)는 잃지 않는다.
    // 빈 입력(NaN)은 기준 전환으로 숨겨진 필드를 포함해 riskDeclaredKeys 경로로 YAML에 복사하지 않는다.
    const declared =
      rule &&
      Object.fromEntries(
        Object.entries(rule).filter(
          ([key, value]) =>
            (keys.includes(key) || key === "enabled") &&
            value !== null &&
            value !== undefined &&
            !(typeof value === "number" && Number.isNaN(value)),
        ),
      );
    if (rule) Object.assign(result.risk, { [name]: { ...result.risk[name as keyof typeof rules], ...declared } });
  }
  return normalizeDocument(result as KisStrategyFile) as YamlStrategy;
}

/**
 * 전략 기본 진입 크기 → YAML.
 *
 * 금액이 있으면 `fixed_cash` 와 `basis: fixed_cash` 를 **함께** 적는다.
 * 두 엔진이 다른 필드를 보기 때문이 아니라, 한쪽만 적으면 나중에 어느 한
 * 엔진이 필드 하나를 못 읽게 됐을 때 조용히 다른 수량이 나오기 때문이다.
 */
function serializeWatchBot(watchBot: BuilderState["watchBot"]): BuilderState["watchBot"] {
  if (!watchBot) return undefined;
  const next: NonNullable<BuilderState["watchBot"]> = { ...watchBot };
  if (watchBot.time_window) {
    const rawTw = watchBot.time_window;
    const tw: Record<string, unknown> = {
      ...rawTw,
      allow_entry_after_hhmm: canonicalizeHhmm(rawTw.allow_entry_after_hhmm),
      allow_entry_before_hhmm: canonicalizeHhmm(rawTw.allow_entry_before_hhmm),
      force_exit_at_hhmm: canonicalizeHhmm(rawTw.force_exit_at_hhmm),
    };
    const cleanedTw = Object.fromEntries(Object.entries(tw).filter(([, value]) => value !== undefined));
    if (Object.keys(cleanedTw).length > 0) {
      next.time_window = cleanedTw as NonNullable<BuilderState["watchBot"]>["time_window"];
    } else {
      delete next.time_window;
    }
  }
  const cleanedWb = Object.fromEntries(Object.entries(next).filter(([, value]) => value !== undefined));
  return Object.keys(cleanedWb).length > 0 ? (cleanedWb as BuilderState["watchBot"]) : undefined;
}

/** 켜졌거나 꺼진 채 기본값과 다른 값을 가진 경우만 적는다 — 기본 상태의 내보내기는 바이트 그대로다. */
function serializeVolatilityTarget(vt?: RiskManagement["volatilityTarget"]): YamlVolatilityTarget | undefined {
  if (!vt) return undefined;
  const d = DEFAULT_RISK_MANAGEMENT.volatilityTarget;
  const changed = vt.targetAnnualPct !== d.targetAnnualPct || vt.lookbackBars !== d.lookbackBars || vt.maxScale !== d.maxScale;
  if (!vt.enabled && !changed) return undefined;
  return { enabled: vt.enabled, target_annual_pct: vt.targetAnnualPct, lookback_bars: vt.lookbackBars, max_scale: vt.maxScale };
}

function serializePositionSizing(
  sizing?: PositionSizing,
): YamlPositionSizing | undefined {
  if (!sizing?.enabled) {
    return undefined;
  }
  if (typeof sizing.fixedCash === "number" && sizing.fixedCash > 0) {
    return { basis: sizing.declaredBasis ?? "fixed_cash", value: sizing.declaredValue ?? sizing.fixedCash, fixed_cash: sizing.fixedCash };
  }
  if (!(sizing.value > 0)) {
    return undefined;
  }
  if (sizing.basis === "atr_risk") {
    return { basis: sizing.basis, value: sizing.value, atr_period: sizing.atrPeriod, atr_multiplier: sizing.atrMultiplier };
  }
  return { basis: sizing.basis, value: sizing.value };
}

function serializeConditionScope(condition: BuilderCondition): Partial<YamlCondition> {
  const scope = condition.candleScope;
  const action = condition.stageAction;
  const hasValidSizingValue =
    action &&
    ((typeof action.value === "number" && Number.isFinite(action.value)) ||
      (typeof action.value === "string" && action.value.trim() !== ""));
  return {
    ...(scope
      ? {
          series_target: scope.seriesTarget,
          series_timeframe: scope.timeframe,
          candle_reference: scope.reference,
          candle_offset_bars: resolveParamRef("strategy.entry.conditions[].candle_offset_bars", scope.offsetBars, [], { candleReference: scope.reference }).preserveOffset ? scope.offsetBars : undefined,
        }
      : {}),
    ...(action && action.type !== "none"
      ? {
          action: action.type,
          sizing_basis: action.sizingBasis,
          ...(hasValidSizingValue ? { sizing_value: action.value } : {}),
        }
      : {}),
  };
}

export function serializeYamlStrategy(yaml: YamlStrategy): string {
  const normalized = JSON.parse(
    JSON.stringify(yaml, (_key, value: unknown) => {
      if (value === undefined) {
        return undefined;
      }
      return value;
    }),
  ) as Record<string, unknown>;

  return yamlDump(normalized);
}

export function buildYamlString(state: BuilderState): string {
  return serializeYamlStrategy(buildYamlStrategy(state));
}

function yamlDump(value: Record<string, unknown>): string {
  return yaml.dump(value, {
    noRefs: true,
    lineWidth: 120,
    quotingType: "\"",
    forceQuotes: false,
    sortKeys: false,
  });
}
