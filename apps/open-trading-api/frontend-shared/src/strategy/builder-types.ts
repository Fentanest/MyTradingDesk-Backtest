import type { KisStrategyFile, ParamValue } from "./file-types";
export * from "./builder-shared";
import type { IndicatorOutput, ConditionOperator as SharedConditionOperator, BuilderMetadata, YamlCandlestick, ConditionTemplate } from "./builder-shared";

/**
 * Visual Strategy Builder Types
 */

// ============================================================
// Indicator Types
// ============================================================

export type ConditionOperator = SharedConditionOperator;

export type IndicatorCategory =
  | "moving_average"
  | "oscillator"
  | "trend"
  | "volume"
  | "volatility"
  | "pattern"
  | "misc"
  | "candlestick";

export interface IndicatorParam {
  name: string;
  type: "number" | "string";
  default: number | string;
  min?: number;
  max?: number;
  step?: number;
  description?: string;
  // For string params rendered as a dropdown. When present the indicator editor
  // shows these choices instead of a free-text input (e.g. a price `source`).
  options?: Array<{ value: string; label: string }>;
}

export interface IndicatorDefinition {
  id: string;
  name: string;
  nameKo: string;
  category: IndicatorCategory;
  description: string;
  params: IndicatorParam[];
  outputs: IndicatorOutput[];
  defaultOutput: string;
  implemented?: boolean; // false면 미구현 (기본값 true 취급)
  leanUnsupported?: boolean; // true면 현재 백테스터 미지원 (p1 자체 실행은 가능)
}

// ============================================================
// Builder State Types
// ============================================================

export interface BuilderIndicator {
  id: string;
  indicatorId: string;
  /** 내부 key — 자동 생성, 안전한 식별자 보장, 조건 참조에 사용 */
  alias: string;
  /** 사용자 표시 이름 — 자유 입력 (특수문자·한글·공백 허용) */
  displayName?: string;
  note?: string;
  params: Record<string, ParamValue>;
  output: string;
  /** beta/alpha benchmark. `auto` is resolved per execution symbol. */
  benchmarkTarget?: "auto" | "kospi" | "kosdaq" | "kospi200" | "spx" | "comp" | "dji";
}

export type ConditionOperandType =
  | "indicator"
  | "value"
  | "price"
  | "fundamental"
  | "session"
  | "event"
  | "calendar";

export type CalendarField = "weekday";

export type RuntimeEventField = "side" | "fill_qty" | "fill_price" | "order_id";

/// 급등주 탐색: 당일(세션) 집계 소스(`session.*`). 백엔드 operand_series가 해석.
export type SessionField =
  | "open"
  | "high"
  | "low"
  | "close"
  | "change_pct"
  | "value"
  | "volume";

/// 테마 E §1.5: 가치/퀄리티 펀더멘털 소스(`fund.*`). 백엔드 operand_series가 해석.
export type FundamentalField =
  | "per"
  | "pbr"
  | "psr"
  | "roe"
  | "roa"
  | "operating_margin"
  | "net_margin"
  | "gross_margin"
  | "debt_to_equity"
  | "current_ratio"
  | "dividend_yield"
  | "earnings_yield"
  | "revenue_yoy"
  | "eps_yoy"
  | "eps"
  | "bps"
  | "market_cap"
  | "graham_number"
  | "margin_of_safety"
  | "peg";

export type BuilderCandleTimeframe =
  | "context"
  | `${number}m`
  | `$${string}`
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

export type BuilderCandleReference =
  | "forming"
  | "last_closed"
  | "closed_offset"
  | `$${string}`;

export interface BuilderCandleScope {
  seriesTarget: string;
  timeframe: BuilderCandleTimeframe;
  reference: BuilderCandleReference;
  offsetBars?: number | string | null;
}

export type BuilderStageActionType = "none" | "scale_in" | "scale_out";
export type BuilderStageSizingBasis =
  | "strategy_default"
  | "fixed_quantity"
  | "available_cash_pct"
  | "entry_quantity_pct"
  | "holding_quantity_pct";

export interface BuilderStageAction {
  type: BuilderStageActionType;
  sizingBasis: BuilderStageSizingBasis;
  value: number | string;
}

export interface ConditionOperand {
  type: ConditionOperandType;
  indicatorAlias?: string;
  indicatorOutput?: string;
  value?: number | string | boolean;
  priceField?: "close" | "open" | "high" | "low" | "price" | "volume";
  fundamentalField?: FundamentalField;
  sessionField?: SessionField;
  eventField?: RuntimeEventField;
  calendarField?: CalendarField;
  seriesTarget?: string;
  seriesTimeframe?: string;
}

