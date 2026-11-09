import { resolveParamRef } from "./resolveParamRef";
import type { KisStrategyFile } from "./file-types";

// Historical graph output selectors were not consumed; do not turn them into overrides.
const LEGACY_BUILDER_DECORATION_KEYS: Record<string, string> = {"trigger": "strategy", "indicator": "display_name", "condition": "stage left_indicator_output right_indicator_output", "state": "scope", "action": "stage", "risk": "stop_loss take_profit trailing_stop time_stop entry_window adaptive_exit regime_guard"};

type ObjectValue = Record<string, unknown>;
const record = (v: unknown): v is ObjectValue => !!v && typeof v === "object" && !Array.isArray(v);

export function legacy_normalization(doc: { version?: unknown }): void {
  if (doc.version !== undefined && doc.version !== "1.0" && doc.version !== "1.1" && doc.version !== "1.2") {
    throw new Error(`SCHEMA_VERSION_UNSUPPORTED: version=${JSON.stringify(doc.version)}`);
  }
  doc.version = "1.2";
}

/** 구조 단계: 있으면(null 아님) 객체여야 한다. null·누락은 기존처럼 「없음」. */
function mappingField(value: unknown, path: string): void {
  if (value !== undefined && value !== null && !record(value)) {
    throw new Error(`EXECUTION_TYPE_MISMATCH: ${path}: expected mapping`);
  }
}

// Contract 1.2 legacy_risk_key_rejection: this order, first present path wins.
const LEGACY_RISK_KEY_PATHS: string[][] = [["adaptive_exit"], ["regime_guard", "inhibit_exit_when_bull"], ["regime_guard", "overheat_rsi"]];

/** 1.2 에서 삭제된 risk 키는 enabled 와 무관하게 경로 오류. 자동 변환·무시하지 않는다. */
export function legacy_risk_key_rejection(risk: unknown): void {
  if (!record(risk)) return;
  for (const path of LEGACY_RISK_KEY_PATHS) {
    let block: unknown = risk;
    for (const key of path.slice(0, -1)) block = record(block) ? block[key] : undefined;
    if (record(block) && path[path.length - 1] in block) {
      throw new Error(`RISK_LEGACY_KEY_REMOVED: risk.${path.join(".")}`);
    }
  }
}

const finiteNumber = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const integer = (v: unknown): v is number => Number.isInteger(v);

/**
 * Contract 1.2 RISK_FIELD_INVALID (교차·범위 검사). 첫 오류의 「코드: 경로」, 없으면 null.
 * 값이 있으면 범위를 보고, 켜진 profit_protect/regime_guard 는 필수 값 누락도 본다.
 */
