import { operandForDisplay, resolveParamRef } from "./resolveParamRef";
/**
 * YAML Import → BuilderState Converter
 *
 * Parses a .kis.yaml string and converts it into a BuilderState
 * that can be loaded directly into the visual strategy builder.
 */

import yaml from "js-yaml";
import { STOP_LOSS_BASIS_DEFAULT, canonicalSizingBasis, canonicalStopLossBasis, legacy_normalization, legacy_risk_key_rejection, normalizeDocument, operator_normalization, timeframe_normalization, validateDocumentSemantics } from "./yamlNormalization";
import {
  DEFAULT_POSITION_SIZING,
  DEFAULT_RISK_MANAGEMENT,
} from "./builder-types";
import type {
  BuilderAlgorithmState,
  BuilderParamGroup,
  BuilderRuntimeParam,
  BuilderStateVariable,
  BuilderState,
  BuilderIndicator,
  BuilderCondition,
  BuilderConditionGroup,
  BuilderCandleReference,
  BuilderCandleTimeframe,
  BuilderStageActionType,
  BuilderStageSizingBasis,
  ConditionOperator,
  ConditionOperand,
  PositionSizing,
  PositionSizingBasis,
  RiskManagement,
  StopLossBasis,
} from "./builder-types";
import type { KisStrategyFile, KisStrategyParamDef, YamlConditionDef, YamlConditionGroupDef, ParamValue } from "./file-types";

type YamlGroupDef = YamlConditionGroupDef;
import { ensureAlgorithmState } from "./algorithmGraph";
import { getIndicatorById, CANDLESTICK_PATTERNS } from "./constants";
import { isBuilderGraphTrigger } from "./runtimeSupport";
import { type DailyMovingAverageBarCounts, isDaily, legacyIndicatorTimeframe, movingAverageValidationErrors } from "./movingAverageValidation";

// Candlestick pattern IDs for fast lookup
const CANDLESTICK_IDS = new Set(CANDLESTICK_PATTERNS.map((p) => p.id));

// Price fields recognized as price operands

/**
 * Maps YAML operator strings (short/long forms) to BuilderState ConditionOperator.
 * Covers both abbreviated forms (gt, lt) and full names (greater_than, crosses_above).
 */

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/**
 * Parse a YAML string into a fully populated BuilderState.
 * Throws on invalid YAML or missing required fields.
 * Returns { state, warnings } — warnings contains messages about auto-corrections.
 */
/**
 * 가져오기·적용 오류의 화면 문구. YAML 문법 오류는 줄 번호를 남기고(js-yaml 오류는 영문이라 문구는
 * 대체), 한국어 검사 문구는 YAML 키 이름과 함께 그대로 쓴다.
 */
export function builderYamlErrorText(error: unknown, fallback: string): string {
  const line = (error as { mark?: { line?: unknown } } | null)?.mark?.line;
  if (typeof line === "number" && Number.isInteger(line) && line >= 0) return `${fallback} (${line + 1}행)`;
  const message = error instanceof Error ? error.message.trim() : "";
  return /[가-힣]/.test(message) ? message : fallback;
}