export interface BuilderCondition {
  compareScalar?: number;
  compareOperation?: "mul" | "div" | "add" | "sub";
  rhsKey?: "value" | "compare_to";
  id: string;
  left: ConditionOperand;
  operator: ConditionOperator;
  right: ConditionOperand;
  // 캔들스틱 조건용 (캔들스틱인 경우 left/operator/right 무시)
  isCandlestick?: boolean;
  candlestickAlias?: string;
  candlestickSignal?: "bullish" | "bearish" | "detected";
  candleScope?: BuilderCandleScope;
  /** Imported YAML metadata; empty means omitted, distinct from explicit context. */
  sourceSeriesTimeframe?: string;
  stageAction?: BuilderStageAction;
  /** 조건 결과 부정. 시간 양화사(temporal) 결과를 감싼다. */
  negate?: boolean;
  /** `between` 의 양끝(포함). 다른 연산자에서는 쓰지 않는다. */
  low?: ConditionOperand;
  high?: ConditionOperand;
  temporal?: BuilderTemporal;
  /** `rising`/`falling` 의 연속 봉 수(2~2000 또는 `$param`). */
  lookbackBars?: number | string;
  /** 좌변을 (x[i]-x[i-n+1])/(n-1) 기울기로 바꾸는 봉 수(2~2000 또는 `$param`). */
  slopeBars?: number | string;
}

export interface BuilderTemporal {
  kind: "within_bars" | "consecutive_bars";
  bars: number | string;
}

export interface BuilderConditionGroup {
  logic: "AND" | "OR";
  conditions: BuilderCondition[];
  negate?: boolean;
  /** 중첩 그룹(루트=깊이 1, 최대 4). */
  groups?: BuilderConditionGroup[];
}

export interface RiskPercentRule {
  /** Preserved declaration; only stop-loss currently consumes it. S1 확장: `atr`·`r_multiple`(실행은 S2). */
  basis?: StopLossBasis | "atr" | "r_multiple";
  enabled: boolean;
  percent: number;
  /** S1 확장(`basis: atr`): ATR 기간·배수. 없으면 키를 만들지 않는다. */
  atrPeriod?: number | null;
  atrMultiplier?: number | null;
  /** S1 확장(익절 `basis: r_multiple`): 손절 거리 배수. */
  rMultiple?: number | null;
}

export interface TimeStopRule {
  enabled: boolean;
  forceExitAtHhmm: string;
  /** S1 확장: 보유 N봉 / N거래일 뒤 청산(실행은 S2). 없으면 키를 만들지 않는다. */
  maxBars?: number | null;
  maxDays?: number | null;
}

/** S1 확장 `risk.reentry_cooldown`: 청산 뒤 bars 봉 재진입 금지(실행은 S2). */
export interface ReentryCooldownRule {
  enabled: boolean;
  bars: number | null;
  after: "any_exit" | "loss_exit" | null;
}

export interface EntryWindowRule {
  enabled: boolean;
  allowEntryAfterHhmm: string;
  allowEntryBeforeHhmm: string;
  allowOvernight: boolean;
}

/**
 * 고점 추적 청산(계약 1.2 `risk.trailing_stop`). 진입 이후 고점(완성봉 종가) 대비
 * percent% 하락 시 남은 물량을 판다. 선택 값은 null 이면 YAML 에 적지 않는다.
 */
export interface TrailingStopRule extends RiskPercentRule {
  /** 강세장 봉의 추적 폭(%). 강세장 판정이 켜져 있을 때만 쓸 수 있다. */
  bullPercent: number | null;
  /** 작동 수익률(%). 고점이 평단×(1+a%) 에 처음 닿은 봉부터 추적한다. 없으면 진입 직후부터. */
  activationProfitPct: number | null;
}

/** 수익 보호(계약 1.2 `risk.profit_protect`). 보호 수익률 < 활성 수익률. */
export interface ProfitProtectRule {
  enabled: boolean;
  activationProfitPct: number;
  protectProfitPct: number;
}

/** 강세장 판정·일반 매도 비율(계약 1.2 `risk.regime_guard`). 켜지면 네 값 필수, 기본값 없음. */
export interface RegimeGuardRule {
  enabled: boolean;
  bullFloor: number;
  regimeLookback: number;
  rsiPeriod: number;
  trendPeriod: number;
  /** 강세장 봉의 일반 매도 비율(0<f≤1). null 이면 일반 매도 수량을 줄이지 않는다. */
  bullSellFraction: number | null;
}

/** 손절을 무엇에 대비해 재는가. Rust `StopLossBasis` 와 같은 값이어야 한다. */
export type StopLossBasis = "entry_pct" | "equity_pct";

