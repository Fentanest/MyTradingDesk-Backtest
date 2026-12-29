import { resolveParamRef } from "./resolveParamRef";
import type { KisStrategyFile } from "./file-types";
import { PARAM_REF } from "./constants";
import { isPlainObject } from "../utils/runtime-guards";

// Historical graph output selectors were not consumed; do not turn them into overrides.
const LEGACY_BUILDER_DECORATION_KEYS: Record<string, string> = {"trigger": "strategy", "indicator": "display_name", "condition": "stage left_indicator_output right_indicator_output", "state": "scope", "action": "stage", "risk": "stop_loss take_profit trailing_stop time_stop entry_window adaptive_exit regime_guard"};

type ObjectValue = Record<string, unknown>;
const record = isPlainObject;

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
  // S1 확장: 정수 ≥ 1 / 유한 > 0 필드(enabled 와 무관하게 값이 있으면 범위를 본다).
  // R2 확장: 포트폴리오 위험 한도(값이 있으면 enabled 와 무관하게 범위를 본다).
  const range = (path: string, v: unknown, ok: (n: number) => boolean) => (present(v) && !(finiteNumber(v) && ok(v)) ? fail(path) : null);
  const r2 = range("max_open_positions", r.max_open_positions, (n) => Number.isInteger(n) && n >= 1)
    ?? range("daily_loss_limit_pct", r.daily_loss_limit_pct, (n) => n > 0 && n <= 100)
    ?? range("max_drawdown_limit_pct", r.max_drawdown_limit_pct, (n) => n > 0 && n <= 100)
    ?? range("min_cash_reserve_pct", r.min_cash_reserve_pct, (n) => n >= 0 && n < 100);
  if (r2) return r2;
  if (present(r.volatility_target)) {
    if (!record(r.volatility_target) || typeof r.volatility_target.enabled !== "boolean") return fail("volatility_target.enabled");
    const vt = r.volatility_target;
    const vtError = range("volatility_target.target_annual_pct", vt.target_annual_pct, (n) => n > 0)
      ?? range("volatility_target.lookback_bars", vt.lookback_bars, (n) => Number.isInteger(n) && n >= 3)
      ?? range("volatility_target.max_scale", vt.max_scale, (n) => n > 0);
    if (vtError) return vtError;
    if (vt.enabled) {
      for (const key of ["target_annual_pct", "lookback_bars", "max_scale"]) if (!present(vt[key])) return fail(`volatility_target.${key}`);
    }
  }
  const timeStop = record(r.time_stop) ? r.time_stop : {};
  const cooldown = record(r.reentry_cooldown) ? r.reentry_cooldown : {};
  for (const [path, v] of [
    ["max_scale_in_count", r.max_scale_in_count], ["time_stop.max_bars", timeStop.max_bars],
    ["time_stop.max_days", timeStop.max_days], ["reentry_cooldown.bars", cooldown.bars],
  ] as Array<[string, unknown]>) {
    if (present(v) && !(integer(v) && (v as number) >= 1)) return fail(path);
  }
  for (const block of ["stop_loss", "take_profit", "trailing_stop"]) {
    const config = record(r[block]) ? r[block] : {};
    if (present(config.atr_period) && !(integer(config.atr_period) && (config.atr_period as number) >= 1)) return fail(`${block}.atr_period`);
    for (const key of ["atr_multiplier", "r_multiple"]) {
      if (present(config[key]) && !(finiteNumber(config[key]) && (config[key] as number) > 0)) return fail(`${block}.${key}`);
    }
  }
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

/**
 * contracts/strategy/defaults.json 의 별칭 표(WTS·BT 공유 정본)와 같은 값. 계약 시험이 파일과
 * 100% 일치를 강제한다. 생략 허용 기본값은 STOP_LOSS_BASIS_DEFAULT 하나뿐이다.
 */