export function parseYamlToBuilderState(yamlString: string, runtimeParams: Record<string, number | string> = {}): {
  state: BuilderState;
  warnings: string[];
  validationErrors: string[];
} {
  const parsed = yaml.load(yamlString) as KisStrategyFile;

  if (!parsed || typeof parsed !== "object") {
    throw new Error("YAML 파싱 결과가 유효하지 않습니다");
  }
  // 계약 「검사 순서·첫 오류」: version → 옛 risk 키가 기존 구조 검사보다 먼저.
  legacy_normalization(parsed);
  legacy_risk_key_rejection(parsed.risk);

  if (!parsed.strategy) {
    throw new Error("strategy 섹션이 필요합니다");
  }

  if (typeof parsed.metadata?.name !== "string" || typeof parsed.strategy.id !== "string") {
    throw new Error("metadata.name 과 strategy.id 를 입력해야 합니다");
  }
  normalizeDocument(parsed);
  validateDocumentSemantics(parsed);
  const warnings: string[] = [];
  const strategyParamDefaults = { ...extractStrategyParamDefaults(parsed), ...runtimeParams };
  const { indicators, renamedAliases } = convertIndicators(parsed, strategyParamDefaults, warnings);
  if (renamedAliases.length > 0) {
    const detail = renamedAliases.map((r) => `${r.from} → ${r.to}`).join(", ");
    warnings.push(`중복 별칭 자동 보정: ${detail}`);
  }
  const indicatorAliases = new Set(indicators.map((ind) => ind.alias));
  const outputs = new Map(indicators.map(ind => [ind.alias, ind.output]));
  const fillOutputs = (group: YamlGroupDef | undefined) => {
    for (const cond of group?.conditions ?? []) {
      if (cond.output === undefined && cond.indicator && outputs.get(cond.indicator)) cond.output = outputs.get(cond.indicator);
      if (cond.compare_output === undefined && typeof cond.compare_to === "string" && outputs.get(cond.compare_to)) cond.compare_output = outputs.get(cond.compare_to);
      for (const [key, outKey] of [["compare_low", "compare_low_output"], ["compare_high", "compare_high_output"]] as const) {
        const ref = cond[key];
        if (cond[outKey] === undefined && typeof ref === "string" && outputs.get(ref)) cond[outKey] = outputs.get(ref);
      }
    }
    group?.groups?.forEach(fillOutputs);
  };
  for (const group of [parsed.strategy.entry, parsed.strategy.trading, parsed.strategy.exit]) fillOutputs(group);
  const candlestickAliases = new Set(
    indicators.filter((ind) => CANDLESTICK_IDS.has(ind.indicatorId)).map((ind) => ind.alias)
  );

  const entry = convertConditionGroup(
    parsed.strategy.entry,
    indicatorAliases,
    candlestickAliases,
    strategyParamDefaults,
    warnings,
  );
  const trading = convertConditionGroup(
    parsed.strategy.trading,
    indicatorAliases,
    candlestickAliases,
    strategyParamDefaults,
    warnings,
  );
  const exit = convertConditionGroup(
    parsed.strategy.exit || { logic: "OR", conditions: [] },
    indicatorAliases,
    candlestickAliases,
    strategyParamDefaults,
    warnings,
  );
  const risk = convertRisk(parsed);
  const positionSizing = convertPositionSizing(parsed);

  const metadata = {
    id: parsed.strategy.id || "",
    name: parsed.metadata.name,
    description: parsed.metadata?.description || "",
    category: parsed.strategy.category ?? "custom",
    tags: parsed.metadata?.tags || [],
    author: parsed.metadata?.author ?? "user",
  };

  const importedAlgorithm = extractAlgorithmState(parsed);
  const algorithm = ensureAlgorithmState(
    { metadata, indicators, entry, trading, exit, risk },
    importedAlgorithm,
  );

  if (importedAlgorithm.graph?.nodes.length) algorithm.graph = importedAlgorithm.graph;

  const state: BuilderState = {
    metadata, indicators, entry, trading, exit, risk, positionSizing, algorithm,
    ...(parsed.strategy.order ? { strategyOrder: { ...parsed.strategy.order } } : {}),
    ...(parsed.watch_bot?.signal_timeframe ? { signalTimeframe: parsed.watch_bot.signal_timeframe } : {}),
    strategyVersion: parsed.strategy.version,
    stateScope: parsed.strategy.state?.scope,
    watchBot: parsed.watch_bot,
    metadataExtras: parsed.metadata,
    uiExtras: parsed.ui,
    paramGroupsAsMap: isRecord(parsed.strategy.param_groups),
    maxPositionSize: parsed.risk?.max_position_size,
    riskDeclaredKeys: Object.fromEntries(Object.entries(parsed.risk || {}).filter(([, v]) => isRecord(v)).map(([k, v]) => [k, Object.keys(v)])),
  };
  return { state, warnings, validationErrors: movingAverageValidationErrors(state, state.signalTimeframe, runtimeParams) };
}

function extractStrategyParamDefaults(parsed: KisStrategyFile): Record<string, number | string> {
  const rawParams = parsed.strategy?.params || {};
  const defaults: Record<string, number | string> = {};
  for (const [name, def] of Object.entries(rawParams)) {
    if (def && typeof def === "object" && "default" in (def as KisStrategyParamDef)) {
      const value = (def as KisStrategyParamDef).default;
      if (typeof value === "number" || typeof value === "string") {
        defaults[name] = value;
      }
    }
  }
  return defaults;
}

