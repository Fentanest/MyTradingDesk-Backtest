/**
 * 전략 타입 정의
 */

export interface Strategy {
  id: string;
  name: string;
  description: string;
  category: string;
  tags?: string[];
}

export interface StrategyDetail extends Strategy {
  indicators: IndicatorConfig[];
  entry: ConditionGroup;
  exit: ConditionGroup;
  params: Record<string, number | string>;
  risk_management: RiskConfig;
}

export interface IndicatorConfig {
  id: string;
  alias?: string;
  params: Record<string, number | string>;
}

export interface Condition {
  indicator: string;
  operator: string;
  compare_to: string | number;
}

export interface ConditionGroup {
  logic: "AND" | "OR";
  conditions: Condition[];
}

export interface RiskConfig {
  stop_loss?: { enabled: boolean; percent: number };
  take_profit?: { enabled: boolean; percent: number };
  trailing_stop?: { enabled: boolean; percent: number; bull_percent?: number; activation_profit_pct?: number };
  time_stop?: { enabled: boolean; force_exit_at_hhmm: string };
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
}

export interface StrategyListResponse {
  success: boolean;
  data: Strategy[];
  total: number;
}

export interface StrategyDetailResponse {
  success: boolean;
  data: StrategyDetail;
}

export interface Category {
  id: string;
  name: string;
}

export interface CategoryListResponse {
  success: boolean;
  data: Category[];
}