export const STOP_LOSS_BASIS_DEFAULT = "entry_pct";
export const STOP_LOSS_BASIS_ALIASES: Record<string, string> = {
  entry_pct: "entry_pct", equity_pct: "equity_pct", capital_pct: "equity_pct", account_pct: "equity_pct",
};
export const POSITION_SIZING_ALIASES: Record<string, string> = {
  equity_pct: "equity_pct", capital_pct: "equity_pct", cash_pct: "cash_pct", available_cash_pct: "cash_pct",
  fixed_cash: "fixed_cash", fixed_amount: "fixed_cash", fixed_qty: "fixed_qty", fixed_quantity: "fixed_qty",
  risk_pct: "risk_pct", atr_risk: "atr_risk",
};
const canonicalAlias = (table: Record<string, string>, raw: unknown): string | null => {
  if (typeof raw !== "string") return null;
  const key = raw.trim().toLowerCase();
  return Object.prototype.hasOwnProperty.call(table, key) ? table[key] : null;
};
export const canonicalSizingBasis = (raw: unknown) => canonicalAlias(POSITION_SIZING_ALIASES, raw);
export const canonicalStopLossBasis = (raw: unknown) => canonicalAlias(STOP_LOSS_BASIS_ALIASES, raw);

const positiveFinite = (v: unknown): boolean => finiteNumber(v) && v > 0;

/** #130: position_sizing 은 생략·null 만 미지정. 존재하면 Rust 와 같은 규칙으로 거절한다. */
export function positionSizingError(strategy: unknown): string | null {
  const sizing = record(strategy) ? strategy.position_sizing : undefined;
  if (sizing === undefined || sizing === null) return null;
  if (!record(sizing)) return "EXECUTION_TYPE_MISMATCH: strategy.position_sizing: expected mapping";
  const fail = (field: string) => `POSITION_SIZING_INVALID: strategy.position_sizing.${field}`;
  const present = (v: unknown) => v !== undefined && v !== null;
  const { fixed_cash: cash, basis, value } = sizing;
  if (present(cash) && !positiveFinite(cash)) return fail("fixed_cash");
  if (present(basis) && canonicalSizingBasis(basis) === null) return fail("basis");
  if (present(value) && !positiveFinite(value)) return fail("value");
  if (!present(basis) && (present(value) || !present(cash))) return fail("basis");
  if (!present(value) && present(basis)) return fail("value");
  // R2: atr_risk 는 value(≤100)·atr_period·atr_multiplier 모두 필수, 두 ATR 필드는 atr_risk 에서만 허용, fixed_cash 와 혼용 금지.
  const { atr_period: period, atr_multiplier: multiplier } = sizing;
  if (canonicalSizingBasis(basis) === "atr_risk") {
    if (present(cash)) return fail("fixed_cash");
    if ((value as number) > 100) return fail("value");
    if (!(integer(period) && period >= 1)) return fail("atr_period");
    if (!positiveFinite(multiplier)) return fail("atr_multiplier");
  } else {
    if (present(period)) return fail("atr_period");
    if (present(multiplier)) return fail("atr_multiplier");
  }
  return null;
}

/**
 * O1: `strategy.order` 검사. 생략·null 은 기존 시장가 그대로다. 대소문자·공백은 정규화한 값으로 판정한다.
 * 오류는 `ORDER_FIELD_INVALID: strategy.order.<필드>`(Rust·Python 과 같은 규칙).
 */
export function strategyOrderError(strategy: unknown): string | null {
  const order = record(strategy) ? strategy.order : undefined;
  if (order === undefined || order === null) return null;
  if (!record(order)) return "EXECUTION_TYPE_MISMATCH: strategy.order: expected mapping";
  const fail = (field: string) => `ORDER_FIELD_INVALID: strategy.order.${field}`;
  const has = (key: string) => key in order;
  const text = (key: string, upper: boolean): string | null => {
    const v = order[key];
    return typeof v === "string" ? (upper ? v.trim().toUpperCase() : v.trim().toLowerCase()) : null;
  };
  const kind = has("type") ? text("type", false) : "market";
  if (kind !== "market" && kind !== "limit" && kind !== "stop") return fail("type");
  if (has("time_in_force") && !["BAR", "DAY"].includes(text("time_in_force", true) ?? "")) return fail("time_in_force");
  const pct = order.offset_pct;
  const ticks = order.offset_ticks;
  if (has("offset_pct") && !(finiteNumber(pct) && pct >= -20 && pct <= 20)) return fail("offset_pct");
  if (has("offset_ticks") && !(finiteNumber(ticks) && Number.isInteger(ticks) && ticks >= -500 && ticks <= 500)) return fail("offset_ticks");
  if (kind === "market") {
    for (const key of ["offset_pct", "offset_ticks", "time_in_force"]) if (has(key)) return fail(key);
    return null;
  }
  if (has("offset_pct") && has("offset_ticks")) return fail("offset_ticks");
  if (kind === "stop" && ((!has("offset_pct") && !has("offset_ticks")) || pct === 0 || ticks === 0)) {
    return fail(has("offset_ticks") ? "offset_ticks" : "offset_pct");
  }
  return null;
}