/** Limits only runtime parameters actually bound to an MA's period. */
export function movingAverageRuntimeParamLimits(yamlString: string, runtimeParams: Record<string, number | string>, baseTimeframe: string, availableBars?: DailyMovingAverageBarCounts): Record<string, number> {
  const parsed = yaml.load(yamlString) as KisStrategyFile;
  const { state } = parseYamlToBuilderState(yamlString, runtimeParams);
  const defaults = { ...extractStrategyParamDefaults(parsed), ...runtimeParams };
  const params = state.algorithm.runtimeParams.map(p => ({ ...p, defaultValue: defaults[p.name] }));
  const limits: Record<string, number> = {};
  const add = (raw: unknown, count: number | undefined, location: string) => {
    const resolved = resolveParamRef(location, raw as ParamValue | undefined, params);
    if (count !== undefined && Number.isSafeInteger(count) && count >= 0 && resolved.status === "resolved" && resolved.ref) {
      const name = resolved.ref.replace(/^\$(?:params\.)?/, "");
      limits[name] = Math.min(limits[name] ?? count, count);
    }
  };
  if (state.algorithm.builderMode === "stage_builder") {
    (parsed.strategy.indicators ?? []).forEach((indicator, index) => {
      const declared = state.indicators[index];
      const id = declared && resolveParamRef("strategy.indicators[].id", declared.indicatorId, params);
      const resolved = id?.status === "resolved" ? { ...declared, indicatorId: String(id.value) } : undefined;
      add(indicator.params?.period, resolved &&
        getIndicatorById(resolved.indicatorId)?.category === "moving_average" &&
        isDaily(legacyIndicatorTimeframe(resolved, state), baseTimeframe)
          ? availableBars?.[resolved.alias] : undefined, "strategy.indicators[].params.period");
    });
  } else {
    for (const node of state.algorithm.graph.nodes) {
      const data = node.data;
      const rawId = data?.indicator_id;
      const resolved = resolveParamRef("strategy.graph.nodes[].data.indicator_id", rawId as ParamValue | undefined, params);
      const id = resolved.status === "resolved" ? resolved.value : undefined;
      add((data?.params as Record<string, unknown> | undefined)?.period,
        node.kind === "indicator" && typeof id === "string" &&
        getIndicatorById(id)?.category === "moving_average" && isDaily(data?.series_timeframe, baseTimeframe)
          ? availableBars?.[node.id] : undefined, "strategy.graph.nodes[].data.params.period");
    }
  }
  return limits;
}

function extractAlgorithmState(parsed: KisStrategyFile): Partial<BuilderAlgorithmState> {
  const runtimeParams: BuilderRuntimeParam[] = Object.entries(parsed.strategy?.params || {}).map(
    ([name, def]) => ({
      id: name,
      name,
      title: def.title,
      type: def.type,
      options: def.options,
      label: def.label,
      defaultValue: def.default,
      runtimeInput: def.runtime_input,
      groupId: def.group,
      description: def.description,
      min: def.min,
      max: def.max,
      step: def.step,
    }),
  );

  const rawParamGroups = parsed.strategy?.param_groups;
  const paramGroups: BuilderParamGroup[] = Array.isArray(rawParamGroups)
    ? rawParamGroups.map((group) => ({
        id: group.id,
        title: group.title,
        description: group.description,
      }))
    : isRecord(rawParamGroups)
      ? Object.entries(rawParamGroups).map(([id, group]) => ({
          id,
          title: isRecord(group) && typeof group.title === "string" ? group.title : id,
          description: isRecord(group) && typeof group.description === "string" ? group.description : undefined,
        }))
      : [];

  const stateVariables: BuilderStateVariable[] = (parsed.strategy?.state?.variables || []).map((variable) => ({
    id: variable.id,
    name: variable.name,
    valueType: variable.value_type,
    initialValue: variable.initial_value,
    scope: variable.scope,
  }));

  const graphPositions = parsed.ui?.canvas?.positions;
  const entrypointTrigger =
    parsed.strategy?.graph?.entrypoints?.find((entrypoint) => typeof entrypoint?.trigger === "string" && entrypoint.trigger.trim())
      ?.trigger;
  const rawEntryTrigger = parsed.strategy?.graph?.entry_trigger || entrypointTrigger;
  const entryTrigger = isBuilderGraphTrigger(rawEntryTrigger) ? rawEntryTrigger : "bar_close";

  const graph = parsed.strategy?.graph
    ? {
        entryTrigger,
        entrypoints: (parsed.strategy.graph.entrypoints || []).flatMap((entrypoint) =>
          entrypoint.id.trim() && isBuilderGraphTrigger(entrypoint.trigger)
            ? [{ id: entrypoint.id, trigger: entrypoint.trigger }]
            : [],
        ),
        nodes: (parsed.strategy.graph.nodes || []).map((node) => ({
          id: node.id,
          kind: node.kind,
          title: node.title,
          subtitle: node.subtitle,
          description: node.description,
          position:
            isRecord(graphPositions) &&
            isRecord(graphPositions[node.id]) &&
            typeof graphPositions[node.id].x === "number" &&
            typeof graphPositions[node.id].y === "number"
              ? {
                  x: graphPositions[node.id].x,
                  y: graphPositions[node.id].y,
                }
              : node.position,
          data: node.data,
        })),
        edges: (parsed.strategy.graph.edges || []).map((edge) => ({
          id: edge.id,
          source: edge.source,
          target: edge.target,
          label: edge.label,
          branch: edge.branch,
        })),
      }
    : undefined;

  const canvas = parsed.ui?.canvas
    ? {
        x: parsed.ui.canvas.x ?? 0,
        y: parsed.ui.canvas.y ?? 0,
        zoom: parsed.ui.canvas.zoom ?? 0.92,
      }
    : undefined;

  return {
    builderMode:
      parsed.strategy?.builder_mode ??
      (parsed.strategy?.graph ? "algorithm_graph" : "stage_builder"),
    paramGroups,
    runtimeParams,
    stateVariables,
    graph,
    canvas,
  };
}

