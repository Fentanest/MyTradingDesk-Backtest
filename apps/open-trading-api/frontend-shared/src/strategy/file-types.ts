export type ParamValue = string | number | boolean | null | ParamValue[] | { [key: string]: ParamValue };

/**
 * 파일 Import/Export 타입 정의
 */

export interface Template {
  id: string;
  name: string;
  description: string;
  category: string;
  tags: string[];
}

export interface TemplateListResponse {
  success: boolean;
  data: Template[];
  total: number;
}

export interface TemplateDetailResponse {
  success: boolean;
  data: {
    id: string;
    name: string;
    yaml: string;
  };
}

export interface ImportResult {
  success: boolean;
  data: {
    id: string;
    storage_id?: string;
    source_sha256?: string;
    name: string;
    category: string;
    description: string;
    definition: Record<string, unknown>;
  };
  message?: string;
}

export interface ValidationResult {
  success: boolean;
  data: {
    id: string;
    name: string;
    valid: boolean;
    errors: string[];
  };
}

export interface StrategyCheckError {
  code: string;
  path: string;
  message: string;
}
export interface StrategyCheckContext {
  params?: Record<string, unknown>;
  interval?: string;
  market?: string;
  symbols?: string[];
  session?: string;
  venue?: string;
  start_date?: string;
  end_date?: string;
  [key: string]: unknown;
}
export interface WtsCompatibilityIssue {
  code: string;
  path: string;
  message: string;
}
export interface WtsCompatibilityResult {
  status: "compatible" | "warning" | "incompatible";
  signal_timeframe: string;
  blockers: WtsCompatibilityIssue[];
  warnings: WtsCompatibilityIssue[];
}
export interface StrategyCheckResult {
  source_hash: string;
  context_hash: string;
  wts_compatibility?: WtsCompatibilityResult | null;
  document: { valid: boolean; first_error?: StrategyCheckError } | null;
  execution: {
    target: "rust" | "lean";
    status: "supported" | "unsupported" | "needs_context" | "unavailable";
    first_error?: StrategyCheckError;
  } | null;
}

export interface YamlConditionDef {
  indicator?: string;
  operator?: string;
  compare_to?: string | number | boolean;
  value?: string | number | boolean;
  output?: string;
  indicator_output?: string;
  compare_output?: string;
  compare_low?: string | number | boolean;
  compare_high?: string | number | boolean;
  compare_low_output?: string;
  compare_high_output?: string;
  negate?: boolean;
  temporal?: { kind: "within_bars" | "consecutive_bars"; bars: number | string };
  lookback_bars?: number | string;
  slope_bars?: number | string;
  compare_scalar?: number;
  compare_operation?: "mul" | "div" | "add" | "sub";
  series_target?: string;
  series_timeframe?: string;
  candle_reference?: "forming" | "last_closed" | "closed_offset" | `$${string}`;
  candle_offset_bars?: number | string | null;
  action?: "none" | "scale_in" | "scale_out";
  sizing_basis?:
    | "strategy_default"
    | "fixed_quantity"
    | "available_cash_pct"
    | "entry_quantity_pct"
    | "holding_quantity_pct";
  sizing_value?: number | string;
  candlestick?: string;
  signal?: "bullish" | "bearish" | "detected";
}

export interface YamlConditionGroupDef {
  logic?: "AND" | "OR";
  negate?: boolean;
  conditions?: Array<YamlConditionDef>;
  groups?: Array<YamlConditionGroupDef>;
}

export interface KisStrategyParamDef {
  default?: ParamValue;
  options?: Array<{value: ParamValue; label?: string}>;
  min?: number;
  max?: number;
  step?: number;
  type?: "int" | "float" | "number" | "string" | "boolean" | "select";
  description?: string;
  label?: string;
  title?: string;
  runtime_input?: boolean;
  group?: string;
}