/** O1: type·time_in_force 의 대소문자·공백을 정규형(`limit`·`DAY`)으로 맞춘다. 검사는 strategyOrderError. */
function normalizeStrategyOrder(strategy: ObjectValue): void {
  const order = strategy.order;
  if (!record(order)) return;
  knownKeys(order, "type offset_pct offset_ticks time_in_force", "strategy.order");
  if (typeof order.type === "string") order.type = order.type.trim().toLowerCase();
  if (typeof order.time_in_force === "string") order.time_in_force = order.time_in_force.trim().toUpperCase();
}

/** S1 확장 기준(atr·r_multiple) 정규화 공용 규칙. */
export function normalizeExtendedBasis(
  basis: unknown,
  { block, allowRMultiple = true }: { block?: string; allowRMultiple?: boolean } = {},
): "atr" | "r_multiple" | null {
  const key = typeof basis === "string" ? basis.trim().toLowerCase() : null;
  if (key === "atr" && block !== "break_even") return "atr";
  if (key === "r_multiple" && allowRMultiple && (block === undefined || block === "take_profit")) return "r_multiple";
  return null;
}

/** #130: 존재하는 risk 블록은 enabled 필수, 켜졌으면 percent(atr 은 atr_period·atr_multiplier, r_multiple 은 r_multiple+켜진 손절) 필수, basis 는 별칭 표 또는 S1 확장. */
export function riskBlockRequiredError(risk: unknown): string | null {
  const r = record(risk) ? risk : {};
  const absent = (v: unknown) => v === undefined || v === null;
  for (const block of ["stop_loss", "take_profit", "trailing_stop", "break_even"]) {
    const config = r[block];
    if (config === undefined || config === null || !record(config)) continue;
    const fail = (field: string) => `RISK_FIELD_INVALID: risk.${block}.${field}`;
    if (typeof config.enabled !== "boolean") return fail("enabled");
    const mode = normalizeExtendedBasis(config.basis, {
      block,
      allowRMultiple: block === "take_profit",
    });
    if (mode === null && !absent(config.basis) && canonicalStopLossBasis(config.basis) === null) return fail("basis");
    if (!config.enabled) continue;
    if (mode === "atr") {
      if (absent(config.atr_period)) return fail("atr_period");
      if (absent(config.atr_multiplier)) return fail("atr_multiplier");
    } else if (mode === "r_multiple") {
      const stop = record(r.stop_loss) ? r.stop_loss : {};
      if (absent(config.r_multiple) || stop.enabled !== true) return fail("r_multiple");
    } else if (absent(config.percent)) return fail("percent");
  }
  const cooldown = record(r.reentry_cooldown) ? r.reentry_cooldown : null;
  if (cooldown) {
    if (cooldown.enabled === true && absent(cooldown.bars)) return "RISK_FIELD_INVALID: risk.reentry_cooldown.bars";
    if (!absent(cooldown.after) && cooldown.after !== "any_exit" && cooldown.after !== "loss_exit") return "RISK_FIELD_INVALID: risk.reentry_cooldown.after";
  }
  return null;
}