function resolveTemplateParamReference(
  value: ParamValue,
  strategyParamDefaults: Record<string, number | string>,
  warnings: string[],
  context: string,
 ): ParamValue {
  return value;
}

/**
 * Convert YAML indicators + candlesticks into BuilderIndicator[].
 * Duplicate aliases are auto-corrected with _2, _3 ... suffix.
 * Returns { indicators, renamedAliases } so callers can show toast notifications.
 */
function convertIndicators(
  parsed: KisStrategyFile,
  strategyParamDefaults: Record<string, number | string>,
  warnings: string[],
): {
  indicators: BuilderIndicator[];
  renamedAliases: Array<{ from: string; to: string }>;
} {
  const result: BuilderIndicator[] = [];
  const seenAliases = new Set<string>();
  const aliasCounts: Record<string, number> = {};
  const renamedAliases: Array<{ from: string; to: string }> = [];

  const resolveAlias = (raw: string): string => {
    if (!seenAliases.has(raw)) {
      seenAliases.add(raw);
      return raw;
    }
    let n = 2;
    while (seenAliases.has(`${raw}_${n}`)) n++;
    const resolved = `${raw}_${n}`;
    seenAliases.add(resolved);
    renamedAliases.push({ from: raw, to: resolved });
    return resolved;
  };

  // Regular indicators
  const yamlIndicators = parsed.strategy.indicators || [];
  for (let i = 0; i < yamlIndicators.length; i++) {
    const ind = yamlIndicators[i];
    // `id` may be a `$param` reference for a selectable MA type (e.g.
    // `id: $kospi_ma_type`). Resolve it to the concrete indicator id ("sma"/"ema")
    // so the stage builder shows an editable indicator instead of an unknown one.
    const indicatorId = String(
      resolveTemplateParamReference(ind.id, strategyParamDefaults, warnings, `indicator[${i}].id`),
    );
    aliasCounts[indicatorId] = (aliasCounts[indicatorId] || 0) + 1;
    const rawAlias = ind.alias || `${indicatorId}_${aliasCounts[indicatorId]}`;
    const alias = resolveAlias(rawAlias);

    const def = getIndicatorById(indicatorId);
    const defaultOutput = def?.defaultOutput || "value";

    result.push({
      id: `${indicatorId}_${Date.now()}_${i}`,
      indicatorId,
      alias,
      // YAML에 name 필드가 있으면 displayName으로 복원
      ...(ind.name !== undefined ? { displayName: ind.name } : {}),
      params: Object.fromEntries(
        Object.entries(ind.params || {}).map(([key, value]) => [
          key,
          resolveTemplateParamReference(
            value,
            strategyParamDefaults,
            warnings,
            `${indicatorId}.${key}`,
          ),
        ]),
      ),
      output: ind.output ?? "value",
      note: ind.note,
      ...(ind.benchmark_target !== undefined || ["beta", "alpha"].includes(indicatorId)
        ? { benchmarkTarget: (ind.benchmark_target ?? "auto") as BuilderIndicator["benchmarkTarget"] }
        : {}),
    });
  }

  // Candlestick patterns
  const yamlCandlesticks = parsed.strategy.candlesticks || [];
  for (let i = 0; i < yamlCandlesticks.length; i++) {
    const cs = yamlCandlesticks[i];
    const indicatorId = cs.id;
    const rawAlias = cs.alias || `${indicatorId}_${i + 1}`;
    const alias = resolveAlias(rawAlias);

    result.push({
      id: `${indicatorId}_${Date.now()}_cs_${i}`,
      indicatorId,
      alias,
      params: {},
      output: "value",
    });
  }

  return { indicators: result, renamedAliases };
}

/**
 * Convert a YAML condition group (entry/exit) into BuilderConditionGroup.
 */
function convertConditionGroup(
  group: KisStrategyFile["strategy"]["entry"] | undefined,
  indicatorAliases: Set<string>,
  candlestickAliases: Set<string>,
  strategyParamDefaults: Record<string, number | string>,
  warnings: string[],
  idPath = "",
): BuilderConditionGroup {
  if (!group) {
    return { logic: "AND", conditions: [] };
  }

  const conditions: BuilderCondition[] = (group.conditions || []).map(
    (cond, i) =>
      convertCondition(
        cond,
        `${idPath}${i}`,
        indicatorAliases,
        candlestickAliases,
        strategyParamDefaults,
        warnings,
      )
  );
  const groupsDeclared = Array.isArray((group as YamlGroupDef).groups);
  const groups = ((group as YamlGroupDef).groups ?? []).map((child, gi) =>
    convertConditionGroup(child as KisStrategyFile["strategy"]["entry"], indicatorAliases, candlestickAliases, strategyParamDefaults, warnings, `${idPath}g${gi}_`));

  return {
    logic: group.logic || "AND",
    conditions,
    ...((group as YamlGroupDef).negate !== undefined ? { negate: (group as YamlGroupDef).negate } : {}),
    ...(groupsDeclared ? { groups } : {}),
  };
}