export function riskFieldError(risk: unknown): string | null {
  const r = record(risk) ? risk : {};
  const trailing = record(r.trailing_stop) ? r.trailing_stop : {};
  const protect = record(r.profit_protect) ? r.profit_protect : {};
  const regime = record(r.regime_guard) ? r.regime_guard : {};
  const fail = (path: string) => `RISK_FIELD_INVALID: risk.${path}`;
  const present = (v: unknown) => v !== undefined && v !== null;
  // 4.0(SPL-S7b): 기존 수 필드도 같은 코드, 1.2 필드보다 먼저.
  for (const block of ["stop_loss", "take_profit", "trailing_stop", "break_even"]) {
    const percent = record(r[block]) ? r[block].percent : undefined;
    if (present(percent) && !(finiteNumber(percent) && percent >= 0)) return fail(`${block}.percent`);
  }
  const cap = r.max_position_size;
  if (present(cap) && !(finiteNumber(cap) && cap >= 0 && cap <= 1)) return fail("max_position_size");
  for (const key of ["bull_percent", "activation_profit_pct"]) {
    if (present(trailing[key]) && !(finiteNumber(trailing[key]) && trailing[key] >= 0)) return fail(`trailing_stop.${key}`);
  }
  if (present(trailing.bull_percent) && regime.enabled !== true) return fail("trailing_stop.bull_percent");
  const activation = protect.activation_profit_pct, floor = protect.protect_profit_pct;
  if (protect.enabled === true && !present(activation)) return fail("profit_protect.activation_profit_pct");
  if (present(activation) && !(finiteNumber(activation) && activation > 0)) return fail("profit_protect.activation_profit_pct");
  if (protect.enabled === true && !present(floor)) return fail("profit_protect.protect_profit_pct");
  if (present(floor) && !(finiteNumber(floor) && floor >= 0 && (!present(activation) || floor < (activation as number)))) {
    return fail("profit_protect.protect_profit_pct");
  }
  const checks: Array<[string, (v: unknown) => boolean]> = [
    ["bull_floor", (v) => finiteNumber(v) && v >= 0 && v <= 100],
    ["regime_lookback", (v) => integer(v) && (v as number) >= 1],
    ["rsi_period", (v) => integer(v) && (v as number) >= 1],
    ["trend_period", (v) => integer(v) && (v as number) >= 1],
  ];
  for (const [key, valid] of checks) {
    if (!present(regime[key])) {
      if (regime.enabled === true) return fail(`regime_guard.${key}`);
    } else if (!valid(regime[key])) return fail(`regime_guard.${key}`);
  }
  const fraction = regime.bull_sell_fraction;
  if (present(fraction) && !(finiteNumber(fraction) && fraction > 0 && fraction <= 1)) return fail("regime_guard.bull_sell_fraction");
  const buys = r.max_daily_buys_per_symbol;
  if (present(buys) && !(integer(buys) && (buys as number) >= 1)) return fail("max_daily_buys_per_symbol");
  return null;
}

/** Contract 1.2: scope 는 per_symbol 만, write_mode 는 생략·overwrite·stamp_once 만. 첫 오류 또는 null. */
export function stateSemanticsError(strategy: unknown): string | null {
  const s = record(strategy) ? strategy : {};
  const state = record(s.state) ? s.state : {};
  const scopeOk = (v: unknown) => v === undefined || v === null || v === "per_symbol";
  if (!scopeOk(state.scope)) return "STATE_SEMANTICS_UNRESOLVED: strategy.state.scope";
  const variables: unknown[] = Array.isArray(state.variables) ? state.variables : [];
  for (let i = 0; i < variables.length; i++) {
    const v = variables[i];
    if (record(v) && !scopeOk(v.scope)) return `STATE_SEMANTICS_UNRESOLVED: strategy.state.variables[${i}].scope`;
  }
  const nodes: unknown[] = record(s.graph) && Array.isArray(s.graph.nodes) ? s.graph.nodes : [];
  for (let i = 0; i < nodes.length; i++) {
    const node = nodes[i];
    const mode = record(node) && record(node.data) ? node.data.write_mode : undefined;
    if (mode !== undefined && mode !== null && mode !== "overwrite" && mode !== "stamp_once") {
      return `STATE_SEMANTICS_UNRESOLVED: strategy.graph.nodes[${i}].data.write_mode`;
    }
  }
  return null;
}

/** 가져오기의 교차 검사 단계(구조 검사 뒤): RISK_FIELD_INVALID → STATE_SEMANTICS_UNRESOLVED. */
export function validateDocumentSemantics(doc: KisStrategyFile): void {
  const error = riskFieldError(doc.risk) ?? stateSemanticsError(doc.strategy);
  if (error) throw new Error(error);
}

export function indicator_output_normalization(condition: { output?: unknown; indicator_output?: unknown }, path: string): void {
  if ("indicator_output" in condition) {
    if ("output" in condition && condition.output !== condition.indicator_output) {
      throw new Error(`OUTPUT_ALIAS_CONFLICT: ${path}: output=${JSON.stringify(condition.output)}, indicator_output=${JSON.stringify(condition.indicator_output)}`);
    }
    condition.output = condition.indicator_output;
    delete condition.indicator_output;
  }
}