/** #130: 그래프 risk 노드는 짝이 되는 설정이 있어야 한다. */
export function graphRiskNodeError(doc: KisStrategyFile): string | null {
  const nodes: unknown[] = Array.isArray(doc.strategy?.graph?.nodes) ? doc.strategy.graph.nodes : [];
  const r: ObjectValue = record(doc.risk) ? doc.risk : {};
  const enabled = (b: unknown) =>
    record(b) && b.enabled === true &&
    ((b.percent !== undefined && b.percent !== null) || (typeof b.basis === "string" && ["atr", "r_multiple"].includes(b.basis.trim().toLowerCase())));
  const nonEmpty = (v: unknown) => typeof v === "string" && v.trim() !== "";
  const edges: unknown[] = Array.isArray(doc.strategy?.graph?.edges) ? doc.strategy.graph.edges : [];
  const sources = new Set(edges.map((e) => (record(e) ? e.source : undefined)));
  for (const node of nodes) {
    // 나가는 간선이 없는 risk 노드(빌더의 표시용 risk_rules)는 주문을 일으키거나 막지 못한다.
    if (!record(node) || node.kind !== "risk" || !sources.has(node.id)) continue;
    const data: ObjectValue = record(node.data) ? node.data : {};
    const rule = nonEmpty(data.rule) ? (data.rule as string).trim() : null;
    let paired = false;
    if (rule === "stop_loss" || rule === "take_profit" || rule === "trailing_stop" || rule === "break_even") paired = enabled(r[rule]);
    else if (rule === "time_stop") {
      const ts = record(r.time_stop) ? r.time_stop : {};
      paired =
        (finiteNumber(data.max_bars) && data.max_bars >= 1) ||
        (finiteNumber(ts.max_bars) && ts.max_bars >= 1) ||
        (finiteNumber(ts.max_days) && ts.max_days >= 1);
    }
    else if (rule === "time_window_guard") paired = nonEmpty(data.after) || nonEmpty(data.before);
    if (!paired) return `RISK_NODE_CONFIG_MISSING: strategy.graph.nodes.${String(node.id)}: rule=${rule ?? "<missing>"}`;
  }
  return null;
}

/** 가져오기의 교차 검사 단계(구조 검사 뒤): RISK_FIELD_INVALID → STATE_SEMANTICS_UNRESOLVED → sizing·risk 필수·그래프 짝. */
export function validateDocumentSemantics(doc: KisStrategyFile): void {
  const error = riskFieldError(doc.risk) ?? stateSemanticsError(doc.strategy)
    ?? positionSizingError(doc.strategy) ?? strategyOrderError(doc.strategy) ?? riskBlockRequiredError(doc.risk) ?? graphRiskNodeError(doc);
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
    between: "between", rising: "rising", falling: "falling",
  };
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
  "condition": "mode expression operator compare_scalar compare_operation logic condition_count series_target series_timeframe candle_reference candle_offset_bars left_type left_value left_price_field left_indicator_alias left_output left_fundamental_field left_session_field left_event_field left_series_target left_series_timeframe right_type right_value right_price_field right_indicator_alias right_output right_fundamental_field right_session_field right_event_field right_series_target right_series_timeframe left_calendar_field right_calendar_field low_type low_value low_price_field low_indicator_alias low_output low_fundamental_field low_session_field low_event_field low_series_target low_series_timeframe low_calendar_field high_type high_value high_price_field high_indicator_alias high_output high_fundamental_field high_session_field high_event_field high_series_target high_series_timeframe high_calendar_field negate temporal_kind temporal_bars lookback_bars slope_bars",
  "state": "state_action variable write_expression write_mode state",
  "action": "mode action size_mode size_value sizing_basis sizing_value",
  "risk": "rule anchor max_bars after before",
  "flow": "flow position_states position_state bars"
};

const MAX_CONDITION_GROUP_DEPTH = 4;
const paramRef = (v: unknown): boolean => typeof v === "string" && PARAM_REF.test(v);
const intInRange = (v: unknown, min: number): boolean => (integer(v) && (v as number) >= min && (v as number) <= 2000) || paramRef(v);
const present = (v: unknown): boolean => v !== undefined && v !== null;