/**
 * Convert a single YAML condition into a BuilderCondition.
 */
function convertCondition(
  cond: YamlConditionDef,
  index: number | string,
  indicatorAliases: Set<string>,
  candlestickAliases: Set<string>,
  strategyParamDefaults: Record<string, number | string>,
  warnings: string[],
): BuilderCondition {
  const id = `cond_${Date.now()}_${index}`;

  // Candlestick condition (explicit candlestick field)
  if (cond.candlestick) {
    return {
      id,
      left: { type: "indicator" },
      operator: "equals",
      right: { type: "value", value: 1 },
      isCandlestick: true,
      candlestickAlias: cond.candlestick,
      candlestickSignal: cond.signal || "detected",
      ...extractConditionMetadata(cond),
    };
  }

  // Legacy candlestick detection: indicator alias is in the candlestick set
  if (cond.indicator && candlestickAliases.has(cond.indicator)) {
    return {
      id,
      left: { type: "indicator" },
      operator: "equals",
      right: { type: "value", value: 1 },
      isCandlestick: true,
      candlestickAlias: cond.indicator,
      candlestickSignal: "detected",
      ...extractConditionMetadata(cond),
    };
  }

  // Regular indicator condition
  const operator = resolveOperator(cond.operator);
  const left = resolveLeftOperand(cond, indicatorAliases);
  const right = operator === "rising" || operator === "falling" || operator === "between"
    ? { type: "value", value: 0 } as ConditionOperand
    : resolveRightOperand(
        cond,
        indicatorAliases,
        strategyParamDefaults,
        warnings,
        left,
      );
  const bounds = operator === "between"
    ? {
        low: resolveBoundOperand(cond.compare_low, cond.compare_low_output, indicatorAliases, left),
        high: resolveBoundOperand(cond.compare_high, cond.compare_high_output, indicatorAliases, left),
      }
    : {};

  return {
    id, operator,
    left: { ...left, ...(cond.output !== undefined && left.type !== "calendar" ? { indicatorOutput: cond.output } : {}) },
    right: { ...right, ...(cond.compare_output !== undefined && right.type !== "calendar" ? { indicatorOutput: cond.compare_output } : {}) },
    ...bounds,
    ...extractConditionMetadata(cond),
    sourceSeriesTimeframe: cond.series_timeframe ?? "",
  };
}

function extractConditionMetadata(cond: YamlConditionDef): Pick<BuilderCondition, "candleScope" | "stageAction" | "compareScalar" | "compareOperation" | "rhsKey" | "negate" | "temporal" | "lookbackBars" | "slopeBars"> {
  const reference = normalizeCandleReference(cond.candle_reference);
  return {
    ...(cond.negate !== undefined ? { negate: cond.negate } : {}),
    ...(cond.temporal !== undefined ? { temporal: { kind: cond.temporal.kind, bars: cond.temporal.bars } } : {}),
    ...(cond.lookback_bars !== undefined ? { lookbackBars: cond.lookback_bars } : {}),
    ...(cond.slope_bars !== undefined ? { slopeBars: cond.slope_bars } : {}),
    compareScalar: cond.compare_scalar,
    compareOperation: cond.compare_operation,
    rhsKey: "value" in cond ? "value" : "compare_to",
    candleScope:
      cond.series_target !== undefined || cond.series_timeframe !== undefined || cond.candle_reference !== undefined || cond.candle_offset_bars !== undefined
        ? {
            seriesTarget: cond.series_target ?? "self",
            timeframe: normalizeCandleTimeframe(cond.series_timeframe),
            reference,
            offsetBars: cond.candle_offset_bars,
          }
        : undefined,
    stageAction:
      cond.action && cond.action !== "none"
        ? {
            type: normalizeStageActionType(cond.action),
            sizingBasis: normalizeStageSizingBasis(cond.sizing_basis),
            value: cond.sizing_value ?? 1,
          }
        : undefined,
  };
}

function normalizeCandleTimeframe(value?: string): BuilderCandleTimeframe {
  return timeframe_normalization(value ?? "context", "condition.series_timeframe") as BuilderCandleTimeframe;
}

function normalizeCandleReference(value?: string): BuilderCandleReference {
  return (value ?? "last_closed") as BuilderCandleReference;
}

function normalizeStageActionType(value?: string): BuilderStageActionType {
  if (value === "scale_out") {
    return "scale_out";
  }
  if (value === "scale_in") {
    return "scale_in";
  }
  return "none";
}

function normalizeStageSizingBasis(value?: string): BuilderStageSizingBasis {
  if (
    value === "fixed_quantity" ||
    value === "available_cash_pct" ||
    value === "entry_quantity_pct" ||
    value === "holding_quantity_pct"
  ) {
    return value;
  }
  return "strategy_default";
}

