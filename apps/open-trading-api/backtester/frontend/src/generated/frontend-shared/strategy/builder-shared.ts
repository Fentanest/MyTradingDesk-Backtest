// AUTO-SHARED builder types — single source of truth for strategy_builder & backtester.
// Synced into each app's src/generated/frontend-shared/ by scripts/sync-frontend-shared.mjs.
// Only byte-identical, dependency-closed definitions live here; app-specific/diverged
// builder types stay in each app's src/types/builder.ts.

export interface IndicatorOutput {
  id: string;
  name: string;
  description?: string;
}

export type ConditionOperator =
  | "greater_than"
  | "less_than"
  | "greater_equal"
  | "less_equal"
  | "cross_above"
  | "cross_below"
  | "equals"
  | "not_equal"
  | "breaks"
  | "between"
  | "rising"
  | "falling";

export interface BuilderMetadata {
  id: string;
  name: string;
  description: string;
  category: string;
  tags: string[];
  author: string;
}

export interface YamlCandlestick {
  id: string;
  alias: string;
}

export const OPERATOR_LABELS: Record<ConditionOperator, string> = {
  greater_than: ">",
  less_than: "<",
  greater_equal: "≥",
  less_equal: "≤",
  cross_above: "상향돌파",
  cross_below: "하향돌파",
  equals: "=",
  not_equal: "≠",
  breaks: "초과 (breaks)",
  between: "범위 (between)",
  rising: "연속 상승",
  falling: "연속 하락",
};

export const CROSS_OPERATORS: ConditionOperator[] = ["cross_above", "cross_below"];

export const OPERATOR_OPTIONS: { value: ConditionOperator; label: string }[] = [
  { value: "greater_than", label: ">" },
  { value: "less_than", label: "<" },
  { value: "greater_equal", label: "≥" },
  { value: "less_equal", label: "≤" },
  { value: "cross_above", label: "상향돌파" },
  { value: "cross_below", label: "하향돌파" },
  { value: "equals", label: "=" },
  { value: "not_equal", label: "≠" },
  { value: "breaks", label: "초과 (breaks)" },
  { value: "between", label: "범위 (between)" },
  { value: "rising", label: "연속 상승" },
  { value: "falling", label: "연속 하락" },
];

export interface ConditionTemplate {
  id: string;
  label: string;
  description: string;
  category: "oscillator" | "crossover" | "band" | "trend";
  indicators: Array<{
    id: string;
    alias: string;
    params: Record<string, number | string>;
    output?: string;
  }>;
  condition: {
    leftIndicator: string;
    leftOutput?: string;
    operator: ConditionOperator;
    rightType: "indicator" | "value";
    rightIndicator?: string;
    rightOutput?: string;
    rightValue?: number;
  };
}

export type CandlestickSignal = "bullish" | "bearish" | "detected";

export const CANDLESTICK_SIGNAL_LABELS: Record<CandlestickSignal, string> = {
  bullish: "강세 신호",
  bearish: "약세 신호",
  detected: "감지",
};

export const CANDLESTICK_SIGNAL_OPTIONS: { value: CandlestickSignal; label: string; description: string }[] = [
  { value: "bullish", label: "강세 신호", description: "패턴 값 > 0 (양수)" },
  { value: "bearish", label: "약세 신호", description: "패턴 값 < 0 (음수)" },
  { value: "detected", label: "감지", description: "패턴 값 ≠ 0 (강세/약세 무관)" },
];

export interface CandlestickTemplate {
  id: string;
  label: string;
  description: string;
  category: "single" | "double" | "triple" | "reversal";
  patternId: string;
  signal: CandlestickSignal;
}

export const CANDLESTICK_TEMPLATES: CandlestickTemplate[] = [
  // 반전 패턴 (Reversal)
  {
    id: "hammer_reversal",
    label: "망치형 반전",
    description: "망치형 패턴 강세 신호 (하락 후 상승 반전)",
    category: "reversal",
    patternId: "hammer",
    signal: "bullish",
  },
  {
    id: "engulfing_bullish",
    label: "장악형 매수",
    description: "장악형 패턴 강세 신호 (강한 상승 반전)",
    category: "reversal",
    patternId: "engulfing",
    signal: "bullish",
  },
  {
    id: "engulfing_bearish",
    label: "장악형 매도",
    description: "장악형 패턴 약세 신호 (강한 하락 반전)",
    category: "reversal",
    patternId: "engulfing",
    signal: "bearish",
  },
  {
    id: "morning_star_buy",
    label: "샛별형 매수",
    description: "샛별형 패턴 강세 신호 (강한 상승 반전)",
    category: "triple",
    patternId: "morning_star",
    signal: "bullish",
  },
  {
    id: "evening_star_sell",
    label: "저녁별형 매도",
    description: "저녁별형 패턴 약세 신호 (강한 하락 반전)",
    category: "triple",
    patternId: "evening_star",
    signal: "bearish",
  },
  // 단일 캔들 패턴
  {
    id: "doji_detect",
    label: "도지 감지",
    description: "도지 패턴 감지 (우유부단, 추세 전환 가능)",
    category: "single",
    patternId: "doji",
    signal: "detected",
  },
  {
    id: "shooting_star_sell",
    label: "유성형 매도",
    description: "유성형 패턴 약세 신호 (상승 후 하락 반전)",
    category: "single",
    patternId: "shooting_star",
    signal: "bearish",
  },
  // 이중 캔들 패턴
  {
    id: "harami_bullish",
    label: "잉태형 매수",
    description: "잉태형 패턴 강세 신호",
    category: "double",
    patternId: "harami",
    signal: "bullish",
  },
  {
    id: "piercing_buy",
    label: "관통형 매수",
    description: "관통형 패턴 강세 신호 (상승 반전)",
    category: "double",
    patternId: "piercing",
    signal: "bullish",
  },
  {
    id: "dark_cloud_sell",
    label: "먹구름형 매도",
    description: "먹구름형 패턴 약세 신호 (하락 반전)",
    category: "double",
    patternId: "dark_cloud_cover",
    signal: "bearish",
  },
  // 삼중 캔들 패턴
  {
    id: "three_white_soldiers_buy",
    label: "적삼병 매수",
    description: "적삼병 패턴 강세 신호 (강한 상승 추세)",
    category: "triple",
    patternId: "three_white_soldiers",
    signal: "bullish",
  },
  {
    id: "three_black_crows_sell",
    label: "흑삼병 매도",
    description: "흑삼병 패턴 약세 신호 (강한 하락 추세)",
    category: "triple",
    patternId: "three_black_crows",
    signal: "bearish",
  },
];

export const CANDLESTICK_TEMPLATE_CATEGORY_LABELS: Record<CandlestickTemplate["category"], string> = {
  reversal: "반전 패턴",
  single: "단일 캔들",
  double: "이중 캔들",
  triple: "삼중 캔들",
};

export const POPULAR_CANDLESTICK_PATTERNS = [
  "hammer",
  "engulfing",
  "morning_star",
  "doji",
  "three_white_soldiers",
  "shooting_star",
];
