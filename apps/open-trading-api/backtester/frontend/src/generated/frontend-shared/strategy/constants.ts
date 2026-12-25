/**
 * Indicator and candlestick pattern constants.
 *
 * The catalog is maintained for builder UX and YAML authoring even though the
 * current Rust runtime supports only a subset of these indicators directly.
 */

import { STRATEGY_TIMEFRAME_OPTIONS } from "./strategy-timeframes";
import type { IndicatorDefinition, IndicatorCategory } from "./builder-types";

// ============================================================
// Category Labels
// ============================================================

export const CATEGORY_LABELS: Record<IndicatorCategory, string> = {
  moving_average: "이동평균",
  oscillator: "오실레이터",
  trend: "추세",
  volume: "거래량",
  volatility: "변동성",
  pattern: "패턴",
  misc: "기타",
  candlestick: "캔들스틱",
};

export const CATEGORY_ORDER: IndicatorCategory[] = [
  "moving_average",
  "oscillator",
  "trend",
  "volume",
  "volatility",
  "pattern",
  "misc",
  "candlestick",
];

/** Daily MA availability is determined from the execution's actual history. */
export const DAILY_MOVING_AVERAGE_LIMIT_REASON = "실행 시 확보 봉 수로 판정";

// ============================================================
// Indicator Definitions (80 indicators)
// ============================================================

const INDICATOR_SOURCE_PARAM = {
  name: "source",
  type: "string" as const,
  default: "close",
  description: "입력 원천: 가격 필드(close/open/high/low/volume/hl2/hlc3/ohlc4) 또는 다른 지표 별칭",
  options: [
    { value: "close", label: "종가 (close)" },
    { value: "open", label: "시가 (open)" },
    { value: "high", label: "고가 (high)" },
    { value: "low", label: "저가 (low)" },
    { value: "volume", label: "거래량 (volume)" },
    { value: "hl2", label: "중간가 (H+L)/2" },
    { value: "hlc3", label: "대표가 (H+L+C)/3" },
    { value: "ohlc4", label: "평균가 (O+H+L+C)/4" },
  ],
};

