/**
 * 백테스트 타입 정의 - QuantConnect Lean 결과 브리지 응답 기준
 */

import type { UsSessionWindow } from "@/generated/frontend-shared/api/common-types";

export type UsOrderWindow = UsSessionWindow;

/** 체결 모델. order_book 은 호가 스냅샷(book_snapshots)이 있어야 하며 UI 에서는 보내지 않는다. */
export type BacktestFillModel = "candle_close" | "next_bar_open" | "intraday_hl" | "order_book";

export interface BacktestRequest {
  strategy_id?: string;
  yaml_content?: string;
  symbols: string[];
  start_date: string;
  end_date: string;
  interval?: string;
  market?: "kr" | "us";
  /** 비교 지수. 생략 = 시장별 기본(auto). 국장 kospi|kospi200|kosdaq, 미장 spx|comp(분봉은 comp). */
  benchmark_target?: string;
  /** 미장 분봉 요청에서는 기존 session 필드로 주문·진입 허용 시간대를 전달합니다. */
  session?: "J" | "NX" | "UN" | UsOrderWindow;
  /** 거래소: krx(기본) | nxt | unified — 과거 봉을 어느 시장 기준으로 받을지. */
  venue?: string;
  initial_capital: number;
  /** 비용: 생략 = 공식 기본 요율(시장·상품별), 값(0 포함) = 사용자 입력. 슬리피지 생략 = 0. */
  commission_rate?: number;
  tax_rate?: number;
  slippage?: number;
  oos_fraction?: number;
  bootstrap_samples?: number;
  validation_seed?: number;
  ruin_fraction?: number;
  max_volume_participation_pct?: number;
  /** 비용 기본값을 고르는 증권사 id(kiwoom·toss·ls·kis_bankis·kis_branch). */
  broker?: string;
  membership_mode?: "off" | "warn" | "strict";
  param_overrides?: Record<string, number | string | boolean>;
  parameter_grid?: Record<string, Array<number | string | boolean>>;
  /** 목적함수. 생략하면 서버가 sharpe 를 쓴다. */
  optimization_objective?: OptimizationObjective;
  /** 구간별 재최적화 워크포워드. 생략하면 켜지지 않는다. */
  walk_forward?: WalkForwardRequest;
  max_grid_candidates?: number;
  max_grid_parallelism?: number;
  fill_model?: BacktestFillModel;
  book_snapshots?: Record<string, Record<string, {
    bids: Array<{ price: number; quantity: number }>;
    asks: Array<{ price: number; quantity: number }>;
    source: string;
    observed_at: string;
  }>>;
  portfolio_allocation?: PortfolioAllocation;
  rebalance_every_bars?: number;
  dynamic_universe?: DynamicUniverseRequest;
}

/** BT #82-B 동적 유니버스: 주기마다 점 시점(PIT) 재스크리닝으로 편입·편출한다. 국장·미장 공용. */
export type DynamicUniverseRankBy = "close" | "adv" | "return_pct" | "volatility_pct" | "rsi";

export interface DynamicUniverseFilters {
  min_price?: number;
  max_price?: number;
  adv_days?: number;
  min_adv?: number;
  max_adv?: number;
  return_days?: number;
  min_return_pct?: number;
  max_return_pct?: number;
  volatility_days?: number;
  min_volatility_pct?: number;
  max_volatility_pct?: number;
  rsi_days?: number;
  min_rsi?: number;
  max_rsi?: number;
  above_ma_days?: number;
  below_ma_days?: number;
}

export interface DynamicUniverseRequest {
  rebalance_schedule: "monthly" | "weekly" | "every_n_bars";
  every_n_bars?: number;
  top_n: number;
  /** 생략하면 요청의 symbols 가 후보군이다. 최대 200종목. */
  candidate_symbols?: string[];
  market: "kr" | "us";
  filters: DynamicUniverseFilters;
  rank_by: DynamicUniverseRankBy;
  rank_order?: "desc" | "asc";
}

export interface RebalanceEvent {
  date: string;
  ts: number;
  selected: string[];
  added: string[];
  removed: string[];
  kept: string[];
  /** top_n 으로 자르기 전에 모든 조건을 통과한 후보 수. */
  matched: number;
}

export type OptimizationObjective = "sharpe" | "sortino" | "calmar" | "total_return" | "profit_factor";

export interface WalkForwardRequest {
  mode: "rolling" | "anchored";
  /** 2~10 */
  folds: number;
  /** 0.1~0.5, 생략 시 0.2 */
  oos_ratio?: number;
}

