import { resolveParamRef } from "./resolveParamRef";
import type { ParamValue } from "./file-types";
import type { BuilderConditionGroup, BuilderIndicator, BuilderState } from "./builder-types";
import { getIndicatorById } from "./constants";

type SeriesContext = Pick<BuilderState, "entry" | "trading" | "exit"> & {
  algorithm?: Pick<BuilderState["algorithm"], "graph">;
};
type ValidationSource = "builder_state" | "server_yaml";

// Counts for the current execution's eligible daily series only: graph node id,
// or indicator alias for server legacy YAML. Missing is unknown, never zero.
// The caller must discard counts when symbol/session/strategy/request changes.
export type DailyMovingAverageBarCounts = Readonly<Record<string, number | undefined>>;

export function dailyMovingAveragePeriodError(period: number, availableBars?: number): string | undefined {
  if (!Number.isSafeInteger(period) || period < 1) return "기간은 1 이상의 정수여야 합니다";
  if (availableBars === undefined) return undefined; // Save-time validation; execution is final.
  if (!Number.isSafeInteger(availableBars) || availableBars < 0) return "봉 수를 불러오지 못했습니다";
  return period > availableBars ? `봉 부족(확보 ${availableBars}봉)` : undefined;
}

// graph_runtime/model.rs::normalize_series_timeframe (context uses the base).
export function normalizeSeriesTimeframe(timeframe: unknown, baseTimeframe: string): string {
  const raw = typeof timeframe === "string" ? timeframe.trim().toLowerCase() : "";
  if (!raw || raw === "context") return baseTimeframe.trim().toLowerCase();
  if (["d", "daily", "day"].includes(raw)) return "1d";
  if (["w", "weekly", "week"].includes(raw)) return "1w";
  if (["m", "monthly", "month", "mo"].includes(raw)) return "1mo";
  if (["y", "yearly", "year"].includes(raw)) return "1y";
  return raw === "1h" ? "60m" : raw;
}

export function isDaily(timeframe: unknown, baseTimeframe: string): boolean {
  return normalizeSeriesTimeframe(timeframe, baseTimeframe) === "1d";
}

export function movingAveragePeriodMax(
  indicator: BuilderIndicator,
  state: SeriesContext,
  baseTimeframe = "1d",
  source: ValidationSource = "builder_state",
  availableBars?: DailyMovingAverageBarCounts,
): number | undefined {
  const def = getIndicatorById(indicator.indicatorId);
  const max = def?.params.find((param) => param.name === "period")?.max;
  if (def?.category !== "moving_average") return max;
  // Even stage-mode builder_state executes its graph. Server legacy
  // YAML transfers condition metadata onto indicators in the Rust planner.
  if (state.algorithm && source === "builder_state") {
    const nodes = state.algorithm.graph.nodes.filter((node) =>
      node.kind === "indicator" && node.data?.alias === indicator.alias);
    const dailyNodes = nodes.filter((node) => isDaily(node.data?.series_timeframe, baseTimeframe));
    if (!nodes.length) return isDaily("context", baseTimeframe) ? availableBars?.[indicator.alias] : max;
    if (!dailyNodes.length) return max;
    const counts = dailyNodes.map((node) => availableBars?.[node.id]);
    return counts.every((count) => count !== undefined && Number.isSafeInteger(count) && count >= 0)
      ? Math.min(...counts as number[]) : undefined;
  }
  return isDaily(legacyIndicatorTimeframe(indicator, state), baseTimeframe) ? availableBars?.[indicator.alias] : max;
}

