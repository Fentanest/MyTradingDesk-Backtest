/**
 * Signal Types
 */

export type SignalAction = "BUY" | "SELL" | "HOLD" | "ERROR";
export type CanonicalStrategyTimeframe =
  | "1m"
  | "3m"
  | "5m"
  | "10m"
  | "15m"
  | "30m"
  | "60m"
  | "120m"
  | "240m"
  | "1d"
  | "1w"
  | "1mo"
  | "1y";
export type LegacyStrategyTimeframe = "daily" | "minute";
export type StrategyTimeframe =
  | CanonicalStrategyTimeframe
  | LegacyStrategyTimeframe;

export interface Signal {
  stock_code: string;
  stock_name: string;
  action: SignalAction;
  strength: number;
  reason: string;
  target_price?: number;
}

// Alias for API response
export interface SignalResult {
  code: string;
  name: string;
  action: SignalAction;
  strength: number;
  reason: string;
  target_price?: number;
}

import type { BuilderGraphTrigger, BuilderState } from "./builder";

export interface StrategyInfo {
  id: string;
  name: string;
  description: string;
  category: string;
  params: StrategyParam[];
  tags?: string[];
  strategy_version?: number;
  builder_mode?: "algorithm_graph" | "stage_builder";
  param_group_count?: number;
  state_variable_count?: number;
  graph_summary?: StrategyGraphSummary;
  recommended_timeframe?: CanonicalStrategyTimeframe;
  watchbot_defaults?: StrategyWatchBotDefaults;
  risk_defaults?: StrategyRiskDefaults;
  execution_cost_defaults?: StrategyExecutionCostDefaults;
  builder_state?: BuilderState;  // SSoT: Visual Builder용 상태
  isLocal?: boolean;  // 로컬 저장 전략 여부
  source?: "backend" | "template" | "local";
}

export interface StrategyGraphSummary {
  entry_trigger?: string;
  entry_triggers?: BuilderGraphTrigger[];
  entrypoint_count?: number;
  node_count?: number;
  edge_count?: number;
  trigger_count?: number;
  indicator_count?: number;
  condition_count?: number;
  state_count?: number;
  action_count?: number;
  risk_count?: number;
  flow_count?: number;
  expression_condition_count?: number;
  state_write_count?: number;
  loop_edge_count?: number;
}

export interface StrategyWatchBotDefaults {
  allow_entry_after_hhmm?: string;
  allow_entry_before_hhmm?: string;
  force_exit_at_hhmm?: string;
  allow_overnight?: boolean;
  note?: string;
}

export interface StrategyRiskDefaults {
  /** 계약 1.2 에서 삭제된 risk 키가 남은 문서: 이 값만 오고 나머지 기본값은 투영하지 않는다. */
  legacy_key_removed?: string;
  stop_loss_pct?: number;
  take_profit_pct?: number;
  trailing_stop_pct?: number;
  trailing_stop_bull_pct?: number;
  trailing_stop_activation_profit_pct?: number;
  time_stop?: {
    force_exit_at_hhmm?: string;
  };
  entry_window?: {
    allow_entry_after_hhmm?: string;
    allow_entry_before_hhmm?: string;
    allow_overnight?: boolean;
  };
  profit_protect?: {
    activation_profit_pct?: number;
    protect_profit_pct?: number;
  };
  regime_guard?: {
    bull_floor?: number;
    regime_lookback?: number;
    rsi_period?: number;
    trend_period?: number;
    bull_sell_fraction?: number;
  };
  max_daily_buys_per_symbol?: number;
}

export interface StrategyExecutionCostDefaults {
  commission_rate_pct?: number;
  tax_rate_pct?: number;
  slippage_rate_pct?: number;
}

export interface StrategyParamOption {
  value: number | string;
  label?: string;
}

export interface StrategyParam {
  name: string;
  label: string;
  description?: string;
  type?: "int" | "float" | "number" | "select" | "string";
  min: number;
  max: number;
  // `default` is `number | string` so non-numeric params (e.g. a select MA type
  // "sma"/"ema") are representable; numeric params stay numbers.
  default: number | string;
  step: number;
  options?: StrategyParamOption[];
}

export interface ExecuteRequest {
  strategy_id: string;
  stocks: string[];
  params: Record<string, number | string>;
  builder_state?: BuilderState;  // Local strategy builder state
  signal_timeframe?: StrategyTimeframe;
}

export interface ExecuteResponse {
  status: "success" | "error";
  results: SignalResult[];
  logs: LogEntry[];
  message?: string;
}

export interface LogEntry {
  type: "info" | "success" | "error" | "warning";
  message: string;
  timestamp?: string;
}