export interface WalkForwardFold {
  fold_index: number;
  train_start: string;
  train_end: string;
  oos_start: string;
  oos_end: string;
  candidates_evaluated: number;
  selected_params: Record<string, unknown>;
  is_score: number | null;
  oos_score: number | null;
  is_return_pct: number;
  oos_return_pct: number;
  degradation_ratio: number | null;
}

export interface WalkForwardSummary {
  mode: "rolling" | "anchored";
  folds_requested: number;
  oos_ratio: number;
  objective: OptimizationObjective;
  folds: WalkForwardFold[];
  oos_return_pct: number;
  mean_degradation_ratio: number | null;
  selection_basis: string;
  degradation_definition: string;
}

export interface CustomBacktestRequest {
  param_overrides?: Record<string, number | string | boolean>;
  parameter_grid?: Record<string, Array<number | string | boolean>>;
  optimization_objective?: OptimizationObjective;
  walk_forward?: WalkForwardRequest;
  max_grid_candidates?: number;
  max_grid_parallelism?: number;
  strategy_id?: never;
  yaml_content: string;
  symbols: string[];
  start_date: string;
  end_date: string;
  interval?: string;
  market?: "kr" | "us";
  /** 미장 분봉 요청에서는 기존 session 필드로 주문·진입 허용 시간대를 전달합니다. */
  session?: "J" | "NX" | "UN" | UsOrderWindow;
  /** 거래소: krx(기본) | nxt | unified. */
  venue?: string;
  initial_capital: number;
  /** 비용: 생략 = 공식 기본 요율(시장·상품별), 값(0 포함) = 사용자 입력. 슬리피지 생략 = 0. */
  commission_rate?: number;
  tax_rate?: number;
  slippage?: number;
  oos_fraction?: number;
  bootstrap_samples?: number;
  validation_seed?: number;
  ruin_fraction?: number;
  max_volume_participation_pct?: number;
  /** 비용 기본값을 고르는 증권사 id(kiwoom·toss·ls·kis_bankis·kis_branch). */
  broker?: string;
  membership_mode?: "off" | "warn" | "strict";
  fill_model?: BacktestFillModel;
  portfolio_allocation?: PortfolioAllocation;
  rebalance_every_bars?: number;
  dynamic_universe?: DynamicUniverseRequest;
}

/**
 * 백테스트 통계 - 카테고리별 그룹화
 */
export interface PerformanceMetrics {
  basic: {
    total_return: number;
    annual_return: number;
    max_drawdown: number;
    start_equity: number;
    end_equity: number;
  };
  risk: {
    sharpe_ratio: number;
    sortino_ratio: number;
    calmar_ratio: number;
    probabilistic_sharpe: number;
  };
  greeks: {
    /** null: 벤치마크 곡선 없음(분봉은 항상 null). */
    alpha: number | null;
    beta: number | null;
  };
  volatility: {
    annual_std_dev: number;
    annual_variance: number;
  };
  benchmark: {
    information_ratio: number | null;
    tracking_error: number | null;
    treynor_ratio: number | null;
  };
  trading: {
    total_orders: number;
    win_rate: number;
    loss_rate: number;
    avg_win: number;
    avg_loss: number;
    profit_loss_ratio: number;
    profit_factor: number;
    expectancy: number;
    /** 청산 거래가 없으면 null(0으로 꾸미지 않는다). 이전 결과에는 없다. */
    avg_holding_bars?: number | null;
    avg_holding_days?: number | null;
  };
  other: {
    total_fees: number;
    portfolio_turnover: number;
    estimated_capacity: number;
    drawdown_recovery: number | null;
  };
}

export interface TradeInfo {
  symbol: string;
  direction: "Buy" | "Sell";
  quantity: number;
  price: number;
  time: string;
  /** 실제 체결 비용(매도세 포함). 이전 결과는 미기록. */
  fee?: number;
  profit?: number;
  profit_percent?: number;
  /** 청산 거래에만 있는 진입 시각·보유기간. 이전 결과에는 없다. */
  entry_time?: string | null;
  holding_bars?: number | null;
  holding_days?: number | null;
}

export interface MonthlyReturnRow {
  year: number;
  month: number;
  return_pct: number;
  start_equity: number;
  end_equity: number;
}

export interface YearlyReturnRow {
  year: number;
  return_pct: number;
  start_equity: number;
  end_equity: number;
}