/** 스테이지 그룹 재귀 정규화. 루트=깊이 1, 최대 4(초과=CONDITION_GROUP_DEPTH_EXCEEDED). */
function normalizeConditionGroup(
  group: ObjectValue, path: string, depth: number, defaultLogic: "AND" | "OR",
  aliases: Set<string>, references: Map<string, string[]>,
): void {
  if (depth > MAX_CONDITION_GROUP_DEPTH) throw new Error(`CONDITION_GROUP_DEPTH_EXCEEDED: ${path}`);
  knownKeys(group, "logic negate conditions groups", path);
  booleanFields(group, "negate", path);
  group.logic ??= defaultLogic;
  const conditions = group.conditions as unknown[] | undefined;
  if (conditions !== undefined && conditions !== null && !Array.isArray(conditions)) throw new Error(`EXECUTION_TYPE_MISMATCH: ${path}.conditions: expected sequence`);
  conditions?.forEach((condition, i) => normalizeCondition(condition as ObjectValue, `${path}.conditions[${i}]`, aliases, references));
  const groups = group.groups as unknown[] | undefined;
  if (groups !== undefined && groups !== null && !Array.isArray(groups)) throw new Error(`EXECUTION_TYPE_MISMATCH: ${path}.groups: expected sequence`);
  groups?.forEach((child, i) => {
    if (!record(child)) throw new Error(`EXECUTION_TYPE_MISMATCH: ${path}.groups[${i}]: expected mapping`);
    normalizeConditionGroup(child, `${path}.groups[${i}]`, depth + 1, defaultLogic, aliases, references);
  });
}

const RHS_KEYS = ["compare_to", "value"];

function normalizeCondition(condition: ObjectValue, path: string, aliases: Set<string>, references: Map<string, string[]>): void {
  indicator_output_normalization(condition, path);
  knownKeys(condition, "indicator operator compare_to value compare_low compare_high output compare_output compare_low_output compare_high_output compare_scalar compare_operation candlestick signal negate temporal lookback_bars slope_bars series_target series_timeframe candle_reference candle_offset_bars action sizing_basis sizing_value", path);
  booleanFields(condition, "negate", path);
  // 연산자 별칭은 RHS 검사 모양을 정한다. 잘못된 연산자는 아래 operator_normalization 이 기존 순서대로 거절한다.
  let kind: string | undefined;
  try { kind = condition.operator === undefined ? undefined : operator_normalization(condition.operator, `${path}.operator`); } catch { kind = undefined; }
  const between = kind === "between", trend = kind === "rising" || kind === "falling";
  if (!condition.candlestick) {
    if (typeof condition.indicator !== "string") throw new Error(`EXECUTION_TYPE_MISMATCH: ${path}.indicator`);
    const rhs = RHS_KEYS.filter(k => present(condition[k]));
    if (between) {
      if (!present(condition.compare_low) || !present(condition.compare_high)) throw new Error(`BETWEEN_BOUNDS_MISSING: ${path}`);
      if (rhs.length > 0) throw new Error(`RHS_AMBIGUOUS: ${path}`);
      if (condition.compare_scalar !== undefined || condition.compare_operation !== undefined) throw new Error(`BETWEEN_SCALAR_UNSUPPORTED: ${path}`);
      if (finiteNumber(condition.compare_low) && finiteNumber(condition.compare_high) && condition.compare_low > condition.compare_high) throw new Error(`BETWEEN_BOUNDS_INVALID: ${path}`);
    } else if (!trend) {
      if (rhs.length === 2) throw new Error(`RHS_AMBIGUOUS: ${path}`);
      if (rhs.length === 0) throw new Error(`RHS_MISSING: ${path}`);
      const scalar = condition.compare_scalar, op = condition.compare_operation;
      if ((op !== undefined && (scalar === undefined || !["mul", "div", "add", "sub"].includes(op as string))) || (scalar !== undefined && (typeof scalar !== "number" || !Number.isFinite(scalar)))) throw new Error(`COMPARE_OPERATION_INVALID: ${path}`);
      if (op === "div" && scalar === 0) throw new Error(`COMPARE_DIV_ZERO: ${path}`);
    }
  }
  if (!between && !trend && ["compare_low", "compare_high", "compare_low_output", "compare_high_output"].some(k => condition[k] !== undefined)) {
    throw new Error(`BETWEEN_BOUNDS_UNEXPECTED: ${path}`);
  }
  if (condition.operator !== undefined) condition.operator = operator_normalization(condition.operator, `${path}.operator`);
  if (condition.temporal !== undefined) {
    const t = condition.temporal;
    if (!record(t) || !["within_bars", "consecutive_bars"].includes(t.kind as string) || !intInRange(t.bars, 1)) throw new Error(`TEMPORAL_INVALID: ${path}`);
    knownKeys(t, "kind bars", `${path}.temporal`);
  }
  if (trend) {
    if (!intInRange(condition.lookback_bars, 2) || condition.lookback_bars === undefined) throw new Error(`TREND_LOOKBACK_INVALID: ${path}`);
  } else if (condition.lookback_bars !== undefined) {
    throw new Error(`TREND_LOOKBACK_UNEXPECTED: ${path}`);
  }
  if (condition.slope_bars !== undefined && (condition.candlestick || !intInRange(condition.slope_bars, 2))) throw new Error(`SLOPE_BARS_INVALID: ${path}`);
  if (trend && ["compare_to", "value", "compare_low", "compare_high", "compare_low_output", "compare_high_output", "compare_scalar", "compare_operation"].some(k => condition[k] !== undefined)) {
    throw new Error(`RHS_UNEXPECTED: ${path}`);
  }
  if (condition.series_timeframe !== undefined) timeframe_normalization(condition.series_timeframe, `${path}.series_timeframe`);
  for (const key of ["indicator", "compare_to", "compare_low", "compare_high", "candlestick"]) {
    const ref = condition[key];
    if (typeof ref === "string" && !aliases.has(ref) && references.has(ref)) {
      const targets = references.get(ref)!;
      if (targets.length !== 1) throw new Error(`REFERENCE_AMBIGUOUS: ${path}.${key}=${ref}`);
      condition[key] = targets[0];
    }
  }
}

