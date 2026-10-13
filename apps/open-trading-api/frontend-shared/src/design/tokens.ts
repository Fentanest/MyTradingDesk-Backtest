/**
 * 디자인 토큰의 JS 미러.
 *
 * `tokens.css` 가 원본이지만 **lightweight-charts 는 CSS 변수를 못 읽는다** —
 * 캔버스에 직접 그리기 때문이다. 그래서 차트·캔버스 계열은 이 파일의 값을
 * 옵션으로 주입해야 하고, 테마를 바꾸면 `applyOptions()` 로 다시 먹여야 한다.
 *
 * 지금 코드베이스에 하드코딩된 차트 색(`#94a3b8`, `rgba(148,163,184,.12)`,
 * `#1e222d`, `#2a2e39` …)이 흩어져 있는 이유가 이 경로가 없어서다.
 *
 * ⚠️ `tokens.css` 와 값이 갈리면 차트만 다른 테마로 보인다. 한쪽을 고치면
 *    반드시 양쪽을 맞출 것.
 */

export type ThemeName = "light" | "dark";

export const DESIGN_TOKENS = {
  light: {
    canvas: "#f6f5f4",
    surface: "#ffffff",
    surfaceSunken: "#efedeb",
    hairline: "#e6e6e6",
    ink: "#191918",
    inkMuted: "#615d59",
    inkFaint: "#a39e98",
    primary: "#245bee",
    up: "#ef4444",
    down: "#3b82f6",
    flat: "#6b7280",
  },
  dark: {
    canvas: "#16171a",
    surface: "#1e2024",
    surfaceSunken: "#121316",
    hairline: "#2c2f35",
    ink: "#f2f2f0",
    inkMuted: "#9b9894",
    inkFaint: "#6d6a66",
    primary: "#5b86ff",
    up: "#ff6b6b",
    down: "#63a4ff",
    flat: "#8b8f96",
  },
} as const;

/** 브라우저 메타데이터처럼 CSS 변수를 쓸 수 없는 표면색. */
export const VIEWPORT_THEME_COLORS = {
  light: DESIGN_TOKENS.light.canvas,
  dark: DESIGN_TOKENS.dark.canvas,
} as const;

/** TradingView 계열 차트 크롬. 데스크·지수 차트가 같은 램프를 공유한다. */
export const TRADING_VIEW_THEMES = {
  light: {
    bg: "#ffffff",
    panel: "#f8f9fd",
    grid: "#e0e3eb",
    border: "#e0e3eb",
    text: "#131722",
    strongText: "#0f172a",
    muted: "#787b86",
    chipBg: "#f0f3fa",
    blue: "#2962ff",
    crosshair: "#758696",
  },
  dark: {
    bg: "#131722",
    panel: "#0f1116",
    grid: "rgba(42,46,57,0.72)",
    border: "#2a2e39",
    text: "#d1d4dc",
    strongText: "#f8fafc",
    muted: "#868993",
    chipBg: "#1e222d",
    blue: "#2962ff",
    crosshair: "#758696",
  },
} as const;

/**
 * 시장별 방향 관행 ★
 *
 * 국장 상승=빨강/하락=파랑, **미장 상승=초록/하락=빨강**. CSS 계층은
 * `tokens.css` 의 `[data-market="us"]` 스코프 오버라이드가 처리하지만,
 * 차트는 캔버스에 직접 그려 CSS 변수를 못 읽으므로 여기서 값을 준다.
 *
 * 값은 라이트/다크로 나눠 배경별 대비를 확보했다(미장 라이트 up 4.05:1 /
 * down 4.82:1, 다크 up 7.08:1 / down 5.36:1).
 */
export type MarketId = "kr" | "us";

export const MARKET_DIRECTION = {
  kr: {
    light: { up: "#ef4444", down: "#3b82f6" },
    dark: { up: "#ff6b6b", down: "#63a4ff" },
  },
  us: {
    light: { up: "#0f8f6f", down: "#d92b3a" },
    dark: { up: "#26c281", down: "#ff5a65" },
  },
} as const;

export function directionColors(theme: ThemeName, market: MarketId = "kr") {
  return MARKET_DIRECTION[market][theme];
}

/** hex + alpha → rgba(). 그리드/크로스헤어처럼 반투명이 필요한 곳에 쓴다. */
export function withAlpha(hex: string, alpha: number): string {
  const v = hex.replace("#", "");
  const n = parseInt(
    v.length === 3 ? v.split("").map((c) => c + c).join("") : v,
    16,
  );
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}

/** lightweight-charts `createChart` / `applyOptions` 에 그대로 넣는 레이아웃 옵션. */
export function chartThemeOptions(theme: ThemeName) {
  const t = DESIGN_TOKENS[theme];
  return {
    layout: {
      // 캔버스를 투명하게 두면 차트가 카드 표면색을 그대로 물려받는다.
      // 웜 캔버스 위에서 차트만 쿨 그레이로 뜨는 사고를 막는 지점이다.
      background: { color: "transparent" },
      textColor: t.inkMuted,
      attributionLogo: false,
    },
    grid: {
      vertLines: { color: withAlpha(t.hairline, theme === "light" ? 1 : 0.7) },
      horzLines: { color: withAlpha(t.hairline, theme === "light" ? 1 : 0.7) },
    },
    rightPriceScale: { borderColor: t.hairline },
    timeScale: { borderColor: t.hairline },
    crosshair: {
      mode: 1,
      vertLine: { color: withAlpha(t.inkFaint, 0.6), style: 2, labelVisible: true },
      horzLine: { color: withAlpha(t.inkFaint, 0.6), style: 2, labelVisible: true },
    },
  };
}