/**
 * Resolve a YAML operator string to a ConditionOperator.
 */
function resolveOperator(op: string | undefined): ConditionOperator {
  const normalized = operator_normalization(op, "condition.operator");
  return (normalized === "equal" ? "equals" : normalized) as ConditionOperator;
}

/**
 * Build the left operand from a YAML condition.
 */
const WEEKDAY_TOKEN = "weekday";

function resolveLeftOperand(cond: YamlConditionDef, aliases: Set<string>): ConditionOperand {
  if (cond.indicator === WEEKDAY_TOKEN && !aliases.has(WEEKDAY_TOKEN)) return { type: "calendar", calendarField: "weekday" };
  const raw: ConditionOperand = { type: "indicator", indicatorAlias: cond.indicator, indicatorOutput: cond.output };
  const shown = operandForDisplay(raw, [...aliases].map(alias => ({ alias })), [], "strategy.entry.conditions[].indicator").operand;
  return shown.type === "value" ? raw : shown;
}

function resolveRightOperand(
  cond: YamlConditionDef,
  indicatorAliases: Set<string>,
  strategyParamDefaults: Record<string, number | string>,
  warnings: string[],
  left: ConditionOperand,
): ConditionOperand {
  if (cond.compare_to === WEEKDAY_TOKEN && !indicatorAliases.has(WEEKDAY_TOKEN)) return { type: "calendar", calendarField: "weekday" };
  const operand: ConditionOperand = { type: "value", value: cond.compare_to ?? cond.value ?? 0, ...(cond.compare_output !== undefined ? { indicatorOutput: cond.compare_output } : {}) };
  // Document constants and bindings retain their exact typed value. Display resolution
  // is independent, so loading/saving cannot replace $r or a quoted numeric string.
  if (cond.compare_to === undefined || typeof cond.compare_to !== "string" || cond.compare_to.includes("$")) return operand;
  const displayed = operandForDisplay(operand, [...indicatorAliases].map(alias => ({ alias })), [],
    "strategy.entry.conditions[].compare_to",
    left.type === "event" && (left.eventField === "side" || left.eventField === "order_id") ? left.eventField : undefined).operand;
  return displayed.type === "value" ? operand : { ...displayed, ...(cond.compare_output !== undefined ? { indicatorOutput: cond.compare_output } : {}) };
}

/** between 의 양끝(compare_low/compare_high) 피연산자. 우변과 같은 규칙으로 읽는다. */
function resolveBoundOperand(
  raw: string | number | boolean | undefined,
  output: string | undefined,
  indicatorAliases: Set<string>,
  left: ConditionOperand,
): ConditionOperand {
  if (raw === WEEKDAY_TOKEN && !indicatorAliases.has(WEEKDAY_TOKEN)) return { type: "calendar", calendarField: "weekday" };
  const operand: ConditionOperand = { type: "value", value: raw ?? 0, ...(output !== undefined ? { indicatorOutput: output } : {}) };
  if (typeof raw !== "string" || raw.includes("$")) return operand;
  const displayed = operandForDisplay(operand, [...indicatorAliases].map(alias => ({ alias })), [],
    "strategy.entry.conditions[].compare_to",
    left.type === "event" && (left.eventField === "side" || left.eventField === "order_id") ? left.eventField : undefined).operand;
  return displayed.type === "value" ? operand : { ...displayed, ...(output !== undefined ? { indicatorOutput: output } : {}) };
}

/**
 * Convert YAML risk section into RiskManagement.
 */
function normalizeHhmm(value: string | number | undefined): string {
  if (value === undefined || value === null || value === "") {
    return "";
  }
  const digits = String(value).replace(/\D/g, "");
  if (!digits) {
    return "";
  }
  const padded = digits.padStart(4, "0").slice(-4);
  return `${padded.slice(0, 2)}:${padded.slice(2, 4)}`;
}

function indicatorById(parsed: KisStrategyFile, id: string) {
  return (parsed.strategy?.indicators || []).find((indicator) => indicator.id === id);
}

/**
 * 손절 기준 정규화. 별칭 표는 contracts/strategy/defaults.json(Rust `StopLossBasis` 와 공유).
 * 생략·null 만 계약 기본값(진입가 대비)이고, 알 수 없는 값은 거절한다 — 오타를 조용히
 * 다른 의미로 읽지 않는다(검증이 먼저 막지만 이 변환도 폴백하지 않는다).
 */
export function normalizeStopLossBasis(value?: string | null): StopLossBasis | "atr" {
  if (value === undefined || value === null) return STOP_LOSS_BASIS_DEFAULT as StopLossBasis;
  if (value.trim().toLowerCase() === "atr") return "atr"; // S1 확장(별칭 표 밖)
  const canonical = canonicalStopLossBasis(value);
  if (canonical === null) throw new Error("RISK_FIELD_INVALID: risk.stop_loss.basis");
  return canonical as StopLossBasis;
}