export function timeframe_normalization(value: unknown, path: string): string {
  if (typeof value !== "string" || !/^(?:context|[1-9][0-9]*m|1d|1w|1mo|1y|\$(?:params\.)?[A-Za-z_][A-Za-z0-9_]*)$/.test(value)) {
    throw new Error(`TIMEFRAME_UNSUPPORTED: ${path}=${JSON.stringify(value)}`);
  }
  return value;
}

export function operator_normalization(value: unknown, path: string): string {
  const aliases: Record<string, string> = {
    greater_than: "greater_than", ">": "greater_than", gt: "greater_than",
    less_than: "less_than", "<": "less_than", lt: "less_than",
    greater_equal: "greater_equal", ">=": "greater_equal", gte: "greater_equal",
    less_equal: "less_equal", "<=": "less_equal", lte: "less_equal",
    equal: "equal", equals: "equal", "==": "equal", not_equal: "not_equal", "!=": "not_equal",
    cross_above: "cross_above", crosses_above: "cross_above", crossover: "cross_above", indicator_cross_above: "cross_above",
    cross_below: "cross_below", crosses_below: "cross_below", crossunder: "cross_below", indicator_cross_below: "cross_below", breaks: "breaks",
  };
  if (typeof value === "string" && value.trim().toLowerCase() === "between") throw new Error(`OPERATOR_BETWEEN_UNRESOLVED: ${path}`);
  const op = typeof value === "string" ? aliases[value.trim().toLowerCase()] : undefined;
  if (!op) throw new Error(`OPERATOR_UNSUPPORTED: ${path}=${JSON.stringify(value)}`);
  return op;
}

function booleanFields(value: unknown, keys: string, path: string): void {
  if (record(value)) for (const key of keys.split(/\s+/)) {
    if (value[key] !== undefined && typeof value[key] !== "boolean") {
      throw new Error(`EXECUTION_TYPE_MISMATCH: ${path}.${key}: expected boolean`);
    }
  }
}

function knownKeys(value: unknown, keys: string, path: string): void {
  if (record(value)) for (const key of Object.keys(value)) {
    if (!keys.split(/\s+/).includes(key)) throw new Error(`UNKNOWN_EXECUTION_KEY: ${path}.${key}`);
  }
}

// Same table as schema node_data.x-kind-keys; verified by contract test.
export const LEGACY_CANDLESTICK_DECORATION_KEYS = ["is_candlestick", "candlestick_alias", "candlestick_signal"];

export const NODE_DATA_KEYS_BY_KIND: Record<string, string> = {
  "trigger": "mode trigger open close",
  "indicator": "mode alias indicator_id params output benchmark_target series_target series_timeframe candle_reference candle_offset_bars param_group",
  "condition": "mode expression operator compare_scalar compare_operation logic condition_count series_target series_timeframe candle_reference candle_offset_bars left_type left_value left_price_field left_indicator_alias left_output left_fundamental_field left_session_field left_event_field left_series_target left_series_timeframe right_type right_value right_price_field right_indicator_alias right_output right_fundamental_field right_session_field right_event_field right_series_target right_series_timeframe",
  "state": "state_action variable write_expression write_mode state",
  "action": "mode action size_mode size_value sizing_basis sizing_value",
  "risk": "rule anchor max_bars after before",
  "flow": "flow position_states position_state bars"
};