export interface OpenPositionSummary {
  symbol: string;
  quantity: number;
  avg_entry_price: number;
  mark_price: number;
  market_value: number;
  unrealized_pnl: number;
  unrealized_pnl_pct: number;
  entry_time: string | null;
  holding_bars: number;
  holding_days: number;
}

export interface ProviderGaps {
  schema_version: 1;
  revision: number;
  approval_revision: number;
  checked_at: string;
  snapshot_sha256: string;
  determinate: boolean;
  unhandled_count: number;
  approved_excluded_count: number;
  warmup_count: number;
  items: Array<{ market: string; venue: string; session: string; symbol: string; period: string;
    bucket: string; timestamp: number; status: string; violation_kinds: string[]; item_ids: string[];
    raw_row_sha256s: string[]; observation_revisions: number[]; warmup: boolean }>;
}

/** 자본 배분 방식. `shared_cash` 는 하나의 현금 풀을 공유하며 포트폴리오 위험 한도를 적용한다(다중 종목 기본값). */
export type PortfolioAllocation = "equal_static" | "shared_cash" | "equal_rebalance" | "dynamic_universe";

/** 포트폴리오 위험 규칙이 켜진 실행의 발동 요약(BT #81 R3). 규칙이 꺼진 실행·이전 결과에는 없다. */
export interface PortfolioRiskSummary {
  daily_loss_triggers: number;
  max_drawdown_triggers: number;
  circuit_breaker_blocked_entries: number;
  max_open_positions_blocks: number;
  min_cash_reserve_caps: number;
  sizing_fail_closed_blocks: number;
}

export interface BacktestResult {
  /** Absent on older saved runs; those retain the run_id fallback. */
  engine?: "rust" | "lean";
  provider_gaps?: ProviderGaps;
  preroll_diagnostics?: PrerollDiagnostic[];
  /**
   * 데이터 품질 경고(감자·재상장 점프 등). 두 엔진이 같은 필드를 낸다 —
   * 있으면 이 결과의 수익률은 신뢰 불가라는 뜻이라 UI 가 배지로 띄운다.
   */
  data_warnings?: string[];
  portfolio_risk_summary?: PortfolioRiskSummary;
  run_id: string;
  strategy_id?: string;
  input_settings?: Partial<BacktestRequest>;
  strategy_name: string;
  start_date: string;
  end_date: string;
  interval: string;
  assumptions?: {
    symbols: string[];
    start_date: string;
    end_date: string;
    interval: string;
    market: "kr" | "us";
    /** 사용자가 명시한 비교 지수. 생략 = 시장별 기본. */
    benchmark_target?: string;
    session: "J" | "NX" | "UN" | UsOrderWindow;
    input_minute_mode?: "chronological_pre_reg_after" | "chronological_with_daytime";
    input_contract_version?: 2;
    order_window?: UsOrderWindow | null;
    venue: string;
    initial_capital: number;
    broker?: string | null;
    /** 사용자 입력(null = 기본표). 적용값은 commission_rates·sell_tax_schedule·us_sell_fees. */
    commission_rate: number | null;
    commission_rates?: Record<string, number>;
    tax_rate: number | null;
    sell_tax_schedule?: Record<string, Array<{ from: string | null; to: string | null; securities_tax: number; rural_tax: number }>>;
    us_sell_fees?: {
      sec: Array<{ from: string; to: string | null; rate: number }>;
      taf: Array<{ from: string; to: string | null; per_share: number; cap: number }>;
      /** 종목별 상품(STOCK·ETF·ETN·OTHER)과 적용 상태. unknown = 근거 확인 전 예상 비용. */
      products?: Record<string, string>;
      status?: Record<string, "applied" | "exempt" | "unknown">;
    } | null;
    slippage: number;
    fee_schedule?: string;
    max_volume_participation_pct?: number;
    fill_model: string;
    portfolio_allocation: string;
    rebalance_every_bars?: number;
    dynamic_universe?: DynamicUniverseRequest;
    dynamic_universe_provenance?: {
      candidate_pool_source: string;
      membership_basis: string;
      us_provisional_candidate_count?: number;
      survivorship_note?: string;
    };
    membership_mode: string;
  };
  initial_capital: number;
  final_capital: number;
  net_profit: number;
  net_profit_percent: number;
  metrics: PerformanceMetrics;
  equity_curve: Record<string, number>;
  benchmark_curve?: Record<string, number>;  // 기준 지수 수익률 (%)
  /** Producer identity; US curves without a verified identity remain hidden. */
  benchmark?: {
    market: "kr" | "us";
    id: "kospi" | "kosdaq" | "spx" | string;
    label: string;
    source: string;
    currency: string;
    session: string;
  };
  symbol_curves?: Record<string, Record<string, number>>;
  trades_count: number;
  trades?: TradeInfo[];  // 거래 내역
  monthly_returns?: MonthlyReturnRow[];
  yearly_returns?: YearlyReturnRow[];
  open_positions?: OpenPositionSummary[];
  /** 동적 유니버스 실행에서만: 리밸런싱 시점별 편입·편출·유지 이력. */
  rebalance_events?: RebalanceEvent[];
  fee_schedule?: string;
  membership_mode: string;
  membership_evidence: Array<{
    symbol: string;
    status: string;
    reason: string;
    generation?: number;
    requested_start: string;
    requested_end: string;
    source?: string;
    first_observed_date?: string;
    last_observed_date?: string;
    terminal_position_policy?: string;
  }>;
  validation?: {
    seed: number;
    rolling_oos?: {
      folds: Array<{
        fold: number;
        train_start: string;
        train_end: string;
        oos_start: string;
        oos_end: string;
        train_observations: number;
        oos_observations: number;
        train_return_pct: number;
        oos_return_pct: number;
      }>;
      fold_count: number;
      aggregate_oos_return_pct: number;
      boundary_timezone: string;
      selection_mode: string;
      train_start: string;
      train_end: string;
      oos_start: string;
      oos_end: string;
      train_return_pct: number;
      oos_return_pct: number;
      boundary_basis: string;
    };
    bootstrap?: {
      samples: number;
      realised_trade_count: number;
      median_profit: number;
      p05_profit: number;
      p95_profit: number;
      p95_max_drawdown: number;
      ruin_threshold: number;
      ruin_probability_pct: number;
      sampling_unit: string;
    };
  };
  walk_forward?: WalkForwardSummary;
  grid_search?: {
    selection_metric: string;
    selected_candidate: number;
    selected_params: Record<string, unknown>;
    candidate_count: number;
    max_parallelism: number;
    cancellation_contract: string;
    result_order: string;
    candidates: Array<{
      candidate: number;
      params: Record<string, unknown>;
      train_return_pct: number;
      oos_return_pct?: number;
      net_profit_percent: number;
      max_drawdown_pct: number;
      selected: boolean;
    }>;
  };
}