/** 캔들 시리즈 색 — 시장 관행을 따른다(국장 빨강↑, 미장 초록↑). */
export function candleSeriesOptions(theme: ThemeName, market: MarketId = "kr") {
  const d = directionColors(theme, market);
  return {
    upColor: d.up,
    downColor: d.down,
    wickUpColor: d.up,
    wickDownColor: d.down,
    borderVisible: false,
  };
}

export function volumeSeriesOptions(theme: ThemeName) {
  return {
    color: withAlpha(DESIGN_TOKENS[theme].inkFaint, 0.45),
    priceFormat: { type: "volume" as const },
  };
}

/* ===========================================================================
 * 지표 시리즈 팔레트 (MA / WMA / 볼린저 / RSI / 시장 상대강도)
 *
 * ⚠️ 현행 `SharedOHLCDetailChart.tsx` 의 지표 색은 **다크 전용으로 튜닝**돼
 *    있다. 흰 카드 위 대비를 재보면:
 *      MA5  #facc15 → 1.53:1   (사실상 안 보임)
 *      MA20 #4ade80 → 1.74:1
 *      WMA30 #2dd4bf → 1.86:1
 *      MA60 #a78bfa → 2.72:1
 *      MA120 #f97316 → 2.80:1
 *    같은 색이 다크 표면에서는 5.8~10.7:1 로 멀쩡하다. 즉 라이트 캔버스로
 *    옮기는 순간 지표선이 증발한다.
 *
 * 그래서 다크는 **현행 값을 그대로 보존**하고(오늘과 똑같이 보이게), 라이트는
 * 색상(hue) 정체성을 유지한 채 명도만 낮춘 변형을 둔다. 라이트 값은 전부
 * 흰 카드 대비 4.6:1 이상이다(선 요소 권장 하한 3:1).
 *
 * 이 팔레트는 DESIGN.md 의 "스티커 팔레트"와 다르다. 스티커는 장식 전용이지만
 * 지표선은 **계열을 구분하는 기능색**이라 별도 램프가 필요하다.
 * ======================================================================== */
export const SERIES_PALETTE = {
  light: {
    ma5: "#b45309",
    ma20: "#15803d",
    ma60: "#6d28d9",
    ma120: "#c2410c",
    wma30: "#0f766e",
    bb: "rgba(2, 132, 199, 0.45)",
    rsi: "#5b21b6",
    rs: "#9f1239",
  },
  dark: {
    // 현행 SharedOHLCDetailChart COLORS 와 동일 — 다크는 오늘과 똑같이 보인다.
    ma5: "#facc15",
    ma20: "#4ade80",
    ma60: "#a78bfa",
    ma120: "#f97316",
    wma30: "#2dd4bf",
    bb: "rgba(56, 189, 248, 0.55)",
    rsi: "#8b5cf6",
    rs: "#fb7185",
  },
} as const;

export type SeriesKey = keyof (typeof SERIES_PALETTE)["light"];

export function seriesColor(theme: ThemeName, key: SeriesKey): string {
  return SERIES_PALETTE[theme][key];
}

/* ===========================================================================
 * 계열 구분 팔레트 (categorical)
 *
 * 투자자 12구분 꺾은선처럼 **방향이 아니라 계열을 구분**하는 색. 방향색
 * (up/down)이나 스티커 팔레트(장식 전용)와 섞으면 안 된다 — 여기 색이
 * 빨강/파랑을 피하는 이유도 순매수·순매도 색과 혼동을 막기 위해서다.
 *
 * 라이트는 흰 카드 대비 3:1 이상, 다크는 다크 표면에서 가라앉지 않게 올렸다.
 * ======================================================================== */
export const CATEGORICAL_PALETTE = {
  light: [
    "#1d4ed8", "#b45309", "#15803d", "#6d28d9", "#0f766e", "#a21caf",
    "#4d7c0f", "#c2410c", "#0369a1", "#7c2d12", "#3f6212", "#5b21b6",
  ],
  dark: [
    "#7aa2ff", "#f0b429", "#4ade80", "#c4a6ff", "#2dd4bf", "#f472d0",
    "#a3e635", "#fb923c", "#38bdf8", "#e8a87c", "#bef264", "#c084fc",
  ],
} as const;

export function categoricalColor(theme: ThemeName, index: number): string {
  const ramp = CATEGORICAL_PALETTE[theme];
  return ramp[index % ramp.length];
}

/** 워치봇 성과 차트 전용 계열색. 방향색은 MARKET_DIRECTION에서 가져온다. */
export const WATCH_BOT_ANALYTICS_COLORS = {
  strategy: "#38bdf8",
  benchmark: "#f59e0b",
  benchmarkAlt: "#14b8a6",
  benchmarkFallback: "#64748b",
  grid: "rgba(148, 163, 184, 0.18)",
  labels: "#94a3b8",
  symbols: [
    "#8b5cf6",
    "#06b6d4",
    "#f97316",
    "#10b981",
    "#ec4899",
    "#0f766e",
    "#eab308",
    "#a855f7",
  ],
} as const;