export function normalizeDocument(doc: KisStrategyFile): KisStrategyFile {
  legacy_normalization(doc);
  legacy_risk_key_rejection(doc.risk);
  knownKeys(doc, "version metadata strategy risk watch_bot ui", "document");
  const strategy = doc.strategy;
  knownKeys(strategy, "id category version builder_mode position_sizing param_groups params state graph indicators candlesticks entry trading exit", "strategy");
  knownKeys(strategy.position_sizing, "basis value fixed_cash", "strategy.position_sizing");
  // legacy scalar param 정의 → {default}. 옛 risk 키 검사 뒤 구조 단계에서 한다(계약 「검사 순서·첫 오류」).
  mappingField(strategy.params, "strategy.params");
  for (const [name, value] of Object.entries(strategy.params || {})) {
    if (!record(value)) strategy.params![name] = { default: value as never };
  }
  for (const [name, definition] of Object.entries(strategy.params || {})) {
    knownKeys(definition, "default type options min max step title label description runtime_input group", `strategy.params.${name}`);
    booleanFields(definition, "runtime_input", `strategy.params.${name}`);
    definition.options?.forEach((option, i) => knownKeys(option, "value label", `strategy.params.${name}.options[${i}]`));
  }
  const counts = new Map<string, number>();
  const references = new Map<string, string[]>();
  const aliases = new Set<string>();
  for (const collection of ["indicators", "candlesticks"] as const) {
    (strategy[collection] || []).forEach((item, i) => {
      knownKeys(item, collection === "indicators" ? "id alias name note params output benchmark_target" : "id alias", `strategy.${collection}[${i}]`);
      if (typeof item.id !== "string") throw new Error(`EXECUTION_TYPE_MISMATCH: strategy.${collection}[${i}].id`);
      const original = item.id;
      item.id = String(resolveParamRef("strategy.indicators[].id", item.id, []).value ?? item.id);
      const count = (counts.get(item.id) || 0) + 1;
      counts.set(item.id, count);
      item.alias ||= `${item.id}_${count}`;
      if (aliases.has(item.alias)) throw new Error(`REFERENCE_AMBIGUOUS: strategy.${collection}[${i}].alias=${item.alias}`);
      aliases.add(item.alias);
      for (const ref of new Set([original, item.id])) references.set(ref, [...(references.get(ref) || []), item.alias]);
    });
  }
  for (const stage of ["entry", "trading", "exit"] as const) {
    const group = strategy[stage];
    if (!group) continue;
    knownKeys(group, "logic conditions", `strategy.${stage}`);
    group.logic ??= stage === "exit" ? "OR" : "AND";
    group.conditions?.forEach((condition, i) => {
      const path = `strategy.${stage}.conditions[${i}]`;
      indicator_output_normalization(condition, path);
      knownKeys(condition, "indicator operator compare_to value output compare_output compare_scalar compare_operation candlestick signal series_target series_timeframe candle_reference candle_offset_bars action sizing_basis sizing_value", path);
      if (!condition.candlestick) {
        if (typeof condition.indicator !== "string") throw new Error(`EXECUTION_TYPE_MISMATCH: ${path}.indicator`);
        const rhs = [condition.compare_to, condition.value].filter(v => v !== undefined && v !== null);
        if (rhs.length === 2) throw new Error(`RHS_AMBIGUOUS: ${path}`);
        if (rhs.length === 0) throw new Error(`RHS_MISSING: ${path}`);
        const scalar = condition.compare_scalar, op = condition.compare_operation;
        if ((op !== undefined && (scalar === undefined || !["mul", "div", "add", "sub"].includes(op))) || (scalar !== undefined && (typeof scalar !== "number" || !Number.isFinite(scalar)))) throw new Error(`COMPARE_OPERATION_INVALID: ${path}`);
        if (op === "div" && scalar === 0) throw new Error(`COMPARE_DIV_ZERO: ${path}`);
      }
      if (condition.operator !== undefined) condition.operator = operator_normalization(condition.operator, `${path}.operator`);
      if (condition.series_timeframe !== undefined) timeframe_normalization(condition.series_timeframe, `${path}.series_timeframe`);
      for (const key of ["indicator", "compare_to", "candlestick"] as const) {
        const ref = condition[key];
        if (typeof ref === "string" && !aliases.has(ref) && references.has(ref)) {
          const targets = references.get(ref)!;
          if (targets.length !== 1) throw new Error(`REFERENCE_AMBIGUOUS: ${path}.${key}=${ref}`);
          condition[key] = targets[0];
        }
      }
    });
  }
  knownKeys(strategy.state, "scope variables", "strategy.state");
  strategy.state?.variables?.forEach((v, i) => knownKeys(v, "id name value_type initial_value scope", `strategy.state.variables[${i}]`));
  const graph = strategy.graph;
  knownKeys(graph, "entry_trigger entrypoints nodes edges", "strategy.graph");
  graph?.entrypoints?.forEach((v, i) => knownKeys(v, "id trigger", `strategy.graph.entrypoints[${i}]`));
  graph?.edges?.forEach((v, i) => knownKeys(v, "id source target label branch", `strategy.graph.edges[${i}]`));
  graph?.nodes?.forEach((node, i) => {
    const path = `strategy.graph.nodes[${i}]`;
    knownKeys(node, "id kind title subtitle description position data", path);
    knownKeys(node.position, "x y", `${path}.position`);
    const data = node.data || {};
    const keys = NODE_DATA_KEYS_BY_KIND[node.kind];
    if (keys === undefined) throw new Error(`UNKNOWN_EXECUTION_KEY: ${path}.kind=${node.kind}`);
    // legacy_candlestick_decoration_normalization: legacy 캔들 장식 key 제거.
    if (node.kind === "condition") {
      for (const key of LEGACY_CANDLESTICK_DECORATION_KEYS) delete data[key];
    }
    for (const key of (LEGACY_BUILDER_DECORATION_KEYS[node.kind]?.split(/\s+/) || [])) delete data[key];
    knownKeys(data, keys, `${path}.data`);
    if (data.operator !== undefined) data.operator = operator_normalization(data.operator, `${path}.data.operator`);
    for (const key of ["series_timeframe", "left_series_timeframe", "right_series_timeframe"]) if (data[key] !== undefined) timeframe_normalization(data[key], `${path}.data.${key}`);
  });
  knownKeys(doc.risk, "stop_loss take_profit trailing_stop break_even max_position_size time_stop entry_window profit_protect regime_guard max_daily_buys_per_symbol", "risk");
  for (const [name, keys] of Object.entries({
    stop_loss: "enabled percent basis", take_profit: "enabled percent basis",
    trailing_stop: "enabled percent basis bull_percent activation_profit_pct", break_even: "enabled percent basis",
    time_stop: "enabled force_exit_at_hhmm", entry_window: "enabled allow_entry_after_hhmm allow_entry_before_hhmm allow_overnight",
    profit_protect: "enabled activation_profit_pct protect_profit_pct",
    regime_guard: "enabled bull_floor regime_lookback rsi_period trend_period bull_sell_fraction",
  })) {
    const value = doc.risk?.[name as keyof NonNullable<KisStrategyFile["risk"]>];
    mappingField(value, `risk.${name}`);
    knownKeys(value, keys, `risk.${name}`);
    booleanFields(value, "enabled allow_overnight", `risk.${name}`);
  }
  knownKeys(doc.watch_bot, "signal_timeframe time_window execution_costs note", "watch_bot");
  booleanFields(doc.watch_bot?.time_window, "allow_overnight", "watch_bot.time_window");
  knownKeys(doc.watch_bot?.time_window, "allow_entry_after_hhmm allow_entry_before_hhmm force_exit_at_hhmm allow_overnight", "watch_bot.time_window");
  knownKeys(doc.watch_bot?.execution_costs, "commission_rate_pct tax_rate_pct slippage_rate_pct", "watch_bot.execution_costs");
  if (doc.watch_bot?.signal_timeframe !== undefined) timeframe_normalization(doc.watch_bot.signal_timeframe, "watch_bot.signal_timeframe");
  return doc;
}