/**
 * 손절 규칙. `RiskPercentRule` 을 넓히지 않고 따로 두는 이유는, 익절·트레일링이
 * 그 타입을 공유하는데 **basis 는 손절에만 의미가 있기** 때문이다(Rust 도 다른
 * 규칙의 basis 는 무시한다). 공유 타입에 넣으면 뜻 없는 값이 YAML 로 샌다.
 */
export interface StopLossRule extends RiskPercentRule {
  basis: StopLossBasis | "atr";
}

/** 진입 크기 기준. Rust `PositionSizingRule` · LEAN `PositionSizingSchema` 와 짝. */
export type PositionSizingBasis =
  | "equity_pct"
  | "cash_pct"
  | "fixed_qty"
  | "risk_pct"
  | "atr_risk";

/**
 * 전략 **전체**의 진입 크기 기본값. 조건 단위 사이징(`BuilderStageSizingBasis`,
 * 추가매수/분할매도용)이나 워치봇 잡 단위 사이징과는 다른 층이다 — 이름이
 * 비슷하니 섞지 말 것.
 *
 * `fixedCash` 가 채워져 있으면 `basis`/`value` 를 덮어쓴다. 가장 구체적인
 * 지시라서다(Rust `collect_position_sizing` 도 같은 우선순위).
 */
export interface PositionSizing {
  enabled: boolean;
  basis: PositionSizingBasis;
  value: number;
  fixedCash: number | null;
  /** R2 확장(`basis: atr_risk`): Wilder ATR 기간·배수. 다른 basis 에서는 YAML 에 적지 않는다(실행은 R3/R5a). */
  atrPeriod?: number;
  atrMultiplier?: number;
  declaredBasis?: string;
  declaredValue?: number;
}

/**
 * BT #80 O1: 전략 단위 주문 유형(YAML `strategy.order`). 없으면(undefined) 시장가이고 직렬화에서
 * 키가 생기지 않아 기존 전략 YAML 은 바이트 그대로다. WTS 워치봇은 `limit`+`DAY`+`offset_pct` 만
 * 실행하고 `stop`·`BAR`·`offset_ticks` 는 활성화 시점에 거절한다(백테스트 전용).
 */
export interface StrategyOrderConfig {
  type?: "market" | "limit" | "stop";
  offset_pct?: number;
  offset_ticks?: number;
  time_in_force?: "BAR" | "DAY";
}

export interface RiskManagement {
  stopLoss: StopLossRule;
  takeProfit: RiskPercentRule;
  trailingStop: TrailingStopRule;
  /**
   * 본전 이동 — 고점이 진입가 +N% 에 닿은 뒤 진입가까지 되돌아오면 청산.
   * 백엔드(Rust `break_even` 규칙 · LEAN `break_even_pct`)에는 이미 있는데
   * 프론트에 없어서, 이 규칙을 쓴 전략을 빌더로 열었다 저장하면 설정이
   * **조용히 사라졌다.** 그 유실을 막으려고 노출한다.
   */
  breakEven: RiskPercentRule;
  timeStop: TimeStopRule;
  entryWindow: EntryWindowRule;
  profitProtect: ProfitProtectRule;
  regimeGuard: RegimeGuardRule;
  /** 종목별 하루 매수 횟수(전략 몫 기준). null = 제한 없음. */
  maxDailyBuysPerSymbol: number | null;
  /** S1 확장(실행은 S2). 없으면 키를 만들지 않아 DEFAULT_RISK_MANAGEMENT 는 그대로다. */
  reentryCooldown?: ReentryCooldownRule;
  maxScaleInCount?: number | null;
  /** R2 확장 포트폴리오 위험 한도(실행은 R3/R5a). null/꺼짐 = 비활성이며 YAML 에 적지 않는다. */
  maxOpenPositions: number | null;
  dailyLossLimitPct: number | null;
  maxDrawdownLimitPct: number | null;
  minCashReservePct: number | null;
  volatilityTarget: VolatilityTargetRule;
}

/** R2 확장 `risk.volatility_target`: 켜지면 세 값 모두 YAML 필수(무음 폴백 없음). */
export interface VolatilityTargetRule {
  enabled: boolean;
  targetAnnualPct: number;
  lookbackBars: number;
  maxScale: number;
}

export type BuilderRuntimeParamType = "int" | "float" | "number" | "string" | "boolean" | "select";

export interface BuilderParamGroup {
  id: string;
  title: string;
  description?: string;
}

export interface BuilderRuntimeParam {
  id: string;
  name: string;
  title?: string;
  type?: BuilderRuntimeParamType;
  defaultValue?: ParamValue;
  options?: Array<{value: ParamValue; label?: string}>;
  label?: string;
  runtimeInput?: boolean;
  groupId?: string;
  description?: string;
  min?: number;
  max?: number;
  step?: number;
}

