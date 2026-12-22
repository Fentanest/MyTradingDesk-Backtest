import type { BuilderRuntimeParam, ConditionOperand } from "./builder-types";
import type { ParamValue } from "./file-types";

export type ParamLocation = string;
export type ParamResolution = {
  status: "resolved" | "unresolved" | "rejected";
  kind: "undefined" | "number" | "boolean" | "string" | "array" | "object" | "null" | "indicator_id" | "indicator" | "price" | "fundamental" | "session" | "event" | "calendar";
  value: ParamValue | undefined;
  ref?: string;
  reason?: string;
  label?: string;
  preserveOffset?: boolean;
};
export type DisplayParams = readonly Pick<BuilderRuntimeParam, "name" | "defaultValue" | "type">[];
const NUMERIC_PARAMS = new Set("af_max af_start af_step allow_entry_after_hhmm allow_entry_before_hhmm anchor_percent atr_long_period atr_period base_trail_pct baseline_window_bars bear_ceiling breakout_pct bull_floor bull_trail_pct d_period down_period fast fast_period force_exit_at_hhmm group_bars k_period kijun left_bars lookback_bars min_atr_ratio min_score min_volume_ratio multiplier offset_bars opening_bars other_side_percent other_side_ratio overheat_rsi period pivot_span pullback_pct rebound_pct regime_lookback right_bars rsi_period scale senkou_b signal slope_lookback slow slow_period std tenkan threshold_ratio trend_period up_period volume_period width window_bars".split(" "));
const RUST_NUMBER = /^[+-]?(?:(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?|inf(?:inity)?|nan)$/i;

/** Display-only port of param_resolution.rs::walk/validate_bound, followed by
 * parser_normalization::indicator_id_normalization and graph_runtime/model.rs
 * operand classification. Never writes the document. location is a schema path
 * (e.g. strategy.entry.conditions[].compare_to), not the widget's input type.
 */
export function resolveParamRef(
  location: ParamLocation,
  raw: ParamValue | undefined,
  params: DisplayParams,
  context: { indicatorAliases?: readonly { alias: string }[]; textEventField?: "side" | "order_id"; outputs?: readonly string[]; candleReference?: ParamValue } = {},
): ParamResolution {
  const ref = typeof raw === "string" && raw.includes("$") ? raw : undefined;
  const name = ref && /^\$(?:params\.)?([A-Za-z_][A-Za-z0-9_]*)$/.exec(ref)?.[1];
  const param = name ? params.find((p) => p.name === name) : undefined;
  const value = ref ? param?.defaultValue : raw;
  const kind = value === undefined ? "undefined" : value === null ? "null" : Array.isArray(value) ? "array" : typeof value as "number" | "boolean" | "string" | "object";
  const result: ParamResolution = { status: "resolved", kind, value, ...(ref ? { ref } : {}),
    ...(location.endsWith(".candle_offset_bars") ? { preserveOffset: context.candleReference === "closed_offset" || (typeof context.candleReference === "string" && context.candleReference.startsWith("$")) || !!ref } : {}) };
  const fail = (status: "unresolved" | "rejected", reason: string): ParamResolution => ({ ...result, status, reason,
    label: status === "unresolved" ? `참조: ${ref}(해석 불가)` : `${ref ? `참조: ${ref} = ` : ""}${value === undefined ? "값 없음" : typeof value === "object" ? JSON.stringify(value) : String(value)}(실행 시 거부)` });
  const key = location.split(".").at(-1) ?? "";
  const indicatorParam = location.includes(".params.");
  const stageOperand = /^strategy\.(entry|trading|exit)\.conditions\[\]\.(indicator|compare_to|compare_low|compare_high|value)$/.test(location);
  const allowed = location === "strategy.indicators[].id" || location.startsWith("strategy.indicators[].params.")
    || location.startsWith("strategy.state.variables[].initial_value")
    || /^strategy\.(entry|trading|exit)\.conditions\[\]\.(indicator|compare_to|compare_low|compare_high|value|series_target|series_timeframe|candle_reference|candle_offset_bars)$/.test(location)
    || /^strategy\.graph\.nodes\[\]\.data\.(indicator_id|params(?:\..*)?|left_value|right_value|low_value|high_value|series_target|series_timeframe|candle_reference|candle_offset_bars|size_value|write_expression)$/.test(location);
  const finite = (v: ParamValue | undefined): boolean => v !== null && v !== undefined && (typeof v === "number" ? Number.isFinite(v) : typeof v === "object" ? Object.values(v).every(finite) : true);
  // Non-reference write expressions keep their existing expression language.
  if (key === "write_expression" && typeof raw === "string" && !name) return { status: "resolved", kind: "string", value: raw };
  if (ref) {
    if (!name || !allowed) return fail("rejected", "PARAM_REFERENCE_INVALID");
    if (!param || value === undefined) return fail("unresolved", "PARAM_UNDEFINED");
    const declared: string | undefined = param.type;
    const expected = declared === "bool" ? "boolean" : declared === "int" || declared === "float" ? "number" : declared === "select" || !declared ? kind : declared;
    if (!finite(value) || kind !== expected || (declared === "int" && !Number.isInteger(value))) return fail("rejected", "PARAM_TYPE_MISMATCH: definition");
  }
  if (ref || (allowed && key === "period")) {
    const numeric = (indicatorParam && NUMERIC_PARAMS.has(key)) || ["candle_offset_bars", "size_value"].includes(key);
    const string = (indicatorParam && ["direction", "source", "anchor_side", "other_side_mode"].includes(key)) || ["id", "indicator_id", "indicator", "series_target", "series_timeframe", "candle_reference"].includes(key);
    const rhs = ["value", "compare_to", "compare_low", "compare_high", "left_value", "right_value", "low_value", "high_value"].includes(key);
    if (!finite(value) || (numeric && kind !== "number") || (string && kind !== "string") || (rhs && !["number", "string"].includes(kind))
      || (rhs && typeof value === "string" && RUST_NUMBER.test(value))) return fail("rejected", "PARAM_TYPE_MISMATCH: location");
  }
  // parser_normalization validates literal timeframes too; unlike reference/offset,
  // an unsupported literal timeframe never reaches the executor.
  if (key === "series_timeframe" && (typeof value !== "string" || !/^(?:[1-9]\d*m|context|1d|1w|1mo|1y)$/.test(value))) return fail("rejected", ref ? "PARAM_TYPE_MISMATCH: timeframe" : "TIMEFRAME_UNSUPPORTED");
  if (ref && key === "candle_reference" && !["last_closed", "closed_offset", "forming"].includes(String(value))) return fail("rejected", "PARAM_TYPE_MISMATCH: candle reference");
  if (ref && key === "candle_offset_bars" && (typeof value !== "number" || !Number.isInteger(value) || value < 0)) return fail("rejected", "PARAM_TYPE_MISMATCH: offset");
  if (!ref && ["series_target", "candle_reference"].includes(key) && value != null && typeof value !== "string") return fail("rejected", "EXECUTION_TYPE_MISMATCH");
  if (key === "sizing_value" && value != null && typeof value !== "number") return fail("rejected", "EXECUTION_TYPE_MISMATCH");
  if (context.outputs && key.endsWith("output") && value !== "value" && !context.outputs.includes(String(value))) return fail("rejected", "OUTPUT_UNSUPPORTED");
  if (key === "candle_reference" && !ref) return { ...result, kind: "string", value: ["last_closed", "closed_offset", "forming"].includes(String(value)) ? value : "last_closed" };
  if (key === "candle_offset_bars") {
    // model.rs + interpreter::condition_cursor_index: display the effective graph cursor.
    const number = typeof value === "number" ? value : typeof value === "string" && RUST_NUMBER.test(value) ? Number(value) : NaN;
    return { ...result, kind: "number", value: Number.isFinite(number) && number >= 1 ? Math.trunc(number) : 1 };
  }
  if (key === "write_expression") {
    if (!["number", "string", "boolean"].includes(kind)) return fail("rejected", "PARAM_TYPE_MISMATCH: expression scalar");
    return { ...result, kind: "string", value: ref ? JSON.stringify(value) : value };
  }
  if (location === "strategy.indicators[].id" || key === "indicator_id") {
    const aliases: Record<string, string> = { max: "maximum", "max.": "maximum", highest: "maximum", min: "minimum", "min.": "minimum", lowest: "minimum" };
    return { ...result, kind: "indicator_id", value: typeof value === "string" ? aliases[value] ?? value : value };
  }
  if (stageOperand) {
    if (typeof value === "string") {
      if (key !== "indicator" && context.textEventField) return result;
      const token = value.trim();
      // The planner performs one extra parameter lookup for non-text operands.
      // Its result is a value operand; it is not recursively reclassified.
      if (token.startsWith("$")) {
        const nested = params.find(p => p.name === token.replace(/^\$(?:params\.)?/, ""));
        if (!nested) return fail("unresolved", "unknown runtime param reference");
        const v = nested.defaultValue;
        return { ...result, value: v, kind: v === null ? "null" : Array.isArray(v) ? "array" : typeof v as ParamResolution["kind"] };
      }
      if (["close", "open", "high", "low", "price", "volume"].includes(token)) return { ...result, kind: "price", value: token };
      for (const [prefix, operandKind] of [["fund.", "fundamental"], ["session.", "session"], ["event.", "event"]] as const) {
        const field = token.startsWith(prefix) ? token.slice(prefix.length).trim() : "";
        if (field && (operandKind !== "event" || ["side", "fill_qty", "fill_price", "order_id"].includes(field))) return { ...result, kind: operandKind, value: field };
      }
      if (context.indicatorAliases?.some((i) => i.alias === token)) return { ...result, kind: "indicator", value: token };
      if (token === "weekday") return { ...result, kind: "calendar", value: "weekday" };
      if (RUST_NUMBER.test(token)) return { ...result, kind: "number", value: Number(token) };
      return fail("rejected", "unsupported operand reference");
    }
    if (kind !== "number" && kind !== "boolean") return fail("rejected", "unsupported operand shape");
  }
  if (!ref && value !== null && typeof value === "object") {
    const entries = Object.entries(value).map(([k, child]) => [k,
      resolveParamRef(Array.isArray(value) ? `${location}[]` : `${location}.${k}`, child, params, context)] as const);
    const failed = entries.find(([, child]) => child.status !== "resolved");
    if (failed) return failed[1];
    return { ...result, value: Array.isArray(value) ? entries.map(([, child]) => child.value!)
      : Object.fromEntries(entries.map(([k, child]) => [k, child.value!])) };
  }
  return result;
}

// Format a resolved kind as an editor operand; all semantic decisions are above.
export function operandForDisplay(operand: ConditionOperand, indicators: readonly { alias: string; output?: string }[], params: DisplayParams,
  location = "strategy.entry.conditions[].compare_to", textEventField?: "side" | "order_id") {
  const raw = operand.type === "value" ? operand.value : operand.type === "indicator" ? operand.indicatorAlias
    : operand.type === "price" ? operand.priceField : operand.type === "fundamental" ? `fund.${operand.fundamentalField}`
    : operand.type === "session" ? `session.${operand.sessionField}`
    : operand.type === "calendar" ? (operand.calendarField ?? "weekday")
    : `event.${operand.eventField}`;
  const result = resolveParamRef(location, raw, params, { indicatorAliases: indicators, textEventField });
  let shown: ConditionOperand = operand;
  if (result.status === "resolved") {
    const value = String(result.value);
    switch (result.kind) {
      case "indicator": shown = { type: "indicator", indicatorAlias: value, indicatorOutput: operand.indicatorOutput ?? indicators.find(i => i.alias === value)?.output ?? "value" }; break;
      case "price": shown = { type: "price", priceField: value as ConditionOperand["priceField"] }; break;
      case "fundamental": shown = { type: "fundamental", fundamentalField: value as ConditionOperand["fundamentalField"] }; break;
      case "session": shown = { type: "session", sessionField: value as ConditionOperand["sessionField"] }; break;
      case "calendar": shown = { type: "calendar", calendarField: (value as ConditionOperand["calendarField"]) || "weekday" }; break;
      case "event": shown = { type: "event", eventField: value as ConditionOperand["eventField"] }; break;
      default: shown = { type: "value", value: result.value as ConditionOperand["value"] };
    }
  }
  return { operand: shown, result, unresolvedRef: result.status === "unresolved" ? result.ref ?? null : null };
}