/** 진입 크기 기준 정규화. 별칭 표는 contracts/strategy/defaults.json. 알 수 없는 값은 거절한다. */
function normalizePositionSizingBasis(value?: string | null): PositionSizingBasis {
  const canonical = canonicalSizingBasis(value);
  if (canonical === null || canonical === "fixed_cash") {
    throw new Error("POSITION_SIZING_INVALID: strategy.position_sizing.basis");
  }
  return canonical as PositionSizingBasis;
}

/**
 * `strategy.position_sizing` → 빌더 상태.
 *
 * `fixed_cash` 가 있으면 금액 입력란으로 되살린다 — 그게 저장 시 다시 우선한다.
 * 여기서 안 읽으면 사용자가 만든 설정이 **열었다 저장하는 순간 조용히 사라진다**
 * (지금 `break_even` 이 정확히 그렇게 유실되고 있다).
 */
function convertPositionSizing(parsed: KisStrategyFile): PositionSizing {
  const raw = parsed.strategy?.position_sizing;
  if (!raw) {
    return { ...DEFAULT_POSITION_SIZING };
  }
  const basisText = (raw.basis ?? "").trim().toLowerCase();
  const fixedCash =
    raw.fixed_cash ??
    (basisText === "fixed_cash" || basisText === "fixed_amount" ? raw.value : undefined);
  if (typeof fixedCash === "number" && fixedCash > 0) {
    return {
      ...DEFAULT_POSITION_SIZING,
      enabled: true,
      fixedCash,
      declaredBasis: raw.basis,
      declaredValue: raw.value,
    };
  }
  if (typeof raw.value !== "number" || raw.value <= 0) {
    throw new Error("POSITION_SIZING_INVALID: strategy.position_sizing.value");
  }
  const basis = normalizePositionSizingBasis(raw.basis);
  if (basis === "atr_risk") {
    // R2: 검증기가 value≤100·atr_period·atr_multiplier 필수를 이미 강제한다. 여기서도 폴백하지 않는다.
    if (typeof raw.atr_period !== "number" || typeof raw.atr_multiplier !== "number") {
      throw new Error("POSITION_SIZING_INVALID: strategy.position_sizing.atr_period");
    }
    return { enabled: true, basis, value: raw.value, fixedCash: null, atrPeriod: raw.atr_period, atrMultiplier: raw.atr_multiplier };
  }
  return {
    enabled: true,
    basis,
    value: raw.value,
    fixedCash: null,
  };
}