const INDICATOR_CATALOG: IndicatorDefinition[] = [
  // ============================================================
  // Moving Averages (14)
  // ============================================================
  {
    id: "sma",
    name: "Simple Moving Average",
    nameKo: "단순 이동평균",
    category: "moving_average",
    description: "주어진 기간의 단순 평균",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 500 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "ema",
    name: "Exponential Moving Average",
    nameKo: "지수 이동평균",
    category: "moving_average",
    description: "최근 데이터에 더 큰 가중치를 부여하는 이동평균",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 500 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "dema",
    name: "Double EMA",
    nameKo: "이중 지수 이동평균",
    category: "moving_average",
    description: "EMA의 지연을 줄인 이동평균",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 500 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "tema",
    name: "Triple EMA",
    nameKo: "삼중 지수 이동평균",
    category: "moving_average",
    description: "DEMA보다 더 지연을 줄인 이동평균",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 500 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "hma",
    name: "Hull Moving Average",
    nameKo: "헐 이동평균",
    category: "moving_average",
    description: "노이즈를 줄이면서 빠른 반응을 보이는 이동평균",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 500 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "kama",
    name: "Kaufman Adaptive MA",
    nameKo: "카우프만 적응형",
    category: "moving_average",
    description: "시장 변동성에 따라 민감도가 조절되는 이동평균",
    params: [
      { name: "period", type: "number", default: 10, min: 1, max: 500 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "alma",
    name: "Arnaud Legoux MA",
    nameKo: "아르노 르구",
    category: "moving_average",
    description: "가우시안 필터를 사용한 이동평균",
    params: [
      { name: "period", type: "number", default: 9, min: 1, max: 500 },
      { name: "sigma", type: "number", default: 6, min: 0.1, max: 20 },
      { name: "offset", type: "number", default: 0.85, min: 0, max: 1, step: 0.05 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "lwma",
    name: "Linear Weighted MA",
    nameKo: "선형 가중 이동평균",
    category: "moving_average",
    description: "최근 데이터에 선형적으로 큰 가중치를 부여",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 500 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "trima",
    name: "Triangular MA",
    nameKo: "삼각 이동평균",
    category: "moving_average",
    description: "중간 데이터에 더 큰 가중치를 부여하는 이동평균",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 500 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "t3",
    name: "T3 Moving Average",
    nameKo: "T3 이동평균",
    category: "moving_average",
    description: "부드러운 곡선을 만드는 고급 이동평균",
    params: [
      { name: "period", type: "number", default: 10, min: 1, max: 500 },
      { name: "volume_factor", type: "number", default: 0.7, min: 0, max: 1, step: 0.1 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "zlema",
    name: "Zero Lag EMA",
    nameKo: "제로 래그 EMA",
    category: "moving_average",
    description: "지연을 최소화한 지수 이동평균",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 500 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "wma",
    name: "Wilder Moving Average (RMA)",
    nameKo: "와일더 이동평균 (RMA)",
    category: "moving_average",
    description: "RSI·ATR에서 사용되는 와일더 평활 이동평균 (선형 가중 이동평균은 lwma)",
    params: [
      { name: "period", type: "number", default: 14, min: 1, max: 500 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "frama",
    name: "Fractal Adaptive MA",
    nameKo: "프랙탈 적응형",
    category: "moving_average",
    description: "프랙탈 차원을 기반으로 조절되는 이동평균",
    params: [{ name: "period", type: "number", default: 16, min: 1, max: 500 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "vidya",
    name: "VIDYA",
    nameKo: "VIDYA (변동지수 적응형 이동평균)",
    category: "moving_average",
    description: "변동 지수 동적 평균",
    params: [
      { name: "period", type: "number", default: 14, min: 1, max: 500 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },

  // ============================================================
  // Oscillators (20)
  // ============================================================
  {
    id: "price_source",
    name: "Price Source",
    nameKo: "봉 가격",
    category: "misc",
    description: "선택한 종목/지수와 시간봉의 캔들 필드를 그대로 가져옵니다.",
    params: [],
    outputs: [
      { id: "close", name: "종가" },
      { id: "open", name: "시가" },
      { id: "high", name: "고가" },
      { id: "low", name: "저가" },
      { id: "volume", name: "거래량" },
      { id: "change", name: "변화량" },
    ],
    defaultOutput: "close",
  },
  {
    id: "rsi",
    name: "RSI",
    nameKo: "RSI (상대강도지수)",
    category: "oscillator",
    description: "상대강도지수 (0-100)",
    params: [
      { name: "period", type: "number", default: 14, min: 1, max: 100 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "stochastic",
    name: "Stochastic",
    nameKo: "스토캐스틱",
    category: "oscillator",
    description: "스토캐스틱 오실레이터 (Fast/Slow %K, %D — smooth_k=1 Fast, 3 Slow)",
    params: [
      { name: "k_period", type: "number", default: 14, min: 1, max: 100 },
      { name: "d_period", type: "number", default: 3, min: 1, max: 100 },
      { name: "smooth_k", type: "number", default: 1, min: 1, max: 50 },
    ],
    outputs: [
      { id: "k", name: "%K" },
      { id: "d", name: "%D" },
    ],
    defaultOutput: "k",
  },
  {
    id: "stochrsi",
    name: "Stochastic RSI",
    nameKo: "스토캐스틱 RSI",
    category: "oscillator",
    description: "RSI에 스토캐스틱을 적용한 지표",
    params: [
      { name: "rsi_period", type: "number", default: 14, min: 1, max: 100 },
      { name: "stoch_period", type: "number", default: 14, min: 1, max: 100 },
      { name: "k_period", type: "number", default: 3, min: 1, max: 100 },
      { name: "d_period", type: "number", default: 3, min: 1, max: 100 },
    ],
    outputs: [
      { id: "k", name: "%K" },
      { id: "d", name: "%D" },
    ],
    defaultOutput: "k",
  },
  {
    id: "macd",
    name: "MACD",
    nameKo: "MACD (이동평균 수렴·발산)",
    category: "oscillator",
    description: "이동평균 수렴/발산 지표",
    params: [
      { name: "fast", type: "number", default: 12, min: 1, max: 100 },
      { name: "slow", type: "number", default: 26, min: 1, max: 200 },
      { name: "signal", type: "number", default: 9, min: 1, max: 100 },
    ],
    outputs: [
      { id: "value", name: "MACD 주선" },
      { id: "signal", name: "시그널선" },
      { id: "histogram", name: "히스토그램 (주선-시그널)" },
    ],
    defaultOutput: "value",
  },
  {
    id: "cci",
    name: "CCI",
    nameKo: "CCI (상품채널지수)",
    category: "oscillator",
    description: "상품채널지수",
    params: [{ name: "period", type: "number", default: 20, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "williams_r",
    name: "Williams %R",
    nameKo: "윌리엄스 %R",
    category: "oscillator",
    description: "윌리엄스 %R (-100~0)",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "momentum",
    name: "Momentum",
    nameKo: "모멘텀",
    category: "oscillator",
    description: "가격 변화율 (백분율)",
    params: [
      { name: "period", type: "number", default: 10, min: 1, max: 100 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "roc",
    name: "Rate of Change",
    nameKo: "변화율",
    category: "oscillator",
    description: "가격 변화율",
    params: [
      { name: "period", type: "number", default: 10, min: 1, max: 100 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "apo",
    name: "APO",
    nameKo: "APO (절대 가격 오실레이터)",
    category: "oscillator",
    description: "절대 가격 오실레이터",
    params: [
      { name: "fast", type: "number", default: 12, min: 1, max: 100 },
      { name: "slow", type: "number", default: 26, min: 1, max: 200 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "ppo",
    name: "PPO",
    nameKo: "PPO (백분율 가격 오실레이터)",
    category: "oscillator",
    description: "백분율 가격 오실레이터",
    params: [
      { name: "fast", type: "number", default: 12, min: 1, max: 100 },
      { name: "slow", type: "number", default: 26, min: 1, max: 200 },
    ],
    outputs: [
      { id: "value", name: "PPO" },
      { id: "signal", name: "시그널" },
      { id: "histogram", name: "히스토그램" },
    ],
    defaultOutput: "value",
  },
  {
    id: "aroon",
    name: "Aroon",
    nameKo: "아룬",
    category: "oscillator",
    description: "아룬 오실레이터",
    params: [
      { name: "up_period", type: "number", default: 25, min: 1, max: 100 },
      { name: "down_period", type: "number", default: 25, min: 1, max: 100 },
    ],
    outputs: [
      { id: "value", name: "오실레이터" },
      { id: "aroon_up", name: "Aroon Up" },
      { id: "aroon_down", name: "Aroon Down" },
    ],
    defaultOutput: "value",
  },
  {
    id: "cmo",
    name: "CMO",
    nameKo: "CMO (챈드 모멘텀 오실레이터)",
    category: "oscillator",
    description: "챈드 모멘텀 오실레이터",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "ao",
    name: "Awesome Oscillator",
    nameKo: "AO (오썸 오실레이터)",
    category: "oscillator",
    description: "오썸 오실레이터",
    params: [
      { name: "fast", type: "number", default: 5, min: 1, max: 100 },
      { name: "slow", type: "number", default: 34, min: 1, max: 200 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "cho",
    name: "Chaikin Oscillator",
    nameKo: "채킨 오실레이터",
    category: "oscillator",
    description: "채킨 오실레이터 — 채킨 누적/분산 흐름의 단기·장기 EMA 차이 (0 중심)",
    params: [
      { name: "fast", type: "number", default: 3, min: 1, max: 100 },
      { name: "slow", type: "number", default: 10, min: 1, max: 200 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "ultosc",
    name: "Ultimate Oscillator",
    nameKo: "궁극 오실레이터",
    category: "oscillator",
    description: "궁극 오실레이터 — 3개 기간(7/14/28) 가중 매수 압력 (0~100)",
    params: [
      { name: "period1", type: "number", default: 7, min: 1, max: 100 },
      { name: "period2", type: "number", default: 14, min: 1, max: 100 },
      { name: "period3", type: "number", default: 28, min: 1, max: 200 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "trix",
    name: "TRIX",
    nameKo: "TRIX (추세 변화율)",
    category: "oscillator",
    description: "TRIX 오실레이터",
    params: [{ name: "period", type: "number", default: 15, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "tsi",
    name: "TSI",
    nameKo: "TSI (참 강도 지수)",
    category: "oscillator",
    description: "참 강도 지수",
    params: [
      { name: "long_period", type: "number", default: 25, min: 1, max: 100 },
      { name: "short_period", type: "number", default: 13, min: 1, max: 100 },
      { name: "signal_period", type: "number", default: 7, min: 1, max: 100 },
    ],
    outputs: [
      { id: "value", name: "TSI" },
      { id: "signal", name: "시그널" },
    ],
    defaultOutput: "value",
  },
  {
    id: "rvi",
    name: "RVI",
    nameKo: "RVI (상대 활력 지수)",
    category: "oscillator",
    description: "상대 활력 지수",
    params: [{ name: "period", type: "number", default: 10, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "dpo",
    name: "DPO",
    nameKo: "DPO (추세 제거 가격 오실레이터)",
    category: "oscillator",
    description: "추세 제거 가격 오실레이터",
    params: [{ name: "period", type: "number", default: 20, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "kvo",
    name: "Klinger Volume",
    nameKo: "클링거 거래량",
    category: "oscillator",
    description: "클링거 거래량 오실레이터",
    params: [
      { name: "fast", type: "number", default: 34, min: 1, max: 100 },
      { name: "slow", type: "number", default: 55, min: 1, max: 200 },
      { name: "signal", type: "number", default: 13, min: 1, max: 100 },
    ],
    outputs: [
      { id: "value", name: "KVO" },
      { id: "signal", name: "시그널" },
    ],
    defaultOutput: "value",
  },

  // ============================================================
  // Trend Indicators (12)
  // ============================================================
  {
    id: "adx",
    name: "ADX",
    nameKo: "ADX (평균방향지수)",
    category: "trend",
    description: "평균방향지수 (추세 강도)",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [
      { id: "value", name: "ADX" },
      { id: "plus_di", name: "+DI" },
      { id: "minus_di", name: "-DI" },
    ],
    defaultOutput: "value",
  },
  {
    id: "adxr",
    name: "ADXR",
    nameKo: "ADXR (평균방향지수 등급)",
    category: "trend",
    description: "평균방향운동등급",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "ichimoku",
    name: "Ichimoku",
    nameKo: "일목균형표",
    category: "trend",
    description: "일목균형표 (텐칸, 기준, 선행A/B, 후행)",
    params: [
      { name: "tenkan", type: "number", default: 9, min: 1, max: 100 },
      { name: "kijun", type: "number", default: 26, min: 1, max: 200 },
      { name: "senkou_b", type: "number", default: 52, min: 1, max: 300 },
    ],
    outputs: [
      { id: "tenkan", name: "텐칸선" },
      { id: "kijun", name: "기준선" },
      { id: "senkou_a", name: "선행 A" },
      { id: "senkou_b", name: "선행 B" },
      { id: "chikou", name: "후행" },
    ],
    defaultOutput: "tenkan",
  },
  {
    id: "sar",
    name: "Parabolic SAR",
    nameKo: "파라볼릭 SAR",
    category: "trend",
    description: "파라볼릭 스탑 앤 리버스",
    params: [
      { name: "af_start", type: "number", default: 0.02, min: 0.01, max: 0.2, step: 0.01 },
      { name: "af_step", type: "number", default: 0.02, min: 0.01, max: 0.2, step: 0.01 },
      { name: "af_max", type: "number", default: 0.2, min: 0.1, max: 0.5, step: 0.05 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "vortex",
    name: "Vortex",
    nameKo: "볼텍스",
    category: "trend",
    description: "볼텍스 지표 (+VI, -VI)",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [
      { id: "plus_vi", name: "+VI" },
      { id: "minus_vi", name: "-VI" },
    ],
    defaultOutput: "plus_vi",
  },
  {
    id: "chop",
    name: "Choppiness Index",
    nameKo: "혼잡 지수",
    category: "trend",
    description: "시장의 혼잡 정도 (0-100)",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "kst",
    name: "KST",
    nameKo: "KST (장단기 추세 확인)",
    category: "trend",
    description: "장단기 ROC 가중 합으로 추세 전환을 확인하는 지표 (0 중심)",
    params: [
      { name: "roc1", type: "number", default: 10, min: 1, max: 100 },
      { name: "roc2", type: "number", default: 15, min: 1, max: 100 },
      { name: "roc3", type: "number", default: 20, min: 1, max: 100 },
      { name: "roc4", type: "number", default: 30, min: 1, max: 100 },
    ],
    outputs: [
      { id: "value", name: "KST" },
      { id: "signal", name: "시그널" },
    ],
    defaultOutput: "value",
  },
  {
    id: "coppock",
    name: "Coppock Curve",
    nameKo: "코폭 곡선",
    category: "trend",
    description: "코폭 곡선 — 장단기 ROC를 WMA로 평활한 추세 전환 지표 (0 중심)",
    params: [
      { name: "short_roc", type: "number", default: 11, min: 1, max: 100 },
      { name: "long_roc", type: "number", default: 14, min: 1, max: 100 },
      { name: "wma", type: "number", default: 10, min: 1, max: 100 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "supertrend",
    name: "SuperTrend",
    nameKo: "슈퍼트렌드",
    category: "trend",
    description: "슈퍼트렌드 지표",
    params: [
      { name: "period", type: "number", default: 10, min: 1, max: 100 },
      { name: "multiplier", type: "number", default: 3, min: 0.5, max: 10, step: 0.5 },
    ],
    outputs: [
      { id: "value", name: "값" },
      { id: "direction", name: "방향 (+1/-1)" },
    ],
    defaultOutput: "value",
  },
  {
    id: "mass_index",
    name: "Mass Index",
    nameKo: "매스 인덱스",
    category: "trend",
    description: "매스 인덱스 — 고가·저가 범위의 EMA 비율 합 (14.2↑/27↓ 반전 신호)",
    params: [
      { name: "ema_period", type: "number", default: 9, min: 1, max: 100 },
      { name: "sum_period", type: "number", default: 25, min: 1, max: 100 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "schaff",
    name: "Schaff Trend Cycle",
    nameKo: "샤프 추세 사이클",
    category: "trend",
    description: "샤프 추세 사이클 — MACD를 0~100으로 정규화한 추세 순환 (0~100)",
    params: [
      { name: "cycle", type: "number", default: 10, min: 1, max: 100 },
      { name: "fast", type: "number", default: 23, min: 1, max: 100 },
      { name: "slow", type: "number", default: 50, min: 1, max: 200 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "fisher",
    name: "Fisher Transform",
    nameKo: "피셔 변환",
    category: "trend",
    description: "피셔 변환 — 가격을 정규분포화한 추세 전환 오실레이터 (0 중심)",
    params: [{ name: "period", type: "number", default: 10, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },

  // ============================================================
  // Volume Indicators (14)
  // ============================================================
  {
    id: "obv",
    name: "OBV",
    nameKo: "OBV (거래량 균형)",
    category: "volume",
    description: "거래량 균형 지표",
    params: [],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "ad",
    name: "A/D",
    nameKo: "누적/분산",
    category: "volume",
    description: "누적/분산 지표",
    params: [],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "adl",
    name: "A/D Line",
    nameKo: "누적/분산 라인",
    category: "volume",
    description: "누적/분산 라인 — 종가 위치에 따라 거래량을 누적한 자금 흐름 (0 중심)",
    params: [],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "cmf",
    name: "CMF",
    nameKo: "채킨 MF",
    category: "volume",
    description: "채킨 머니플로우",
    params: [{ name: "period", type: "number", default: 20, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "mfi",
    name: "MFI",
    nameKo: "MFI (자금흐름지수)",
    category: "volume",
    description: "자금흐름지수 (0-100)",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "force",
    name: "Force Index",
    nameKo: "포스 인덱스",
    category: "volume",
    description: "포스 인덱스 — 가격 변화량 × 거래량으로 매수·매도 압력 측정 (0 중심)",
    params: [{ name: "period", type: "number", default: 13, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "vwap",
    name: "VWAP",
    nameKo: "VWAP (거래량 가중 평균가)",
    category: "volume",
    description: "거래량 가중 평균가",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 500 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "session_vwap",
    name: "Session VWAP",
    nameKo: "세션 VWAP",
    category: "volume",
    description: "분봉(장중) 전용 — 시장 거래일 시작 기준 누적 VWAP (KR KST / US ET 세션 리셋). 일봉에서는 HLC3와 같습니다",
    params: [],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "volume_sma",
    name: "Volume SMA",
    nameKo: "거래량 이동평균",
    category: "volume",
    description: "최근 N봉 거래량의 단순 평균",
    params: [{ name: "period", type: "number", default: 20, min: 1, max: 500 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "volume_ema",
    name: "Volume EMA",
    nameKo: "거래량 지수이동평균",
    category: "volume",
    description: "최근 N봉 거래량의 지수이동평균",
    params: [{ name: "period", type: "number", default: 20, min: 1, max: 500 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "turnover",
    name: "Turnover",
    nameKo: "거래대금",
    category: "volume",
    description: "종가×거래량 (period>1이면 N봉 평균 거래대금)",
    params: [{ name: "period", type: "number", default: 1, min: 1, max: 500 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "foreign_net_buy",
    name: "Foreign Net Buy",
    nameKo: "외국인 순매수 (국장)",
    category: "volume",
    leanUnsupported: true,
    description: "국내(KR) KIS 일별 외국인 순매수 금액(백만원)·수량(주)·연속 순매수 일수 (미국 미지원)",
    params: [{ name: "period", type: "number", default: 1, min: 1, max: 60 }],
    outputs: [
      { id: "value", name: "순매수 금액(백만원)" },
      { id: "qty", name: "순매수 수량(주)" },
      { id: "consecutive_days", name: "연속 순매수 일수" },
    ],
    defaultOutput: "value",
  },
  {
    id: "inst_net_buy",
    name: "Institution Net Buy",
    nameKo: "기관 순매수 (국장)",
    category: "volume",
    leanUnsupported: true,
    description: "국내(KR) KIS 일별 기관 순매수 금액(백만원)·수량(주)·연속 순매수 일수 (미국 미지원)",
    params: [{ name: "period", type: "number", default: 1, min: 1, max: 60 }],
    outputs: [
      { id: "value", name: "순매수 금액(백만원)" },
      { id: "qty", name: "순매수 수량(주)" },
      { id: "consecutive_days", name: "연속 순매수 일수" },
    ],
    defaultOutput: "value",
  },
  {
    id: "retail_net_buy",
    name: "Retail Net Buy",
    nameKo: "개인 순매수 (국장)",
    category: "volume",
    leanUnsupported: true,
    description: "국내(KR) KIS 일별 개인 순매수 금액(백만원)·수량(주)·연속 순매수 일수 (미국 미지원)",
    params: [{ name: "period", type: "number", default: 1, min: 1, max: 60 }],
    outputs: [
      { id: "value", name: "순매수 금액(백만원)" },
      { id: "qty", name: "순매수 수량(주)" },
      { id: "consecutive_days", name: "연속 순매수 일수" },
    ],
    defaultOutput: "value",
  },
  {
    id: "volume_ratio",
    name: "Volume Ratio",
    nameKo: "거래량 비율",
    category: "volume",
    description: "기준 봉 거래량이 직전 평균 거래량의 몇 배인지 계산",
    params: [
      { name: "period", type: "number", default: 5, min: 1, max: 500 },
      { name: "offset_bars", type: "number", default: 1, min: 1, max: 50 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "volume_spike",
    name: "Volume Spike",
    nameKo: "거래량 스파이크",
    category: "volume",
    description: "현재 거래량이 직전 평균 대비 기준 배수 이상이면 1, 아니면 0",
    params: [
      { name: "period", type: "number", default: 5, min: 1, max: 500 },
      { name: "threshold_ratio", type: "number", default: 2, min: 0.1, max: 20, step: 0.05 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "ema_distance_pct",
    name: "EMA Distance %",
    nameKo: "EMA 이격률",
    category: "trend",
    description: "현재 종가가 기준 EMA에서 몇 % 위/아래에 있는지 계산",
    params: [{ name: "period", type: "number", default: 20, min: 1, max: 500 }],
    outputs: [{ id: "value", name: "이격률(%)" }],
    defaultOutput: "value",
  },
  {
    id: "ma_gap_pct",
    name: "MA Gap %",
    nameKo: "이평선 간 이격도",
    category: "trend",
    description: "두 단순 이동평균선 사이의 이격률과 최근 N봉 동안의 이격 변화량을 계산",
    params: [
      { name: "fast_period", type: "number", default: 60, min: 1, max: 500, description: "첫 번째 이동평균 기간" },
      { name: "slow_period", type: "number", default: 120, min: 1, max: 500, description: "두 번째 이동평균 기간" },
      { name: "lookback_bars", type: "number", default: 5, min: 1, max: 200, description: "변화량을 비교할 이전 봉 수" },
    ],
    outputs: [
      { id: "gap_pct", name: "이격률(%)" },
      { id: "change_pct", name: "이격 변화량(%p)" },
    ],
    defaultOutput: "gap_pct",
  },
  {
    id: "range_compression",
    name: "Range Compression",
    nameKo: "박스 수렴도",
    category: "volatility",
    description: "최근 짧은 박스 폭이 직전 더 긴 박스 폭 대비 얼마나 줄었는지 비율로 계산",
    params: [
      { name: "window_bars", type: "number", default: 4, min: 1, max: 100 },
      { name: "baseline_window_bars", type: "number", default: 12, min: 2, max: 200 },
      { name: "offset_bars", type: "number", default: 1, min: 1, max: 50 },
    ],
    outputs: [{ id: "value", name: "수렴 비율" }],
    defaultOutput: "value",
  },
  {
    id: "lower_high_count",
    name: "Lower High Count",
    nameKo: "낮아지는 고점 수",
    category: "pattern",
    description: "최근 N봉 안에서 이전 봉보다 고점이 낮아진 횟수를 계산",
    params: [
      { name: "lookback_bars", type: "number", default: 5, min: 2, max: 100 },
      { name: "offset_bars", type: "number", default: 1, min: 1, max: 50 },
    ],
    outputs: [{ id: "value", name: "횟수" }],
    defaultOutput: "value",
  },
  {
    id: "higher_low_count",
    name: "Higher Low Count",
    nameKo: "높아지는 저점 수",
    category: "pattern",
    description: "최근 N봉 안에서 이전 봉보다 저점이 높아진 횟수를 계산",
    params: [
      { name: "lookback_bars", type: "number", default: 5, min: 2, max: 100 },
      { name: "offset_bars", type: "number", default: 1, min: 1, max: 50 },
    ],
    outputs: [{ id: "value", name: "횟수" }],
    defaultOutput: "value",
  },
  {
    id: "rsi_regime",
    name: "RSI Regime",
    nameKo: "RSI 레짐",
    category: "trend",
    description: "최근 N봉 RSI가 강세 하한 위를 유지하는지, 약세 상한 아래로 눌렸는지 판정 (0/1)",
    params: [
      { name: "period", type: "number", default: 14, min: 1, max: 100 },
      { name: "lookback_bars", type: "number", default: 10, min: 1, max: 200 },
      { name: "bull_floor", type: "number", default: 40, min: 0, max: 100, step: 0.5 },
      { name: "bear_ceiling", type: "number", default: 60, min: 0, max: 100, step: 0.5 },
    ],
    outputs: [
      { id: "bull", name: "강세 레짐" },
      { id: "bear", name: "약세 레짐" },
    ],
    defaultOutput: "bull",
  },
  {
    id: "macd_divergence",
    name: "MACD Divergence",
    nameKo: "MACD 다이버전스",
    category: "oscillator",
    description: "최근 가격 고저점과 MACD선 고저점의 방향 차이로 상승·하락 다이버전스 판정 (0/1)",
    params: [
      { name: "fast", type: "number", default: 12, min: 1, max: 100 },
      { name: "slow", type: "number", default: 26, min: 2, max: 200 },
      { name: "signal", type: "number", default: 9, min: 1, max: 100 },
      { name: "pivot_span", type: "number", default: 3, min: 1, max: 12 },
      { name: "lookback_bars", type: "number", default: 20, min: 4, max: 200 },
    ],
    outputs: [
      { id: "bull", name: "강세 다이버전스" },
      { id: "bear", name: "약세 다이버전스" },
    ],
    defaultOutput: "bull",
  },
  {
    id: "rsi_divergence",
    name: "RSI Divergence",
    nameKo: "RSI 다이버전스",
    category: "oscillator",
    description: "최근 가격 고저점과 RSI 고저점의 방향 차이로 상승·하락 다이버전스 판정 (0/1)",
    params: [
      { name: "period", type: "number", default: 14, min: 1, max: 100 },
      { name: "pivot_span", type: "number", default: 3, min: 1, max: 12 },
      { name: "lookback_bars", type: "number", default: 20, min: 4, max: 200 },
    ],
    outputs: [
      { id: "bull", name: "강세 다이버전스" },
      { id: "bear", name: "약세 다이버전스" },
    ],
    defaultOutput: "bull",
  },
  {
    id: "stochastic_divergence",
    name: "Stochastic Divergence",
    nameKo: "스토캐스틱 다이버전스",
    category: "oscillator",
    description: "최근 가격 고저점과 스토캐스틱 %D 고저점의 방향 차이로 상승·하락 다이버전스 판정 (0/1)",
    params: [
      { name: "k_period", type: "number", default: 14, min: 1, max: 100 },
      { name: "d_period", type: "number", default: 3, min: 1, max: 50 },
      { name: "pivot_span", type: "number", default: 3, min: 1, max: 12 },
      { name: "lookback_bars", type: "number", default: 20, min: 4, max: 200 },
    ],
    outputs: [
      { id: "bull", name: "강세 다이버전스" },
      { id: "bear", name: "약세 다이버전스" },
    ],
    defaultOutput: "bull",
  },
  {
    id: "adaptive_exit",
    name: "Adaptive Exit",
    nameKo: "적응형 청산",
    category: "misc",
    description: "강한 RSI 추세에서는 과열 청산을 억제하고 최근 고점 기준 트레일 폭을 넓히는 적응형 청산 (가격·0/1 플래그)",
    params: [
      { name: "lookback_bars", type: "number", default: 12, min: 1, max: 200 },
      { name: "offset_bars", type: "number", default: 1, min: 1, max: 50 },
      { name: "trend_period", type: "number", default: 20, min: 1, max: 200 },
      { name: "rsi_period", type: "number", default: 14, min: 1, max: 100 },
      { name: "regime_lookback", type: "number", default: 10, min: 1, max: 100 },
      { name: "bull_floor", type: "number", default: 40, min: 0, max: 100, step: 0.5 },
      { name: "base_trail_pct", type: "number", default: 2.5, min: 0.1, max: 50, step: 0.1 },
      { name: "bull_trail_pct", type: "number", default: 4.5, min: 0.1, max: 50, step: 0.1 },
      { name: "overheat_rsi", type: "number", default: 72, min: 0, max: 100, step: 0.5 },
    ],
    outputs: [
      { id: "trail_level", name: "적응형 트레일 레벨" },
      { id: "inhibit_exit", name: "청산 억제" },
      { id: "allow_exit", name: "청산 허용" },
      { id: "overheat_exit", name: "과열 청산 허용" },
      { id: "bull_mode", name: "강세 보호 모드" },
      { id: "trail_pct", name: "적용 트레일 비율" },
    ],
    defaultOutput: "trail_level",
  },
  {
    id: "supercycle_regime",
    name: "Supercycle Regime",
    nameKo: "슈퍼사이클 레짐",
    category: "trend",
    description: "RSI 강세·EMA 기울기·ATR 확장·거래량 확장을 점수화한 강추세 판정 (0=아님, 1=활성)",
    params: [
      { name: "trend_period", type: "number", default: 20, min: 1, max: 200 },
      { name: "slope_lookback", type: "number", default: 3, min: 1, max: 50 },
      { name: "rsi_period", type: "number", default: 14, min: 1, max: 100 },
      { name: "regime_lookback", type: "number", default: 10, min: 1, max: 100 },
      { name: "bull_floor", type: "number", default: 40, min: 0, max: 100, step: 0.5 },
      { name: "atr_period", type: "number", default: 14, min: 1, max: 100 },
      { name: "atr_long_period", type: "number", default: 28, min: 2, max: 200 },
      { name: "min_atr_ratio", type: "number", default: 1.05, min: 0.5, max: 5, step: 0.01 },
      { name: "volume_period", type: "number", default: 5, min: 1, max: 100 },
      { name: "min_volume_ratio", type: "number", default: 1.2, min: 0.1, max: 20, step: 0.05 },
      { name: "min_score", type: "number", default: 3, min: 1, max: 4, step: 0.25 },
    ],
    outputs: [
      { id: "active", name: "슈퍼사이클 활성" },
      { id: "score", name: "레짐 점수" },
    ],
    defaultOutput: "active",
  },
  {
    id: "higher_tf_ema",
    name: "Higher TF EMA",
    nameKo: "상위 봉 EMA",
    category: "trend",
    description: "현재 봉 N개를 묶은 상위 봉 종가의 EMA — 분봉 전략에서 상위 추세 참조용 (분봉 권장)",
    params: [
      { name: "group_bars", type: "number", default: 5, min: 1, max: 30 },
      { name: "period", type: "number", default: 20, min: 1, max: 200 },
    ],
    outputs: [{ id: "value", name: "상위 EMA" }],
    defaultOutput: "value",
  },
  {
    id: "higher_tf_rsi_regime",
    name: "Higher TF RSI Regime",
    nameKo: "상위 봉 RSI 레짐",
    category: "trend",
    description: "상위 봉으로 묶은 종가의 RSI 강세·약세 레짐 — 분봉 전략에서 상위 레짐 참조용 (분봉 권장)",
    params: [
      { name: "group_bars", type: "number", default: 5, min: 1, max: 30 },
      { name: "period", type: "number", default: 14, min: 1, max: 100 },
      { name: "lookback_bars", type: "number", default: 10, min: 1, max: 100 },
      { name: "bull_floor", type: "number", default: 40, min: 0, max: 100, step: 0.5 },
      { name: "bear_ceiling", type: "number", default: 60, min: 0, max: 100, step: 0.5 },
    ],
    outputs: [
      { id: "bull", name: "상위 강세 레짐" },
      { id: "bear", name: "상위 약세 레짐" },
    ],
    defaultOutput: "bull",
  },
  {
    id: "vwma",
    name: "VWMA",
    nameKo: "VWMA (거래량 가중 이동평균)",
    category: "volume",
    description: "거래량 가중 이동평균",
    params: [{ name: "period", type: "number", default: 20, min: 1, max: 500 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "eom",
    name: "Ease of Movement",
    nameKo: "움직임의 용이성",
    category: "volume",
    description: "움직임의 용이성 — 거래량 대비 가격 이동 난이도 (0 중심, scale로 조정)",
    params: [
      { name: "period", type: "number", default: 14, min: 1, max: 100 },
      { name: "scale", type: "number", default: 10000, min: 1, max: 100000 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },

  // ============================================================
  // Volatility Indicators (10)
  // ============================================================
  {
    id: "atr",
    name: "ATR",
    nameKo: "ATR (평균진폭)",
    category: "volatility",
    description: "평균진폭",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "atr_trailing_stop",
    name: "ATR Trailing Stop",
    nameKo: "ATR 트레일링 스탑",
    category: "volatility",
    description: "최근 고점과 ATR 배수로 계산한 트레일링 스탑 가격선 (가격 단위)",
    params: [
      { name: "atr_period", type: "number", default: 14, min: 1, max: 100 },
      { name: "lookback_bars", type: "number", default: 20, min: 1, max: 200 },
      { name: "multiplier", type: "number", default: 2.5, min: 0.5, max: 10, step: 0.1 },
      { name: "offset_bars", type: "number", default: 1, min: 1, max: 20 },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "natr",
    name: "NATR",
    nameKo: "NATR (정규화 ATR)",
    category: "volatility",
    description: "정규화 ATR",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "bollinger",
    name: "Bollinger Bands",
    nameKo: "볼린저 밴드",
    category: "volatility",
    description: "볼린저 밴드 (상단, 중단, 하단, %B, 밴드폭)",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 100 },
      { name: "std", type: "number", default: 2, min: 0.5, max: 5, step: 0.5 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [
      { id: "upper", name: "상단 밴드 (가격)" },
      { id: "middle", name: "중심선 (이동평균)" },
      { id: "lower", name: "하단 밴드 (가격)" },
      { id: "percent_b", name: "%B (밴드 내 위치 0~1)" },
      { id: "bandwidth", name: "밴드폭 (%)" },
    ],
    defaultOutput: "middle",
  },
  {
    id: "keltner",
    name: "Keltner Channels",
    nameKo: "켈트너 채널",
    category: "volatility",
    description: "켈트너 채널 (상단, 중단, 하단)",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 100 },
      { name: "multiplier", type: "number", default: 2, min: 0.5, max: 5, step: 0.5 },
    ],
    outputs: [
      { id: "upper", name: "상단" },
      { id: "middle", name: "중단" },
      { id: "lower", name: "하단" },
    ],
    defaultOutput: "middle",
  },
  {
    id: "donchian",
    name: "Donchian Channel",
    nameKo: "돈치안 채널",
    category: "volatility",
    description: "돈치안 채널 (상단, 하단)",
    params: [{ name: "period", type: "number", default: 20, min: 1, max: 100 }],
    outputs: [
      { id: "upper", name: "상단" },
      { id: "lower", name: "하단" },
    ],
    defaultOutput: "upper",
  },
  {
    id: "std",
    name: "Standard Deviation",
    nameKo: "표준편차",
    category: "volatility",
    description: "표준편차 — 기간 내 가격 분산의 제곱근 (가격 단위)",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 100 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "variance",
    name: "Variance",
    nameKo: "분산",
    category: "volatility",
    description: "분산 — 기간 내 가격 편차 제곱의 평균 (가격² 단위)",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 100 },
      INDICATOR_SOURCE_PARAM,
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "accbands",
    name: "Acceleration Bands",
    nameKo: "가속 밴드",
    category: "volatility",
    description: "가속 밴드 (상단, 중단, 하단)",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 100 },
      { name: "width", type: "number", default: 4, min: 1, max: 10 },
    ],
    outputs: [
      { id: "upper", name: "상단" },
      { id: "middle", name: "중단" },
      { id: "lower", name: "하단" },
    ],
    defaultOutput: "middle",
  },
  {
    id: "beta",
    name: "Beta",
    nameKo: "베타",
    category: "volatility",
    description: "LS 벤치마크와 공통 timestamp의 봉 수익률로 계산한 베타",
    params: [{ name: "period", type: "number", default: 252, min: 2, max: 500 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "alpha",
    name: "Alpha",
    nameKo: "알파",
    category: "volatility",
    description: "rf=0 기준, 연율화하지 않은 벤치마크 대비 봉당 알파 (%)",
    params: [{ name: "period", type: "number", default: 252, min: 2, max: 500 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },

  // ============================================================
  // Misc Indicators (10)
  // ============================================================
  {
    id: "maximum",
    name: "Maximum",
    nameKo: "최고값",
    category: "misc",
    description: "기간 내 최고값. source로 종가(close)/고가(high) 기준을 고릅니다",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 500 },
      {
        name: "source",
        type: "string",
        default: "close",
        description: "기준 가격: close(종가) 또는 high(고가)",
        options: [
          { value: "close", label: "close (종가)" },
          { value: "high", label: "high (고가)" },
        ],
      },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "minimum",
    name: "Minimum",
    nameKo: "최저값",
    category: "misc",
    description: "기간 내 최저값. source로 종가(close)/저가(low) 기준을 고릅니다",
    params: [
      { name: "period", type: "number", default: 20, min: 1, max: 500 },
      {
        name: "source",
        type: "string",
        default: "close",
        description: "기준 가격: close(종가) 또는 low(저가)",
        options: [
          { value: "close", label: "close (종가)" },
          { value: "low", label: "low (저가)" },
        ],
      },
    ],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "highest_high",
    name: "Highest High",
    nameKo: "최근 최고가",
    category: "misc",
    description: "최근 N개 완료 봉의 고가(high) 기준 최고값",
    params: [
      { name: "lookback_bars", type: "number", default: 20, min: 1, max: 500 },
      { name: "offset_bars", type: "number", default: 1, min: 1, max: 50 },
    ],
    outputs: [{ id: "value", name: "최고가 기준값" }],
    defaultOutput: "value",
  },
  {
    id: "lowest_low",
    name: "Lowest Low",
    nameKo: "최근 최저가",
    category: "misc",
    description: "최근 N개 완료 봉의 저가(low) 기준 최저값",
    params: [
      { name: "lookback_bars", type: "number", default: 20, min: 1, max: 500 },
      { name: "offset_bars", type: "number", default: 1, min: 1, max: 50 },
    ],
    outputs: [{ id: "value", name: "최저가 기준값" }],
    defaultOutput: "value",
  },
  {
    id: "high_pullback_level",
    name: "High Pullback Level",
    nameKo: "최근 고점 하락 트리거",
    category: "misc",
    description: "최근 최고가에서 지정 비율만큼 하락한 가격선",
    params: [
      { name: "lookback_bars", type: "number", default: 20, min: 1, max: 500 },
      { name: "offset_bars", type: "number", default: 1, min: 1, max: 50 },
      { name: "pullback_pct", type: "number", default: 10, min: 0.01, max: 99.99, step: 0.1 },
    ],
    outputs: [{ id: "value", name: "하락 트리거" }],
    defaultOutput: "value",
  },
  {
    id: "low_rebound_level",
    name: "Low Rebound Level",
    nameKo: "최근 저점 상승 트리거",
    category: "misc",
    description: "최근 최저가에서 지정 비율만큼 상승한 가격선",
    params: [
      { name: "lookback_bars", type: "number", default: 20, min: 1, max: 500 },
      { name: "offset_bars", type: "number", default: 1, min: 1, max: 50 },
      { name: "rebound_pct", type: "number", default: 5, min: 0.01, max: 99.99, step: 0.1 },
    ],
    outputs: [{ id: "value", name: "상승 트리거" }],
    defaultOutput: "value",
  },
  {
    id: "high_breakout_level",
    name: "High Breakout Level",
    nameKo: "고가 돌파 진입선",
    category: "misc",
    description:
      "직전 N봉 최고가(현재봉 제외)에서 지정 비율만큼 상승한 가격선. 식: 직전 N봉 최고가 × (1 + breakout_pct/100). 종가가 이 선을 넘으면 고가 돌파 매수 신호. (최근 고점 하락 트리거의 상승 미러)",
    params: [
      {
        name: "lookback_bars",
        type: "number",
        default: 20,
        min: 1,
        max: 500,
        description: "최고가를 찾을 직전 봉 개수(N). 예: 20이면 최근 20봉 중 가장 높은 고가가 기준.",
      },
      {
        name: "offset_bars",
        type: "number",
        default: 1,
        min: 1,
        max: 50,
        description: "기준에서 제외할 최근 봉 수. 1이면 형성 중인 현재봉을 빼고 '직전' N봉만 본다(자기 자신 돌파 방지).",
      },
      {
        name: "breakout_pct",
        type: "number",
        default: 1,
        min: 0.01,
        max: 99.99,
        step: 0.1,
        description: "직전 최고가 대비 몇 % 위에서 진입할지. 1이면 직전 고가보다 1% 더 오른 지점이 진입선.",
      },
    ],
    outputs: [{ id: "value", name: "돌파 진입선" }],
    defaultOutput: "value",
  },
  {
    id: "recent_extrema_band",
    name: "Recent Extrema Band",
    nameKo: "최근 고저점 기준 밴드",
    category: "misc",
    description: "최근 고점/저점을 기준으로 절대값 또는 비례값 트리거를 함께 계산",
    params: [
      { name: "lookback_bars", type: "number", default: 20, min: 1, max: 500 },
      { name: "offset_bars", type: "number", default: 1, min: 1, max: 50 },
      { name: "anchor_side", type: "string", default: "high", description: "high 또는 low" },
      { name: "anchor_percent", type: "number", default: 10, min: 0.01, max: 99.99, step: 0.1 },
      { name: "other_side_mode", type: "string", default: "ratio", description: "ratio 또는 absolute" },
      { name: "other_side_percent", type: "number", default: 5, min: 0.01, max: 99.99, step: 0.1 },
      { name: "other_side_ratio", type: "number", default: 0.5, min: 0.01, max: 10, step: 0.05 },
    ],
    outputs: [
      { id: "high_ref", name: "최근 최고가" },
      { id: "low_ref", name: "최근 최저가" },
      { id: "high_trigger", name: "고점 하락 트리거" },
      { id: "low_trigger", name: "저점 상승 트리거" },
    ],
    defaultOutput: "high_trigger",
  },
  {
    id: "opening_range",
    name: "Opening Range",
    nameKo: "시초 범위",
    category: "misc",
    description: "분봉(장중) 전용 — 각 세션 첫 N봉으로 시초 범위 상단·하단·중앙값과 범위 비율을 계산합니다. 일봉에서는 당일 고저와 같습니다",
    params: [{ name: "opening_bars", type: "number", default: 1, min: 1, max: 20 }],
    outputs: [
      { id: "high", name: "시초 상단" },
      { id: "low", name: "시초 하단" },
      { id: "mid", name: "시초 중간값" },
      { id: "range_pct", name: "시초 범위 비율" },
    ],
    defaultOutput: "high",
  },
  {
    id: "time_window_guard",
    name: "Time Window Guard",
    nameKo: "시간 규칙",
    category: "misc",
    description: "분봉(장중) 전용 — HHMM 신규 진입 창·강제 청산 시각·오버나잇 허용 여부를 계산합니다. 일봉에서는 상수로만 계산됩니다",
    params: [
      { name: "allow_entry_after_hhmm", type: "number", default: 915, min: 0, max: 2359 },
      { name: "allow_entry_before_hhmm", type: "number", default: 1430, min: 0, max: 2359 },
      { name: "force_exit_at_hhmm", type: "number", default: 1510, min: 0, max: 2359 },
      { name: "allow_overnight", type: "number", default: 0, min: 0, max: 1, step: 1 },
    ],
    outputs: [
      { id: "allow_entry", name: "신규 진입 허용" },
      { id: "force_exit", name: "강제 청산" },
      { id: "overnight_allowed", name: "오버나잇 허용" },
    ],
    defaultOutput: "allow_entry",
  },
  {
    id: "midpoint",
    name: "Mid Point",
    nameKo: "중간값",
    category: "misc",
    description: "중간값 — 기간 내 최고가와 최저가의 평균 (가격 단위)",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "midprice",
    name: "Mid Price",
    nameKo: "중간가격",
    category: "misc",
    description: "중간가격 — 기간 내 (고가+저가)/2 평균 (가격 단위)",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "logr",
    name: "Log Return",
    nameKo: "로그 수익률",
    category: "misc",
    description: "로그 수익률 — ln(현재가/이전가) (소수, 0 중심)",
    params: [{ name: "period", type: "number", default: 1, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "ibs",
    name: "IBS",
    nameKo: "IBS (내부 바 강도)",
    category: "misc",
    description: "내부 바 강도",
    params: [],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "bop",
    name: "Balance of Power",
    nameKo: "힘의 균형",
    category: "misc",
    description: "힘의 균형 — (종가-시가)/(고가-저가) 매수·매도 힘 비율 (-1~+1)",
    params: [],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "regression",
    name: "Linear Regression",
    nameKo: "선형 회귀",
    category: "misc",
    description: "선형 회귀 — 기간 종가의 회귀선 값·기울기·절편 (가격 단위)",
    params: [{ name: "period", type: "number", default: 14, min: 1, max: 100 }],
    outputs: [
      { id: "value", name: "값" },
      { id: "slope", name: "기울기" },
      { id: "intercept", name: "절편" },
    ],
    defaultOutput: "value",
  },
  {
    id: "pivot",
    name: "Pivot Points",
    nameKo: "피봇 포인트",
    category: "misc",
    description: "피봇 포인트 — 좌우 N봉 기준 스윙 고점·저점 (가격 단위)",
    params: [
      { name: "left_bars", type: "number", default: 5, min: 1, max: 100 },
      { name: "right_bars", type: "number", default: 5, min: 1, max: 100 },
    ],
    outputs: [
      { id: "high", name: "고가" },
      { id: "low", name: "저가" },
    ],
    defaultOutput: "high",
  },
  {
    id: "augen",
    name: "Augen Price Spike",
    nameKo: "오겐 스파이크",
    category: "misc",
    description: "오겐 가격 스파이크",
    params: [{ name: "period", type: "number", default: 3, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "consecutive",
    name: "Consecutive Days",
    nameKo: "연속 상승/하락",
    category: "misc",
    description: "연속 상승 또는 하락 일수 계산",
    params: [{ name: "direction", type: "string", default: "up", description: "up 또는 down" }],
    outputs: [{ id: "value", name: "일수" }],
    defaultOutput: "value",
  },
  {
    id: "disparity",
    name: "Disparity Index",
    nameKo: "이격도",
    category: "misc",
    description: "현재가 / 이동평균 * 100 (100 = 평균과 동일)",
    params: [{ name: "period", type: "number", default: 20, min: 1, max: 200 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "volatility_ind",
    name: "Volatility",
    nameKo: "변동성",
    category: "volatility",
    description: "일간 수익률(%)의 모표준편차",
    params: [{ name: "period", type: "number", default: 10, min: 1, max: 100 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "change",
    name: "Daily Change",
    nameKo: "전일대비 등락률",
    category: "misc",
    description: "전일 대비 등락률 (%)",
    params: [],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
  {
    id: "returns",
    name: "Returns",
    nameKo: "수익률",
    category: "misc",
    description: "기간 수익률 (백분율)",
    params: [{ name: "period", type: "number", default: 60, min: 1, max: 500 }],
    outputs: [{ id: "value", name: "값" }],
    defaultOutput: "value",
  },
];

/**
 * Keep runtime support aligned with `indicator_map.rs`.
 * U36/WP1 implements the remaining 39 indicators and their approved outputs.
 * All current catalog entries are executable.
 */
export const RUNTIME_UNSUPPORTED_INDICATOR_IDS = new Set<string>();

export const INDICATORS: IndicatorDefinition[] = INDICATOR_CATALOG.map((definition) => ({
  ...definition,
  implemented: !RUNTIME_UNSUPPORTED_INDICATOR_IDS.has(definition.id),
}));

// ============================================================
// Candlestick Patterns (63)
// ============================================================

export const CANDLESTICK_PATTERNS: IndicatorDefinition[] = [
  // Single candle patterns (15)
  { id: "doji", name: "Doji", nameKo: "도지", category: "candlestick", description: "우유부단 (시가=종가)", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "dragonfly_doji", name: "Dragonfly Doji", nameKo: "잠자리 도지", category: "candlestick", description: "긴 아래꼬리, 상승 반전", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "gravestone_doji", name: "Gravestone Doji", nameKo: "비석 도지", category: "candlestick", description: "긴 위꼬리, 하락 반전", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "long_legged_doji", name: "Long Legged Doji", nameKo: "긴다리 도지", category: "candlestick", description: "극심한 우유부단", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "hammer", name: "Hammer", nameKo: "망치형", category: "candlestick", description: "상승 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "hanging_man", name: "Hanging Man", nameKo: "교수형", category: "candlestick", description: "하락 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "inverted_hammer", name: "Inverted Hammer", nameKo: "역망치형", category: "candlestick", description: "상승 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "shooting_star", name: "Shooting Star", nameKo: "유성형", category: "candlestick", description: "하락 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "marubozu", name: "Marubozu", nameKo: "장대봉", category: "candlestick", description: "강한 추세", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "closing_marubozu", name: "Closing Marubozu", nameKo: "종가 장대봉", category: "candlestick", description: "종가 방향에 꼬리 없이 강하게 마감하는 추세 봉", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "spinning_top", name: "Spinning Top", nameKo: "팽이형", category: "candlestick", description: "몸통이 작고 위아래 꼬리가 긴 추세 전환 경고", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "belt_hold", name: "Belt Hold", nameKo: "띠 잡기", category: "candlestick", description: "장대봉으로 방향 전환을 시도하는 띠 잡기 패턴", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "high_wave", name: "High Wave Candle", nameKo: "큰 파도", category: "candlestick", description: "위아래 변동성이 크지만 방향이 정해지지 않은 중립 패턴", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "rickshaw_man", name: "Rickshaw Man", nameKo: "인력거꾼", category: "candlestick", description: "양쪽 꼬리가 길고 몸통이 거의 없는 극단적 중립 패턴", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },

  // Double candle patterns (20)
  { id: "engulfing", name: "Engulfing", nameKo: "장악형", category: "candlestick", description: "강한 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "harami", name: "Harami", nameKo: "잉태형", category: "candlestick", description: "직전 큰 캔들 안에 작은 캔들이 들어온 추세 반전 경고", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "harami_cross", name: "Harami Cross", nameKo: "잉태 십자형", category: "candlestick", description: "직전 캔들 안에 십자 캔들이 들어온 강한 반전 경고", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "piercing", name: "Piercing", nameKo: "관통형", category: "candlestick", description: "관통형 (상승 반전)", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "dark_cloud_cover", name: "Dark Cloud Cover", nameKo: "먹구름형", category: "candlestick", description: "먹구름형 (하락 반전)", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "counterattack", name: "Counterattack", nameKo: "반격형", category: "candlestick", description: "갭 후 반대 방향으로 전일 종가를 되돌리는 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "on_neck", name: "On Neck", nameKo: "목 위", category: "candlestick", description: "하락 갭 후 전일 저가 부근에서 마감하는 약세 지속", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "in_neck", name: "In Neck", nameKo: "목 안", category: "candlestick", description: "하락 갭 후 전일 종가 안쪽으로 들어오는 약세 지속", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "thrusting", name: "Thrusting", nameKo: "밀어붙이기", category: "candlestick", description: "하락 갭 후 전일 종가 안으로 밀어 올렸지만 약세 지속", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "separating_lines", name: "Separating Lines", nameKo: "분리선", category: "candlestick", description: "전일과 같은 시가에서 반대 방향으로 진행하는 추세 지속", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "kicking", name: "Kicking", nameKo: "킥킹", category: "candlestick", description: "강한 갭", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "matching_low", name: "Matching Low", nameKo: "일치 저가", category: "candlestick", description: "두 음봉의 종가가 같은 수준에서 지지되는 상승 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "gap_side_by_side_white", name: "Gap Side By Side White", nameKo: "갭 나란히", category: "candlestick", description: "갭 상승 후 비슷한 크기의 양봉이 나란히 선 추세 지속", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "homing_pigeon", name: "Homing Pigeon", nameKo: "귀소비둘기", category: "candlestick", description: "하락 중 두 번째 음봉이 첫 음봉 안에 머무는 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "dojistar", name: "Doji Star", nameKo: "도지별", category: "candlestick", description: "갭 후 도지가 나타나 추세 전환을 암시하는 패턴", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },

  // Triple+ candle patterns (28)
  { id: "morning_star", name: "Morning Star", nameKo: "샛별형", category: "candlestick", description: "강한 상승 반전", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "morning_doji_star", name: "Morning Doji Star", nameKo: "샛별 도지", category: "candlestick", description: "하락 후 도지별이 나타난 강한 상승 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "evening_star", name: "Evening Star", nameKo: "저녁별형", category: "candlestick", description: "강한 하락 반전", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "evening_doji_star", name: "Evening Doji Star", nameKo: "저녁별 도지", category: "candlestick", description: "상승 후 도지별이 나타난 강한 하락 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "three_white_soldiers", name: "Three White Soldiers", nameKo: "적삼병", category: "candlestick", description: "강한 상승 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "three_black_crows", name: "Three Black Crows", nameKo: "흑삼병", category: "candlestick", description: "강한 하락 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "three_inside", name: "Three Inside", nameKo: "삼내형", category: "candlestick", description: "잉태형 이후 되돌림 방향으로 진행하는 반전 패턴", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "three_outside", name: "Three Outside", nameKo: "삼외형", category: "candlestick", description: "장악형 이후 되돌림 방향으로 진행하는 반전 패턴", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "abandoned_baby", name: "Abandoned Baby", nameKo: "버려진 아기", category: "candlestick", description: "갭과 도지를 동반한 강력한 반전 패턴", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "three_stars_in_south", name: "Three Stars In South", nameKo: "남쪽 삼성", category: "candlestick", description: "하락 중 세 개의 음봉 뒤 반등이 나오는 상승 반전", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "advance_block", name: "Advance Block", nameKo: "진행 차단", category: "candlestick", description: "상승 중 양봉의 추진력이 약해지는 하락 반전 경고", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "stalled_pattern", name: "Stalled Pattern", nameKo: "정체", category: "candlestick", description: "상승 말미에 몸통이 작아지며 멈춰 서는 반전 경고", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "tasuki_gap", name: "Tasuki Gap", nameKo: "타스키 갭", category: "candlestick", description: "갭 후 반대 캔들이 갭 일부를 메우는 추세 지속", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "upside_gap_two_crows", name: "Upside Gap Two Crows", nameKo: "갭업 두 까마귀", category: "candlestick", description: "상승 갭 후 두 음봉이 이어지는 하락 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "three_line_strike", name: "Three Line Strike", nameKo: "삼선 타격", category: "candlestick", description: "세 개의 추세 봉을 한 봉이 되돌리는 추세 지속", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "unique_three_river", name: "Unique Three River", nameKo: "독특한 삼강", category: "candlestick", description: "장대 음봉과 작은 양봉이 만드는 바닥 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "breakaway", name: "Breakaway", nameKo: "이탈형", category: "candlestick", description: "이탈형 (5일)", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "mat_hold", name: "Mat Hold", nameKo: "매트 홀드", category: "candlestick", description: "매트 홀드 (5일)", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "rising_three_methods", name: "Rising Three Methods", nameKo: "상승 삼법", category: "candlestick", description: "상승 삼법 (5일)", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "falling_three_methods", name: "Falling Three Methods", nameKo: "하락 삼법", category: "candlestick", description: "하락 삼법 (5일)", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "ladder_bottom", name: "Ladder Bottom", nameKo: "사다리 바닥", category: "candlestick", description: "사다리 바닥 (5일)", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "concealing_baby_swallow", name: "Concealing Baby Swallow", nameKo: "숨긴 아기 제비", category: "candlestick", description: "하락 중 마지막 음봉이 이전 음봉을 감싸는 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "stick_sandwich", name: "Stick Sandwich", nameKo: "스틱 샌드위치", category: "candlestick", description: "두 음봉 사이에 양봉이 끼어 지지선을 확인하는 상승 반전 신호", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "tristar", name: "TriStar", nameKo: "삼성", category: "candlestick", description: "삼성 패턴", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "identical_three_crows", name: "Identical Three Crows", nameKo: "동일 흑삼병", category: "candlestick", description: "전일 종가 부근에서 연속 하락 출발하는 강한 하락 반전", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "two_crows", name: "Two Crows", nameKo: "두 까마귀", category: "candlestick", description: "강한 양봉 뒤 두 음봉이 연이어 나오는 하락 반전", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "up_down_gap_three_methods", name: "Up/Down Gap Three Methods", nameKo: "갭 삼법", category: "candlestick", description: "갭 이후 되돌림 뒤 추세 방향을 재개하는 지속 패턴", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "kicking_by_length", name: "Kicking By Length", nameKo: "길이 기준 키킹", category: "candlestick", description: "길이 기준 킥킹 패턴", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  // U38: LEAN aliases and project Equal rules
  { id: "deliberation", name: "Deliberation", nameKo: "숙고", category: "candlestick", description: "상승 후 작은 캔들 - 반전 경고", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "upside_tasuki_gap", name: "Upside Tasuki Gap", nameKo: "상승 타스키 갭", category: "candlestick", description: "상승 갭 후 부분 채움 - 상승 지속", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "downside_tasuki_gap", name: "Downside Tasuki Gap", nameKo: "하락 타스키 갭", category: "candlestick", description: "하락 갭 후 부분 채움 - 하락 지속", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "side_by_side_white_lines", name: "Side By Side White Lines", nameKo: "나란한 양봉", category: "candlestick", description: "나란한 양봉 - 추세 지속", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "meeting_lines", name: "Meeting Lines", nameKo: "만남선", category: "candlestick", description: "동일 종가, 반대 방향 - 반전", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "opening_marubozu", name: "Opening Marubozu", nameKo: "시가 장대봉", category: "candlestick", description: "시가 방향에 꼬리 없음 - 강한 시작", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "matching_high", name: "Matching High", nameKo: "일치 고가", category: "candlestick", description: "두 양봉의 종가가 Equal 범위 내 일치 - 하락 반전", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "tweezer_top", name: "Tweezer Top", nameKo: "족집게 천장", category: "candlestick", description: "동일 고가 두 캔들 - 하락 반전", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
  { id: "tweezer_bottom", name: "Tweezer Bottom", nameKo: "족집게 바닥", category: "candlestick", description: "동일 저가 두 캔들 - 상승 반전", params: [], outputs: [{ id: "value", name: "신호" }], defaultOutput: "value" },
];

// ============================================================
// Combined All Indicators
// ============================================================

// The runtime indicator surface is narrower than the full builder catalog.
// Keep the full catalog for authoring/import UX, and let validation/runtime
// decide what is executable today.
export const ALL_INDICATORS: IndicatorDefinition[] = [
  ...INDICATORS,
  ...CANDLESTICK_PATTERNS,
];;

// ============================================================
// Helper Functions
// ============================================================

export function getIndicatorById(id: string): IndicatorDefinition | undefined {
  return ALL_INDICATORS.find((i) => i.id === id);
}

export function getIndicatorsByCategory(category: IndicatorCategory): IndicatorDefinition[] {
  return ALL_INDICATORS.filter((i) => i.category === category);
}

export function searchIndicators(query: string): IndicatorDefinition[] {
  const normalized = query.trim().toLowerCase();
  if (!normalized) return ALL_INDICATORS;
  const tokens = normalized.split(/\s+/).filter(Boolean);
  return ALL_INDICATORS.filter((i) => {
    const haystack = `${i.id} ${i.name} ${i.nameKo}`.toLowerCase();
    return haystack.includes(normalized) || tokens.every((token) => haystack.includes(token));
  });
}

// Price fields for condition operands
export const PRICE_FIELDS = [
  { id: "close", name: "종가" },
  { id: "open", name: "시가" },
  { id: "high", name: "고가" },
  { id: "low", name: "저가" },
] as const;

export const SERIES_TARGET_OPTIONS = [
  { value: "self", label: "현재 종목", kind: "symbol" },
  { value: "kospi", label: "KOSPI", kind: "index" },
  { value: "kosdaq", label: "KOSDAQ", kind: "index" },
  { value: "kospi200", label: "KOSPI200", kind: "index" },
  { value: "spx", label: "S&P 500", kind: "index" },
  { value: "dji", label: "Dow Jones", kind: "index" },
  { value: "comp", label: "NASDAQ Composite", kind: "index" },
  { value: "ndx", label: "NASDAQ 100", kind: "index" },
] as const;

export const BENCHMARK_TARGET_OPTIONS = [
  { value: "auto", label: "자동 (종목 시장 기준)" },
  { value: "kospi", label: "KOSPI · KOSPI 종목" },
  { value: "kospi200", label: "KOSPI200 · KOSPI 종목" },
  { value: "kosdaq", label: "KOSDAQ · KOSDAQ 종목" },
  { value: "spx", label: "S&P 500 · 미국 종목" },
  { value: "comp", label: "NASDAQ Composite · 미국 종목" },
  { value: "dji", label: "Dow Jones · 미국 종목" },
] as const;

export const SERIES_TIMEFRAME_OPTIONS = [
  { value: "context", label: "실행 봉 기준" },
  ...STRATEGY_TIMEFRAME_OPTIONS,
] as const;

export const CANDLE_REFERENCE_OPTIONS = [
  {
    value: "forming",
    label: "현재 그려지고 있는 봉",
    description: "실시간 평가 중인 미완성 봉입니다. 빠르지만 봉 마감 전까지 값이 바뀝니다.",
  },
  {
    value: "last_closed",
    label: "가장 최근 완성된 봉",
    description: "마감이 끝난 마지막 봉입니다. 신호 재현성과 백테스트 기준으로 가장 안정적입니다.",
  },
  {
    value: "closed_offset",
    label: "완성 봉 기준 x봉 전",
    description: "가장 최근 완성된 봉에서 x개 전 봉입니다. 예: 1이면 직전 완성봉보다 한 봉 더 과거입니다.",
  },
] as const;

export const SERIES_FIELD_OPTIONS = [
  { id: "close", name: "종가" },
  { id: "open", name: "시가" },
  { id: "high", name: "고가" },
  { id: "low", name: "저가" },
  { id: "volume", name: "거래량" },
  { id: "change", name: "변화량" },
] as const;

export function seriesTargetLabel(value?: string): string {
  return SERIES_TARGET_OPTIONS.find((option) => option.value === value)?.label ?? "현재 종목";
}

export function seriesTimeframeLabel(value?: string): string {
  if (!value || value === "context") {
    return "실행 봉";
  }
  return (
    SERIES_TIMEFRAME_OPTIONS.find((option) => option.value === value)?.label ?? value
  );
}

export function candleReferenceLabel(value?: string, offsetBars?: number | string): string {
  if (value === "forming") {
    return "현재 그려지고 있는 봉";
  }
  if (value === "closed_offset") {
    return `완성 봉 기준 ${typeof offsetBars === "string" ? offsetBars : Math.max(1, offsetBars ?? 1)}봉 전`;
  }
  return "가장 최근 완성된 봉";
}

/** `$name` / `$params.name` 매개변수 참조 정본 정규식. */
export const PARAM_REF = /^\$(?:params\.)?[A-Za-z_][A-Za-z0-9_]*$/;

/** 조건 피연산자 가격 필드 한국어 라벨(표시 전용). */
export const PRICE_FIELD_LABELS: Record<string, string> = {
  close: "종가",
  open: "시가",
  high: "고가",
  low: "저가",
  price: "현재가",
  volume: "거래량",
};

/** 캔들스틱 패턴 ID 빠른 조회용 단일 Set. */
export const CANDLESTICK_IDS: ReadonlySet<string> = new Set(
  CANDLESTICK_PATTERNS.map((pattern) => pattern.id),
);
export const CANDLESTICK_ID_SET = CANDLESTICK_IDS;