export type BuilderStateVariableType = "number" | "string" | "boolean";
export type BuilderStateVariableScope = "per_symbol" | "strategy";

export interface BuilderStateVariable {
  id: string;
  name: string;
  valueType: BuilderStateVariableType;
  initialValue: ParamValue;
  scope: BuilderStateVariableScope;
}

export type BuilderAlgorithmNodeKind =
  | "trigger"
  | "indicator"
  | "condition"
  | "state"
  | "action"
  | "risk"
  | "flow";

export interface BuilderAlgorithmNode {
  id: string;
  kind: BuilderAlgorithmNodeKind;
  title: string;
  subtitle?: string;
  description?: string;
  position: {
    x: number;
    y: number;
  };
  data?: Record<string, unknown>;
}

export type BuilderAlgorithmEdgeBranch = "default" | "true" | "false" | "loop";

export interface BuilderAlgorithmEdge {
  id: string;
  source: string;
  target: string;
  label?: string;
  branch?: BuilderAlgorithmEdgeBranch;
}

export type BuilderGraphTrigger =
  | "bar_close"
  | "quote_tick"
  | "session_open"
  | "session_close"
  | "order_fill"
  | "position_closed";

export interface BuilderAlgorithmEntrypoint {
  id: string;
  trigger: BuilderGraphTrigger;
}

export interface BuilderAlgorithmGraph {
  /** Compatibility mirror. `entrypoints` is the canonical multi-trigger list. */
  entryTrigger: BuilderGraphTrigger;
  entrypoints: BuilderAlgorithmEntrypoint[];
  nodes: BuilderAlgorithmNode[];
  edges: BuilderAlgorithmEdge[];
}

export interface BuilderAlgorithmCanvasState {
  x: number;
  y: number;
  zoom: number;
}

export interface BuilderAlgorithmState {
  builderMode: "algorithm_graph" | "stage_builder";
  paramGroups: BuilderParamGroup[];
  runtimeParams: BuilderRuntimeParam[];
  stateVariables: BuilderStateVariable[];
  graph: BuilderAlgorithmGraph;
  canvas: BuilderAlgorithmCanvasState;
}

export interface BuilderState {
  /** Existing YAML watch_bot.signal_timeframe; validation context only. */
  signalTimeframe?: string;
  strategyVersion?: number;
  /** O1: `strategy.order` 원형. undefined = 시장가(키 미생성). */
  strategyOrder?: StrategyOrderConfig;
  stateScope?: "per_symbol" | "strategy";
  watchBot?: KisStrategyFile["watch_bot"];
  metadataExtras?: Record<string, unknown>;
  uiExtras?: KisStrategyFile["ui"];
  paramGroupsAsMap?: boolean;
  maxPositionSize?: number;
  /** Presence only: values stay in editable typed risk rules. */
  riskDeclaredKeys?: Record<string, string[]>;
  metadata: BuilderMetadata;
  indicators: BuilderIndicator[];
  entry: BuilderConditionGroup;
  trading?: BuilderConditionGroup;
  exit: BuilderConditionGroup;
  risk: RiskManagement;
  /**
   * 전략 기본 진입 크기. **optional** 이다 — `Omit<BuilderState, "algorithm">`
   * 객체 리터럴이 프리셋·테스트 여러 곳에 있어서, 필수로 만들면 그 전부가
   * 깨진다. 결측은 `mergePositionSizing` 이 기본값으로 메운다.
   */
  positionSizing?: PositionSizing;
  algorithm: BuilderAlgorithmState;
}

// ============================================================
// Storage Types
// ============================================================

export interface StoredStrategy {
  id: string;
  name: string;
  createdAt: string;
  updatedAt: string;
  state: BuilderState;
}

// ============================================================
// YAML Conversion Types
// ============================================================

export interface YamlIndicator {
  id: string;
  alias: string;
  /** 사용자 표시 이름 (선택) */
  name?: string;
  note?: string;
  params: Record<string, ParamValue>;
  output?: string;
  benchmark_target?: string;
}

export interface YamlCondition {
  indicator?: string;
  operator?: string;
  compare_to?: string | number | boolean;
  value?: string | number | boolean;
  compare_scalar?: number;
  compare_operation?: "mul" | "div" | "add" | "sub";
  output?: string;
  compare_output?: string; // 오른쪽 지표의 출력 필드 (예: macd_1의 signal)
  compare_low?: string | number | boolean;
  compare_high?: string | number | boolean;
  compare_low_output?: string;
  compare_high_output?: string;
  negate?: boolean;
  temporal?: { kind: "within_bars" | "consecutive_bars"; bars: number | string };
  lookback_bars?: number | string;
  slope_bars?: number | string;
  series_target?: string;
  series_timeframe?: BuilderCandleTimeframe;
  candle_reference?: BuilderCandleReference;
  candle_offset_bars?: number | string | null;
  action?: BuilderStageActionType;
  sizing_basis?: BuilderStageSizingBasis;
  sizing_value?: number | string;
  // 캔들스틱 조건
  candlestick?: string;
  signal?: "bullish" | "bearish" | "detected";
}