function convertRisk(parsed: KisStrategyFile): RiskManagement {
  const risk = parsed.risk;
  const defaults = JSON.parse(JSON.stringify(DEFAULT_RISK_MANAGEMENT)) as RiskManagement;
  const timeWindow = parsed.watch_bot?.time_window;
  const sessionGate = indicatorById(parsed, "time_window_guard");

  const entryAfter =
    risk?.entry_window?.allow_entry_after_hhmm ||
    timeWindow?.allow_entry_after_hhmm ||
    normalizeHhmm(sessionGate?.params?.allow_entry_after_hhmm as string | number | undefined) ||
    defaults.entryWindow.allowEntryAfterHhmm;
  const entryBefore =
    risk?.entry_window?.allow_entry_before_hhmm ||
    timeWindow?.allow_entry_before_hhmm ||
    normalizeHhmm(sessionGate?.params?.allow_entry_before_hhmm as string | number | undefined) ||
    defaults.entryWindow.allowEntryBeforeHhmm;
  const forceExit =
    risk?.time_stop?.force_exit_at_hhmm ||
    timeWindow?.force_exit_at_hhmm ||
    normalizeHhmm(sessionGate?.params?.force_exit_at_hhmm as string | number | undefined) ||
    defaults.timeStop.forceExitAtHhmm;
  const allowOvernight =
    risk?.entry_window?.allow_overnight ??
    timeWindow?.allow_overnight ??
    (typeof sessionGate?.params?.allow_overnight === "number"
      ? sessionGate.params.allow_overnight >= 0.5
      : defaults.entryWindow.allowOvernight);

  return {
    stopLoss: {
      enabled: risk?.stop_loss?.enabled ?? defaults.stopLoss.enabled,
      percent: risk?.stop_loss?.percent ?? defaults.stopLoss.percent,
      basis: normalizeStopLossBasis(risk?.stop_loss?.basis),
      ...atrFields(risk?.stop_loss),
    },
    takeProfit: {
      basis: extendedBasis(risk?.take_profit?.basis, true),
      enabled: risk?.take_profit?.enabled ?? defaults.takeProfit.enabled,
      percent: risk?.take_profit?.percent ?? defaults.takeProfit.percent,
      ...atrFields(risk?.take_profit),
      ...(risk?.take_profit?.r_multiple != null ? { rMultiple: risk.take_profit.r_multiple } : {}),
    },
    trailingStop: {
      basis: extendedBasis(risk?.trailing_stop?.basis, false),
      enabled: risk?.trailing_stop?.enabled ?? defaults.trailingStop.enabled,
      percent: risk?.trailing_stop?.percent ?? defaults.trailingStop.percent,
      bullPercent: risk?.trailing_stop?.bull_percent ?? null,
      activationProfitPct: risk?.trailing_stop?.activation_profit_pct ?? null,
      ...atrFields(risk?.trailing_stop),
    },
    breakEven: {
      basis: risk?.break_even?.basis,
      enabled: risk?.break_even?.enabled ?? defaults.breakEven.enabled,
      percent: risk?.break_even?.percent ?? defaults.breakEven.percent,
    },
    timeStop: {
      enabled: risk?.time_stop?.enabled ?? false,
      forceExitAtHhmm: forceExit,
      ...(risk?.time_stop?.max_bars != null ? { maxBars: risk.time_stop.max_bars } : {}),
      ...(risk?.time_stop?.max_days != null ? { maxDays: risk.time_stop.max_days } : {}),
    },
    entryWindow: {
      enabled: risk?.entry_window?.enabled ?? false,
      allowEntryAfterHhmm: entryAfter,
      allowEntryBeforeHhmm: entryBefore,
      allowOvernight,
    },
    profitProtect: {
      enabled: risk?.profit_protect?.enabled ?? false,
      activationProfitPct: risk?.profit_protect?.activation_profit_pct ?? defaults.profitProtect.activationProfitPct,
      protectProfitPct: risk?.profit_protect?.protect_profit_pct ?? defaults.profitProtect.protectProfitPct,
    },
    // 적응형 청산 지표(adaptive_exit) 매개변수로 채우지 않는다 — 보유 포지션 기준 판정과 별개(계획 R1).
    regimeGuard: {
      enabled: risk?.regime_guard?.enabled ?? false,
      bullFloor: risk?.regime_guard?.bull_floor ?? defaults.regimeGuard.bullFloor,
      regimeLookback: risk?.regime_guard?.regime_lookback ?? defaults.regimeGuard.regimeLookback,
      rsiPeriod: risk?.regime_guard?.rsi_period ?? defaults.regimeGuard.rsiPeriod,
      trendPeriod: risk?.regime_guard?.trend_period ?? defaults.regimeGuard.trendPeriod,
      bullSellFraction: risk?.regime_guard?.bull_sell_fraction ?? null,
    },
    maxDailyBuysPerSymbol: risk?.max_daily_buys_per_symbol ?? null,
    maxOpenPositions: risk?.max_open_positions ?? null,
    dailyLossLimitPct: risk?.daily_loss_limit_pct ?? null,
    maxDrawdownLimitPct: risk?.max_drawdown_limit_pct ?? null,
    minCashReservePct: risk?.min_cash_reserve_pct ?? null,
    volatilityTarget: {
      enabled: risk?.volatility_target?.enabled ?? false,
      targetAnnualPct: risk?.volatility_target?.target_annual_pct ?? defaults.volatilityTarget.targetAnnualPct,
      lookbackBars: risk?.volatility_target?.lookback_bars ?? defaults.volatilityTarget.lookbackBars,
      maxScale: risk?.volatility_target?.max_scale ?? defaults.volatilityTarget.maxScale,
    },
    ...(risk?.reentry_cooldown
      ? {
          reentryCooldown: {
            enabled: risk.reentry_cooldown.enabled ?? false,
            bars: risk.reentry_cooldown.bars ?? null,
            after: risk.reentry_cooldown.after ?? null,
          },
        }
      : {}),
    ...(risk?.max_scale_in_count != null ? { maxScaleInCount: risk.max_scale_in_count } : {}),
  };
}

/** S1 확장 기준(atr·r_multiple)은 공백·대소문자를 정규화한다(검증기와 같은 규칙). 그 밖의 값은 원문 그대로. */
function extendedBasis<T extends string | undefined>(basis: T, allowRMultiple: boolean): T | "atr" | "r_multiple" {
  const key = typeof basis === "string" ? basis.trim().toLowerCase() : undefined;
  if (key === "atr" || (allowRMultiple && key === "r_multiple")) return key;
  return basis;
}

/** S1 확장 ATR 필드. 없으면 키를 만들지 않아 기존 상태 모양이 그대로다. */
function atrFields(raw?: { atr_period?: number; atr_multiplier?: number }): { atrPeriod?: number; atrMultiplier?: number } {
  return {
    ...(raw?.atr_period != null ? { atrPeriod: raw.atr_period } : {}),
    ...(raw?.atr_multiplier != null ? { atrMultiplier: raw.atr_multiplier } : {}),
  };
}