export interface KisStrategyFile {
  version: string;
  metadata: {
    name: string;
    description: string;
    author?: string;
    tags: string[];
    created_at?: string;
    updated_at?: string;
    [key: string]: unknown;
  };
  strategy: {
    id: string;
    category: string;
    version?: number;
    builder_mode?: "algorithm_graph" | "stage_builder";
    // 느슨한 string 이다 — 손으로 쓴 YAML 에 `capital_pct` 같은 별칭이 올 수
    // 있고, 유니온으로 좁히면 유효한 파일을 타입에서 거부하게 된다.
    position_sizing?: { basis?: string; value?: number; fixed_cash?: number; atr_period?: number; atr_multiplier?: number };
    /** O1: 전략 단위 주문 유형. 생략 = market. */
    order?: {
      type?: "market" | "limit" | "stop";
      offset_pct?: number;
      offset_ticks?: number;
      time_in_force?: "BAR" | "DAY";
    };
    param_groups?:
      | Array<{
          id: string;
          title: string;
          description?: string;
        }>
      | Record<
          string,
          {
            title: string;
            description?: string;
          }
        >;
    params?: Record<string, KisStrategyParamDef>;
    state?: {
      scope?: "per_symbol" | "strategy";
      variables?: Array<{
        id: string;
        name: string;
        value_type: "number" | "string" | "boolean";
        initial_value: ParamValue;
        scope: "per_symbol" | "strategy";
      }>;
    };
    graph?: {
      entry_trigger?: string;
      entrypoints?: Array<{
        id: string;
        trigger: string;
      }>;
      nodes?: Array<{
        id: string;
        kind: "trigger" | "indicator" | "condition" | "state" | "action" | "risk" | "flow";
        title: string;
        subtitle?: string;
        description?: string;
        position: { x: number; y: number };
        data?: Record<string, unknown>;
      }>;
      edges?: Array<{
        id: string;
        source: string;
        target: string;
        label?: string;
        branch?: "default" | "true" | "false" | "loop";
      }>;
    };
    indicators: Array<{
      id: string;
      alias?: string;
      name?: string;
      note?: string;
      params: Record<string, ParamValue>;
      output?: string;
      benchmark_target?: string;
    }>;
    candlesticks?: Array<{
      id: string;
      alias: string;
    }>;
    entry: {
      logic?: "AND" | "OR";
      conditions: Array<YamlConditionDef>;
      negate?: boolean;
      groups?: Array<YamlConditionGroupDef>;
    };
    trading?: {
      logic?: "AND" | "OR";
      conditions: Array<YamlConditionDef>;
    };
    exit: {
      logic?: "AND" | "OR";
      conditions: Array<YamlConditionDef>;
      negate?: boolean;
      groups?: Array<YamlConditionGroupDef>;
    };
  };
  risk?: {
    max_position_size?: number;
    stop_loss?: { enabled: boolean; percent?: number; basis?: string; atr_period?: number; atr_multiplier?: number };
    take_profit?: { enabled: boolean; percent?: number; basis?: "entry_pct" | "equity_pct" | "atr" | "r_multiple"; atr_period?: number; atr_multiplier?: number; r_multiple?: number };
    trailing_stop?: {
      enabled: boolean;
      percent?: number;
      basis?: "entry_pct" | "equity_pct" | "atr";
      atr_period?: number;
      atr_multiplier?: number;
      bull_percent?: number;
      activation_profit_pct?: number;
    };
    break_even?: { enabled: boolean; percent: number; basis?: "entry_pct" | "equity_pct" };
    time_stop?: { enabled: boolean; force_exit_at_hhmm?: string; max_bars?: number; max_days?: number };
    reentry_cooldown?: { enabled: boolean; bars?: number; after?: "any_exit" | "loss_exit" };
    max_scale_in_count?: number;
    max_open_positions?: number;
    daily_loss_limit_pct?: number;
    max_drawdown_limit_pct?: number;
    min_cash_reserve_pct?: number;
    volatility_target?: { enabled: boolean; target_annual_pct?: number; lookback_bars?: number; max_scale?: number };
    entry_window?: {
      enabled: boolean;
      allow_entry_after_hhmm: string;
      allow_entry_before_hhmm: string;
      allow_overnight: boolean;
    };
    profit_protect?: {
      enabled: boolean;
      activation_profit_pct?: number;
      protect_profit_pct?: number;
    };
    regime_guard?: {
      enabled: boolean;
      bull_floor?: number;
      regime_lookback?: number;
      rsi_period?: number;
      trend_period?: number;
      bull_sell_fraction?: number;
    };
    max_daily_buys_per_symbol?: number;
  };
  watch_bot?: {
    signal_timeframe?: string;
    time_window?: {
      allow_entry_after_hhmm?: string;
      allow_entry_before_hhmm?: string;
      force_exit_at_hhmm?: string;
      allow_overnight?: boolean;
    };
    note?: string;
    execution_costs?: { commission_rate_pct?: number; tax_rate_pct?: number; slippage_rate_pct?: number };
  };
  ui?: {
    [key: string]: unknown;
    canvas?: {
      x?: number;
      y?: number;
      zoom?: number;
      positions?: Record<string, { x: number; y: number }>;
    };
  };
}