export function normalizeDocument(doc: KisStrategyFile): KisStrategyFile {
  legacy_normalization(doc);
  legacy_risk_key_rejection(doc.risk);
  knownKeys(doc, "version metadata strategy risk watch_bot ui", "document");
  const strategy = doc.strategy;
  knownKeys(strategy, "id category version builder_mode position_sizing order param_groups params state graph indicators candlesticks entry trading exit", "strategy");
  knownKeys(strategy.position_sizing, "basis value fixed_cash atr_period atr_multiplier", "strategy.position_sizing");
  normalizeStrategyOrder(strategy as unknown as ObjectValue);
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
    normalizeConditionGroup(group, `strategy.${stage}`, 1, stage === "exit" ? "OR" : "AND", aliases, references);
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
    booleanFields(data, "negate", `${path}.data`);
    for (const key of ["series_timeframe", "left_series_timeframe", "right_series_timeframe", "low_series_timeframe", "high_series_timeframe"]) if (data[key] !== undefined) timeframe_normalization(data[key], `${path}.data.${key}`);
  });
  knownKeys(doc.risk, "stop_loss take_profit trailing_stop break_even max_position_size time_stop entry_window profit_protect regime_guard max_daily_buys_per_symbol reentry_cooldown max_scale_in_count max_open_positions daily_loss_limit_pct max_drawdown_limit_pct min_cash_reserve_pct volatility_target", "risk");
  knownKeys(record(doc.risk) ? doc.risk.volatility_target : undefined, "enabled target_annual_pct lookback_bars max_scale", "risk.volatility_target");
  for (const [name, keys] of Object.entries({
    stop_loss: "enabled percent basis atr_period atr_multiplier", take_profit: "enabled percent basis atr_period atr_multiplier r_multiple",
    trailing_stop: "enabled percent basis bull_percent activation_profit_pct atr_period atr_multiplier", break_even: "enabled percent basis",
    time_stop: "enabled force_exit_at_hhmm max_bars max_days", reentry_cooldown: "enabled bars after", entry_window: "enabled allow_entry_after_hhmm allow_entry_before_hhmm allow_overnight",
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

const HHMM_COLON_RE = /^(?:[01][0-9]|2[0-3]):[0-5][0-9]$/;
const HHMM_COMPACT_RE = /^(?:[01][0-9]|2[0-3])[0-5][0-9]$/;

/**
 * Canonicalize HH:MM time strings for YAML risk/watch_bot fields matching `$defs/hhmm`.
 * - `undefined`, `null`, empty or whitespace-only -> `undefined` (omit from YAML).
 * - Valid `"HH:MM"` (00:00..23:59) -> `"HH:MM"`.
 * - Valid 4-digit `"HHMM"` (0000..2359, e.g. `"1515"`, `"0905"`) -> `"15:15"`, `"09:05"`.
 * - Invalid non-empty string (e.g. `"2599"`, `"25:99"`, `"99"`, `"abc"`) -> preserved trimmed as-is
 *   so backend schema validation rejects invalid times.
 */
export function canonicalizeHhmm(raw?: string | number | null): string | undefined {
  if (raw === undefined || raw === null) return undefined;
  const trimmed = String(raw).trim();
  if (trimmed === "") return undefined;
  if (HHMM_COLON_RE.test(trimmed)) return trimmed;
  if (HHMM_COMPACT_RE.test(trimmed)) return `${trimmed.slice(0, 2)}:${trimmed.slice(2, 4)}`;
  return trimmed;
}

export function isValidOrEmptyHhmm(raw?: string | null): boolean {
  if (raw === undefined || raw === null) return true;
  const trimmed = raw.trim();
  if (trimmed === "") return true;
  return HHMM_COLON_RE.test(trimmed) || HHMM_COMPACT_RE.test(trimmed);
}

export function humanizeYamlBuildError(err: unknown): string {
  const markLine = (err as { mark?: { line?: unknown } } | null)?.mark?.line;
  if (typeof markLine === "number" && Number.isInteger(markLine) && markLine >= 0) {
    return `YAML 문법 오류입니다 (${markLine + 1}행). 들여쓰기와 콜론(:) 형식을 확인해 주세요.`;
  }
  const raw = (err instanceof Error ? err.message : typeof err === "string" ? err : "").trim();
  const code = raw.split(":", 1)[0]?.trim() ?? "";
  switch (code) {
    case "BETWEEN_BOUNDS_INVALID":
      return "범위(사이) 조건의 하한은 상한 이하의 값이어야 합니다.";
    case "BETWEEN_BOUNDS_MISSING":
      return "범위(사이) 조건의 하한과 상한을 모두 입력해 주세요.";
    case "BETWEEN_SCALAR_UNSUPPORTED":
      return "범위(사이) 조건에는 우변 배수/보정을 함께 사용할 수 없습니다.";
    case "BETWEEN_BOUNDS_UNEXPECTED":
      return "범위(사이) 외의 조건에는 하한·상한을 지정할 수 없습니다.";
    case "TREND_LOOKBACK_INVALID":
      return "연속 상승·하락 봉 수는 2~2000 사이의 정수 또는 $매개변수여야 합니다.";
    case "TREND_LOOKBACK_UNEXPECTED":
      return "연속 상승·하락 외의 조건에는 연속 봉 수(lookback_bars)를 지정할 수 없습니다.";
    case "SLOPE_BARS_INVALID":
      return "좌변 기울기 봉 수는 2~2000 사이의 정수 또는 $매개변수여야 합니다.";
    case "COMPARE_DIV_ZERO":
      return "나누기(÷) 보정값에는 0을 사용할 수 없습니다.";
    case "COMPARE_OPERATION_INVALID":
      return "우변 보정값을 유효한 숫자로 입력해 주세요.";
    case "TEMPORAL_INVALID":
      return "시간 조건(연속·이내) 봉 수는 1~2000 사이의 정수 또는 $매개변수여야 합니다.";
    case "RHS_MISSING":
      return "비교할 기준값(우변)을 입력해 주세요.";
    case "RHS_AMBIGUOUS":
      return "비교 기준값(compare_to / value)은 하나만 지정해 주세요.";
    case "RHS_UNEXPECTED":
      return "연속 상승·하락 조건에는 비교 기준값을 지정할 수 없습니다.";
    case "TIMEFRAME_UNSUPPORTED":
      return "봉 주기 형식을 확인해 주세요(예: 1m, 5m, 1d).";
    case "SCHEMA_VERSION_UNSUPPORTED":
      return "지원하지 않는 전략 파일 버전입니다(1.0~1.2만 지원).";
    case "RISK_LEGACY_KEY_REMOVED":
      return "더 이상 사용하지 않는 이전 버전 위험 관리 항목이 포함되어 있습니다.";
    case "RISK_FIELD_INVALID":
      return "위험 관리 설정값의 범위 또는 필수 항목을 확인해 주세요.";
    case "RISK_NODE_CONFIG_MISSING":
      return "그래프 위험 관리 노드에 짝이 되는 보호 규칙 설정이 없습니다.";
    case "POSITION_SIZING_INVALID":
      return "진입 비중·수량(position_sizing) 설정값을 확인해 주세요.";
    case "ORDER_FIELD_INVALID":
      return "주문 방식(strategy.order) 설정값을 확인해 주세요.";
    case "STATE_SEMANTICS_UNRESOLVED":
      return "상태 변수 범위(per_symbol) 또는 저장 방식을 확인해 주세요.";
    case "UNKNOWN_EXECUTION_KEY":
      return "알 수 없는 전략 설정 키가 포함되어 있습니다.";
    case "OPERATOR_UNSUPPORTED":
      return "지원하지 않는 비교 연산자입니다.";
    case "EXECUTION_TYPE_MISMATCH":
      return "전략 항목의 자료형(숫자·문자열·목록·매핑)이 올바르지 않습니다.";
    case "REFERENCE_AMBIGUOUS":
      return "중복되거나 모호한 지표 별칭(alias)이 있습니다.";
    case "CONDITION_GROUP_DEPTH_EXCEEDED":
      return "조건 괄호 중첩 깊이는 최대 4단계까지 허용됩니다.";
    case "OUTPUT_ALIAS_CONFLICT":
      return "지표 출력(output) 지정이 서로 충돌합니다.";
    default:
      if (/[가-힣]/.test(raw)) return raw;
      if (/metadata\.name\s+is\s+required/i.test(raw)) return "전략 이름(metadata.name)을 입력해 주세요.";
      if (/at least one of strategy\.entry/i.test(raw)) return "매수·분할·매도 조건 또는 그래프 노드를 하나 이상 추가해 주세요.";
      return "입력 중인 조건 값을 확인해 주세요.";
  }
}

export function humanizeServerValidationError(err: unknown): string {
  const markLine = (err as { mark?: { line?: unknown } } | null)?.mark?.line;
  if (typeof markLine === "number" && Number.isInteger(markLine) && markLine >= 0) {
    return `YAML 문법 오류입니다 (${markLine + 1}행). 들여쓰기와 콜론(:) 형식을 확인해 주세요.`;
  }
  const raw = (err instanceof Error ? err.message : typeof err === "string" ? err : "").trim();
  if (!raw) return "전략 내용을 확인해 주세요.";
  if (/[가-힣]/.test(raw)) return raw;
  const posMatch = raw.match(/UNKNOWN_POSITION_FIELD:\s*([^\s,)]+)/i);
  if (posMatch) {
    return `지원하지 않는 포지션 항목(${posMatch[1]})이 수식에 사용되었습니다. 지원 항목(position.pnl_pct, position.bars_held, position.quantity 등)을 확인해 주세요. (${raw})`;
  }
  if (/^EXPRESSION_INVALID:/i.test(raw)) {
    return `수식 조건 오류입니다: ${raw.replace(/^EXPRESSION_INVALID:\s*/i, "")}`;
  }
  if (/references unknown (node|state variable|param group)/i.test(raw)) {
    return `그래프·상태·매개변수 참조 오류입니다 (${raw})`;
  }
  if (/duplicate (graph node|graph edge|graph entrypoint|state variable|param group)/i.test(raw)) {
    return `중복된 식별자가 있습니다 (${raw})`;
  }
  if (/metadata\.name\s+is\s+required/i.test(raw)) {
    return "전략 이름(metadata.name)을 입력해 주세요.";
  }
  if (/at least one of strategy\.entry/i.test(raw)) {
    return "매수·분할·매도 조건 또는 그래프 노드를 하나 이상 추가해 주세요.";
  }
  const code = raw.split(":", 1)[0]?.trim() ?? "";
  const ko = humanizeYamlBuildError(code);
  if (ko !== "입력 중인 조건 값을 확인해 주세요.") {
    return raw.includes(":") ? `${ko} (${raw})` : ko;
  }
  return `서버 검증에서 거절되었습니다: ${raw}`;
}