export interface YamlConditionGroup {
  logic: "AND" | "OR";
  conditions: YamlCondition[];
  negate?: boolean;
  groups?: YamlConditionGroup[];
}

export interface YamlPositionSizing {
  basis?: string;
  value?: number;
  fixed_cash?: number;
  atr_period?: number;
  atr_multiplier?: number;
}

export interface YamlVolatilityTarget {
  enabled: boolean;
  target_annual_pct?: number;
  lookback_bars?: number;
  max_scale?: number;
}

export interface YamlRisk {
  max_position_size?: number;
  // `basis` 는 기본값(entry_pct)일 때 **적지 않는다** — 기존 전략의
  // 내보내기 결과가 그대로 유지되어야 한다.
  stop_loss?: { enabled: boolean; percent?: number; basis?: StopLossBasis | "atr"; atr_period?: number; atr_multiplier?: number };
  take_profit?: { enabled: boolean; percent?: number; basis?: StopLossBasis | "atr" | "r_multiple"; atr_period?: number; atr_multiplier?: number; r_multiple?: number };
  trailing_stop?: {
    enabled: boolean;
    percent?: number;
    basis?: StopLossBasis | "atr";
    atr_period?: number;
    atr_multiplier?: number;
    bull_percent?: number;
    activation_profit_pct?: number;
  };
  break_even?: { enabled: boolean; percent: number };
  time_stop?: { enabled: boolean; force_exit_at_hhmm?: string; max_bars?: number; max_days?: number };
  reentry_cooldown?: { enabled: boolean; bars?: number; after?: "any_exit" | "loss_exit" };
  max_scale_in_count?: number;
  max_open_positions?: number;
  daily_loss_limit_pct?: number;
  max_drawdown_limit_pct?: number;
  min_cash_reserve_pct?: number;
  volatility_target?: YamlVolatilityTarget;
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

export interface YamlParamGroup {
  id: string;
  title: string;
  description?: string;
}

export interface YamlParamGroupMapValue {
  title: string;
  description?: string;
}

export interface YamlRuntimeParam {
  default?: ParamValue;
  options?: Array<{ value: ParamValue; label?: string }>;
  min?: number;
  max?: number;
  step?: number;
  type?: BuilderRuntimeParamType;
  title?: string;
  label?: string;
  description?: string;
  runtime_input?: boolean;
  group?: string;
}

export interface YamlStateVariable {
  id: string;
  name: string;
  value_type: BuilderStateVariableType;
  initial_value: ParamValue;
  scope: BuilderStateVariableScope;
}

export interface YamlGraphNode {
  id: string;
  kind: BuilderAlgorithmNodeKind;
  title: string;
  subtitle?: string;
  description?: string;
  position: {
    x: number;
    y: number;
  };
  data?: Record<string, unknown>;
}

export interface YamlGraphEdge {
  id: string;
  source: string;
  target: string;
  label?: string;
  branch?: BuilderAlgorithmEdgeBranch;
}

export interface YamlStrategy {
  version: string;
  metadata: {
    name: string;
    description: string;
    author?: string;
    tags: string[];
    [key: string]: unknown;
  };
  strategy: {
    id: string;
    category: string;
    version?: number;
    builder_mode?: "algorithm_graph" | "stage_builder";
    position_sizing?: YamlPositionSizing;
    order?: StrategyOrderConfig;
    param_groups?: YamlParamGroup[] | Record<string, YamlParamGroupMapValue>;
    params?: Record<string, YamlRuntimeParam>;
    state?: {
      scope?: "per_symbol" | "strategy";
      variables: YamlStateVariable[];
    };
    graph?: {
      entry_trigger: string;
      entrypoints?: Array<{
        id: string;
        trigger: string;
      }>;
      nodes: YamlGraphNode[];
      edges: YamlGraphEdge[];
    };
    indicators: YamlIndicator[];
    candlesticks?: YamlCandlestick[];
    entry: YamlConditionGroup;
    trading?: YamlConditionGroup;
    exit: YamlConditionGroup;
  };
  watch_bot?: KisStrategyFile["watch_bot"];
  risk: YamlRisk;
  ui?: {
    canvas?: BuilderAlgorithmCanvasState & {
      positions?: Record<string, { x: number; y: number }>;
    };
  };
}

// ============================================================
// Builder Actions
// ============================================================

export type BuilderAction =
  | { type: "SET_METADATA"; payload: Partial<BuilderMetadata> }
  | { type: "ADD_INDICATOR"; payload: BuilderIndicator }
  | { type: "ADD_INDICATOR_WITH_AUTO"; payload: BuilderIndicator }
  | { type: "UPDATE_INDICATOR"; payload: { id: string; updates: Partial<BuilderIndicator> } }
  | { type: "REMOVE_INDICATOR"; payload: string }
  | { type: "ADD_ENTRY_CONDITION"; payload: BuilderCondition }
  | { type: "UPDATE_ENTRY_CONDITION"; payload: { id: string; updates: Partial<BuilderCondition> } }
  | { type: "REMOVE_ENTRY_CONDITION"; payload: string }
  | { type: "REORDER_ENTRY_CONDITIONS"; payload: BuilderCondition[] }
  | { type: "SET_ENTRY_LOGIC"; payload: "AND" | "OR" }
  | { type: "ADD_TRADING_CONDITION"; payload: BuilderCondition }
  | { type: "UPDATE_TRADING_CONDITION"; payload: { id: string; updates: Partial<BuilderCondition> } }
  | { type: "REMOVE_TRADING_CONDITION"; payload: string }
  | { type: "REORDER_TRADING_CONDITIONS"; payload: BuilderCondition[] }
  | { type: "SET_TRADING_LOGIC"; payload: "AND" | "OR" }
  | { type: "ADD_EXIT_CONDITION"; payload: BuilderCondition }
  | { type: "UPDATE_EXIT_CONDITION"; payload: { id: string; updates: Partial<BuilderCondition> } }
  | { type: "REMOVE_EXIT_CONDITION"; payload: string }
  | { type: "REORDER_EXIT_CONDITIONS"; payload: BuilderCondition[] }
  | { type: "SET_EXIT_LOGIC"; payload: "AND" | "OR" }
  | { type: "SET_RISK"; payload: Partial<RiskManagement> }
  | { type: "SET_POSITION_SIZING"; payload: Partial<PositionSizing> }
  | { type: "SET_MAX_POSITION_SIZE"; payload: number | undefined }
  | { type: "SET_STRATEGY_ORDER"; payload: StrategyOrderConfig | undefined }
  | { type: "SET_WATCH_BOT"; payload: KisStrategyFile["watch_bot"] }
  | { type: "SET_GRAPH_TRIGGERS"; payload: BuilderGraphTrigger[] }
  | { type: "AUTO_GENERATE_CONDITIONS"; payload: { entry: BuilderCondition[]; exit: BuilderCondition[] } }
  | { type: "LOAD_STATE"; payload: BuilderState }
  | { type: "RESET" };

/**
 * 진입 크기 기본값. 꺼져 있으면 종전대로 "살 수 있는 만큼 전부" 산다 —
 * 기존 전략의 동작이 바뀌지 않아야 한다.
 */
export const DEFAULT_POSITION_SIZING: PositionSizing = {
  enabled: false,
  basis: "equity_pct",
  value: 10,
  fixedCash: null,
  atrPeriod: 14,
  atrMultiplier: 2,
};

export const DEFAULT_RISK_MANAGEMENT: RiskManagement = {
  stopLoss: { enabled: false, percent: 5, basis: "entry_pct" },
  takeProfit: { enabled: false, percent: 10 },
  trailingStop: { enabled: false, percent: 3, bullPercent: null, activationProfitPct: null },
  breakEven: { enabled: false, percent: 1.5 },
  timeStop: { enabled: false, forceExitAtHhmm: "15:10" },
  entryWindow: {
    enabled: false,
    allowEntryAfterHhmm: "09:00",
    allowEntryBeforeHhmm: "15:00",
    allowOvernight: true,
  },
  profitProtect: { enabled: false, activationProfitPct: 5, protectProfitPct: 1 },
  // 켤 때 채워 둘 화면 시작값일 뿐 YAML 기본값이 아니다(계약: 켜지면 네 값 필수).
  regimeGuard: {
    enabled: false,
    bullFloor: 42,
    regimeLookback: 10,
    rsiPeriod: 14,
    trendPeriod: 20,
    bullSellFraction: null,
  },
  maxDailyBuysPerSymbol: null,
  maxOpenPositions: null,
  dailyLossLimitPct: null,
  maxDrawdownLimitPct: null,
  minCashReservePct: null,
  volatilityTarget: { enabled: false, targetAnnualPct: 15, lookbackBars: 20, maxScale: 1 },
};

// ============================================================
// Operator Labels
// ============================================================

export const OPERATOR_SENTENCE_LABELS: Record<ConditionOperator, string> = {
  greater_than: "초과 (>)",
  less_than: "미만 (<)",
  greater_equal: "이상 (≥, 같아도 참)",
  less_equal: "이하 (≤, 같아도 참)",
  cross_above: "상향돌파 (아래→위)",
  cross_below: "하향돌파 (위→아래)",
  equals: "같음 (=)",
  not_equal: "다름 (!=)",
  breaks: "초과 (breaks)",
  between: "범위 (between, 양끝 포함)",
  rising: "연속 상승",
  falling: "연속 하락",
};

// 교차 연산자 확인 헬퍼
export const CONDITION_TEMPLATES: ConditionTemplate[] = [
  // 오실레이터 조건
  {
    id: "rsi_oversold",
    label: "RSI 과매도",
    description: "RSI가 30 아래로 떨어질 때",
    category: "oscillator",
    indicators: [{ id: "rsi", alias: "rsi_1", params: { period: 14 } }],
    condition: {
      leftIndicator: "rsi_1",
      operator: "less_than",
      rightType: "value",
      rightValue: 30,
    },
  },
  {
    id: "rsi_overbought",
    label: "RSI 과매수",
    description: "RSI가 70 위로 올라갈 때",
    category: "oscillator",
    indicators: [{ id: "rsi", alias: "rsi_1", params: { period: 14 } }],
    condition: {
      leftIndicator: "rsi_1",
      operator: "greater_than",
      rightType: "value",
      rightValue: 70,
    },
  },
  // 이동평균 교차
  {
    id: "golden_cross",
    label: "골든크로스",
    description: "단기 이평선이 장기 이평선 상향돌파",
    category: "crossover",
    indicators: [
      { id: "sma", alias: "sma_fast", params: { period: 5 } },
      { id: "sma", alias: "sma_slow", params: { period: 20 } },
    ],
    condition: {
      leftIndicator: "sma_fast",
      operator: "cross_above",
      rightType: "indicator",
      rightIndicator: "sma_slow",
    },
  },
  {
    id: "dead_cross",
    label: "데드크로스",
    description: "단기 이평선이 장기 이평선 하향돌파",
    category: "crossover",
    indicators: [
      { id: "sma", alias: "sma_fast", params: { period: 5 } },
      { id: "sma", alias: "sma_slow", params: { period: 20 } },
    ],
    condition: {
      leftIndicator: "sma_fast",
      operator: "cross_below",
      rightType: "indicator",
      rightIndicator: "sma_slow",
    },
  },
  // MACD 시그널
  {
    id: "macd_bull",
    label: "MACD 매수 시그널",
    description: "MACD가 시그널선 상향돌파",
    category: "crossover",
    indicators: [
      { id: "macd", alias: "macd_1", params: { fast: 12, slow: 26, signal: 9 }, output: "value" },
      { id: "macd", alias: "macd_1_sig", params: { fast: 12, slow: 26, signal: 9 }, output: "signal" },
    ],
    condition: {
      leftIndicator: "macd_1",
      leftOutput: "value",
      operator: "cross_above",
      rightType: "indicator",
      rightIndicator: "macd_1_sig",
      rightOutput: "signal",
    },
  },
  {
    id: "macd_bear",
    label: "MACD 매도 시그널",
    description: "MACD가 시그널선 하향돌파",
    category: "crossover",
    indicators: [
      { id: "macd", alias: "macd_1", params: { fast: 12, slow: 26, signal: 9 }, output: "value" },
      { id: "macd", alias: "macd_1_sig", params: { fast: 12, slow: 26, signal: 9 }, output: "signal" },
    ],
    condition: {
      leftIndicator: "macd_1",
      leftOutput: "value",
      operator: "cross_below",
      rightType: "indicator",
      rightIndicator: "macd_1_sig",
      rightOutput: "signal",
    },
  },
  // 볼린저 밴드
  {
    id: "bb_lower_touch",
    label: "볼린저 하단 터치",
    description: "종가가 볼린저밴드 하단 이하",
    category: "band",
    indicators: [{ id: "bollinger", alias: "bb_1", params: { period: 20, std: 2 }, output: "lower" }],
    condition: {
      leftIndicator: "close",
      operator: "less_equal",
      rightType: "indicator",
      rightIndicator: "bb_1",
      rightOutput: "lower",
    },
  },
  {
    id: "bb_upper_touch",
    label: "볼린저 상단 터치",
    description: "종가가 볼린저밴드 상단 이상",
    category: "band",
    indicators: [{ id: "bollinger", alias: "bb_1", params: { period: 20, std: 2 }, output: "upper" }],
    condition: {
      leftIndicator: "close",
      operator: "greater_equal",
      rightType: "indicator",
      rightIndicator: "bb_1",
      rightOutput: "upper",
    },
  },
  // 스토캐스틱
  {
    id: "stoch_oversold",
    label: "스토캐스틱 과매도",
    description: "%K가 20 아래일 때",
    category: "oscillator",
    indicators: [{ id: "stochastic", alias: "stoch_1", params: { k_period: 14, d_period: 3 }, output: "k" }],
    condition: {
      leftIndicator: "stoch_1",
      leftOutput: "k",
      operator: "less_than",
      rightType: "value",
      rightValue: 20,
    },
  },
  {
    id: "stoch_overbought",
    label: "스토캐스틱 과매수",
    description: "%K가 80 위일 때",
    category: "oscillator",
    indicators: [{ id: "stochastic", alias: "stoch_1", params: { k_period: 14, d_period: 3 }, output: "k" }],
    condition: {
      leftIndicator: "stoch_1",
      leftOutput: "k",
      operator: "greater_than",
      rightType: "value",
      rightValue: 80,
    },
  },
  {
    id: "recent_high_breakout",
    label: "최근 고점 돌파",
    description: "종가가 최근 완료 봉 최고가를 상향돌파할 때",
    category: "trend",
    indicators: [{ id: "highest_high", alias: "recent_high_1", params: { lookback_bars: 20, offset_bars: 1 } }],
    condition: {
      leftIndicator: "close",
      operator: "cross_above",
      rightType: "indicator",
      rightIndicator: "recent_high_1",
      rightOutput: "value",
    },
  },
  {
    id: "recent_low_breakdown",
    label: "최근 저점 이탈",
    description: "종가가 최근 완료 봉 최저가를 하향이탈할 때",
    category: "trend",
    indicators: [{ id: "lowest_low", alias: "recent_low_1", params: { lookback_bars: 20, offset_bars: 1 } }],
    condition: {
      leftIndicator: "close",
      operator: "cross_below",
      rightType: "indicator",
      rightIndicator: "recent_low_1",
      rightOutput: "value",
    },
  },
  {
    id: "recent_high_pullback_reclaim",
    label: "최근 고점 하락폭 복귀",
    description: "최근 고점 기준 하락 트리거선을 다시 상향돌파할 때",
    category: "band",
    indicators: [
      {
        id: "recent_extrema_band",
        alias: "extrema_ratio_1",
        params: {
          lookback_bars: 20,
          offset_bars: 1,
          anchor_side: "high",
          anchor_percent: 10,
          other_side_mode: "ratio",
          other_side_percent: 5,
          other_side_ratio: 0.5,
        },
        output: "high_trigger",
      },
    ],
    condition: {
      leftIndicator: "close",
      operator: "cross_above",
      rightType: "indicator",
      rightIndicator: "extrema_ratio_1",
      rightOutput: "high_trigger",
    },
  },
  {
    id: "recent_low_rebound_break",
    label: "최근 저점 반등선 이탈",
    description: "최근 저점 기준 상승 트리거선을 다시 하향이탈할 때",
    category: "band",
    indicators: [
      {
        id: "recent_extrema_band",
        alias: "extrema_abs_1",
        params: {
          lookback_bars: 20,
          offset_bars: 1,
          anchor_side: "high",
          anchor_percent: 10,
          other_side_mode: "absolute",
          other_side_percent: 5,
          other_side_ratio: 0.5,
        },
        output: "low_trigger",
      },
    ],
    condition: {
      leftIndicator: "close",
      operator: "cross_below",
      rightType: "indicator",
      rightIndicator: "extrema_abs_1",
      rightOutput: "low_trigger",
    },
  },
  {
    id: "recent_low_anchor_rebound",
    label: "최근 저점 기준 반등 진입",
    description: "최근 저점을 기준축으로 잡은 반등 트리거를 상향돌파할 때",
    category: "band",
    indicators: [
      {
        id: "recent_extrema_band",
        alias: "extrema_low_anchor_1",
        params: {
          lookback_bars: 20,
          offset_bars: 1,
          anchor_side: "low",
          anchor_percent: 6,
          other_side_mode: "ratio",
          other_side_percent: 8,
          other_side_ratio: 1,
        },
        output: "low_trigger",
      },
    ],
    condition: {
      leftIndicator: "close",
      operator: "cross_above",
      rightType: "indicator",
      rightIndicator: "extrema_low_anchor_1",
      rightOutput: "low_trigger",
    },
  },
];

// 인기 지표 (지표 선택 UI 상단에 표시)
export const POPULAR_INDICATORS = [
  "rsi",
  "sma",
  "ema",
  "macd",
  "bollinger",
  "stochastic",
  "ma_gap_pct",
  "highest_high",
  "lowest_low",
  "high_breakout_level",
  "recent_extrema_band",
];

// ============================================================
// Candlestick Signal Types
// ============================================================