export interface BacktestResponse {
  success: boolean;
  job_id?: string;
  status?: string;
  data?: BacktestResult;
  message?: string;
}

export interface BacktestCancelResponse {
  success: boolean;
  job_id: string;
  status: "cancelled";
}

export interface BacktestComparison {
  schema_version: number;
  assumptions: NonNullable<BacktestResult["assumptions"]>;
  left_run_id: string;
  right_run_id: string;
  left_strategy: string;
  right_strategy: string;
  net_profit_percent_delta: number;
  max_drawdown_pct_delta: number;
  sharpe_delta: number;
  trade_count_delta: number;
}

export interface BacktestComparisonResponse {
  success: boolean;
  data?: BacktestComparison;
  message?: string;
}

export interface BacktestJobStatus {
  job_id: string;
  state: string;
  progress: number;
  strategy_name: string;
  symbols: string[];
  start_date: string;
  end_date: string;
  created_at: string;
  updated_at: string;
  result_available: boolean;
  data_warnings_count?: number;
  membership_ledger_unavailable?: boolean;
  error?: string;
  logs?: string[];
}

/**
 * 차트 데이터 포인트
 */
export interface EquityDataPoint {
  date: string;
  value: number;
}

export interface DrawdownDataPoint {
  date: string;
  drawdown: number;
}

export function providerGapMessages(gaps?: ProviderGaps): string[] {
  return gaps?.schema_version === 1 && gaps.determinate
    ? [`증권사 데이터 오류 미처리 빈칸 ${gaps.unhandled_count}개`, `제외 확정 빈칸 ${gaps.approved_excluded_count}개`, `워밍업 증권사 데이터 오류 빈칸 ${gaps.warmup_count}개`]
    : ["증권사 데이터 오류 빈칸: 과거 미측정"];
}

export interface PrerollDiagnostic {
  market: string;
  symbol: string;
  timeframe: string;
  session: string;
  target: string;
  required_bars: number;
  acquired_preroll_bars: number;
  shortfall_bars: number;
  affected_bars: number;
  affected_start: number | null;
  affected_end: number | null;
  first_ready_at: number | null;
  excluded_after_end_bars: number;
  message: string;
}