export function legacyIndicatorTimeframe(indicator: BuilderIndicator, state: SeriesContext): string | undefined {
  // Rust collect_legacy_indicator_metadata merges only non-empty explicit
  // values, rejects conflicts before normalization, then resolves the node once.
  let timeframe: string | undefined;
  const visit = (group: BuilderConditionGroup | undefined): void => {
    for (const condition of group?.conditions ?? []) {
      for (const operand of [condition.left, condition.right, condition.low, condition.high]) {
        if (operand?.type === "indicator" && operand.indicatorAlias === indicator.alias) {
          const next = (condition.sourceSeriesTimeframe ??
            condition.candleScope?.timeframe ?? operand.seriesTimeframe)?.trim();
          if (!next) continue;
          if (timeframe !== undefined && timeframe !== next) {
            throw new Error(`legacy indicator alias \`${indicator.alias}\` is used with conflicting series_timeframe: \`${timeframe}\` vs \`${next}\``);
          }
          timeframe = next;
        }
      }
    }
    group?.groups?.forEach(visit);
  };
  for (const group of [state.entry, state.trading, state.exit]) visit(group);
  return timeframe;
}

export function movingAverageValidationErrors(state: BuilderState, baseTimeframe = state.signalTimeframe ?? "1d", runtimeParams: Record<string, number | string> = {}, source: ValidationSource = "builder_state", availableBars?: DailyMovingAverageBarCounts): string[] {
  const errors: string[] = [];
  const defaults = { ...Object.fromEntries(state.algorithm.runtimeParams.map((param) => [param.name, param.defaultValue])), ...runtimeParams };
  const params = state.algorithm.runtimeParams.map(p => ({ ...p, defaultValue: defaults[p.name] }));
  // For server stage/legacy YAML, Rust derives the indicator's
  // timeframe from its conditions. Imported builder_state sends the UI graph.
  if (source === "server_yaml" && state.algorithm.builderMode === "stage_builder") {
    for (const declared of state.indicators) {
      // P6 keeps references in the editable document; resolve only for validation.
      const id = resolveParamRef("strategy.indicators[].id", declared.indicatorId, params);
      if (id.status !== "resolved") continue;
      const indicator = { ...declared, indicatorId: String(id.value) };
      if (getIndicatorById(indicator.indicatorId)?.category !== "moving_average") continue;
      if (!isDaily(legacyIndicatorTimeframe(indicator, state), baseTimeframe)) continue;
      const raw = indicator.params.period ?? getIndicatorById(indicator.indicatorId)?.params.find((param) => param.name === "period")?.default;
      const resolved = resolveParamRef("strategy.indicators[].params.period", raw as ParamValue | undefined, params);
      // P17 계약: 해석 불가·거부된 기간은 사전 거부한다(NaN 은 정수 아님 오류). 화면 표시는 resolveParamRef 가 맡는다.
      const period = resolved.status === "resolved" ? Number(resolved.value) : Number.NaN;
      const count = availableBars?.[indicator.alias];
      const error = availableBars && count === undefined ? "봉 수를 불러오지 못했습니다"
        : dailyMovingAveragePeriodError(period, count);
      if (error) errors.push(`${indicator.displayName || indicator.alias}: ${error}`);
    }
  } else {
    // All builder_state modes execute the indicator graph.
    for (const node of state.algorithm.graph.nodes) {
      const data = node.data;
      const id = resolveParamRef("strategy.graph.nodes[].data.indicator_id", data?.indicator_id as ParamValue | undefined, params);
      const indicatorId = id.status === "resolved" ? id.value : undefined;
      if (node.kind !== "indicator" || !data || typeof indicatorId !== "string" ||
          getIndicatorById(indicatorId)?.category !== "moving_average" ||
          !isDaily(data.series_timeframe, baseTimeframe)) continue;
      const raw = (data.params as Record<string, unknown> | undefined)?.period ?? getIndicatorById(indicatorId)?.params.find((param) => param.name === "period")?.default;
      const resolved = resolveParamRef("strategy.graph.nodes[].data.params.period", raw as ParamValue | undefined, params);
      // P17 계약: 해석 불가·거부된 기간은 사전 거부한다(NaN 은 정수 아님 오류). 화면 표시는 resolveParamRef 가 맡는다.
      const period = resolved.status === "resolved" ? Number(resolved.value) : Number.NaN;
      const count = availableBars?.[node.id];
      const error = availableBars && count === undefined ? "봉 수를 불러오지 못했습니다"
        : dailyMovingAveragePeriodError(period, count);
      if (error) errors.push(`${node.title || node.id}: ${error}`);
    }
  }
  return errors;
}
