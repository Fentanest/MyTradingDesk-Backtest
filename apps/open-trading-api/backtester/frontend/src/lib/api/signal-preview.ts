import { apiPost } from "./client";

export type PreviewMarket = "kr" | "us";
export type SignalAction = "BUY" | "SELL" | "SCALE_IN" | "SCALE_OUT";

export interface SignalPreviewRequest {
  strategy_yaml: string;
  market: PreviewMarket;
  symbol: string;
  timeframe: string;
  start_date: string;
  end_date: string;
  max_bars?: number;
  session?: string;
  venue?: string;
}

export interface PreviewCandle {
  ts: number;
  date: string;
  label: string;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
}
export interface PreviewIndicator {
  alias: string;
  indicator_id: string;
  pane: "price" | "separate";
  series: { ts: number; value: number | null }[];
}
export interface PreviewSignal {
  ts: number;
  action: SignalAction;
  reason: string;
  price: number;
  filled: boolean;
}
export interface SignalPreviewResponse {
  status: "success";
  candles: PreviewCandle[];
  indicators: PreviewIndicator[];
  signals: PreviewSignal[];
  meta: {
    market: PreviewMarket;
    symbol: string;
    timeframe: string;
    timezone: string;
    bar_count: number;
    truncated: boolean;
    warnings: string[];
  };
}

export async function previewStrategySignals(
  request: SignalPreviewRequest,
  signal?: AbortSignal,
): Promise<SignalPreviewResponse> {
  return apiPost<SignalPreviewResponse>("/api/strategy/signal-preview", request, { signal });
}

/** 결측(null/비유한) 값은 `-` 로 표기한다(UC-5: 보간·0 대체 금지). */
export function formatPreviewValue(value: number | null | undefined, digits = 2): string {
  if (value === null || value === undefined || !Number.isFinite(value)) return "-";
  return value.toLocaleString("en-US", { maximumFractionDigits: digits });
}

const INTRADAY = /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/;

/**
 * 차트 시간축 값. 일봉 이상은 `YYYY-MM-DD`, 분봉은 시장 현지 벽시계(KST/ET)를 UTC 로
 * 읽은 초 단위 값이다(차트가 현지 시각으로 보이게 한다). 무거래 봉은 만들지 않는다.
 */
export function chartTime(candle: Pick<PreviewCandle, "date" | "label">): string | number {
  if (!INTRADAY.test(candle.label)) return candle.date;
  const [d, t] = candle.label.split(" ");
  const [y, mo, da] = d.split("-").map(Number);
  const [h, mi] = t.split(":").map(Number);
  return Date.UTC(y, mo - 1, da, h, mi) / 1000;
}

export function timezoneLabel(timezone: string, market: PreviewMarket): string {
  if (timezone === "America/New_York" || market === "us") return "미국 동부시간(ET)";
  return "한국시간(KST)";
}

export interface ChartIndicatorLine {
  alias: string;
  pane: "price" | "separate";
  points: { time: string | number; value: number }[]; // 결측은 제외(보간 없음)
  values: Map<number, number | null>; // ts → 값, 툴팁용
}

export interface ChartMarker {
  time: string | number;
  position: "aboveBar" | "belowBar";
  shape: "arrowUp" | "arrowDown";
  text: string;
  action: SignalAction;
  reason: string;
}

export interface ChartModel {
  candles: { time: string | number; open: number; high: number; low: number; close: number }[];
  volumes: { time: string | number; value: number }[];
  lines: ChartIndicatorLine[];
  markers: ChartMarker[];
}

const MARKER_TEXT: Record<SignalAction, string> = {
  BUY: "매수",
  SELL: "매도",
  SCALE_IN: "추가매수",
  SCALE_OUT: "부분매도",
};

export function buildChartModel(data: SignalPreviewResponse): ChartModel {
  const timeByTs = new Map<number, string | number>();
  for (const candle of data.candles) timeByTs.set(candle.ts, chartTime(candle));
  const lines: ChartIndicatorLine[] = data.indicators.map((indicator) => {
    const points: ChartIndicatorLine["points"] = [];
    const values = new Map<number, number | null>();
    for (const point of indicator.series) {
      const time = timeByTs.get(point.ts);
      if (time === undefined) continue; // 표시 봉에 없는 시각은 만들지 않는다
      const value = point.value !== null && Number.isFinite(point.value) ? point.value : null;
      values.set(point.ts, value);
      if (value !== null) points.push({ time, value });
    }
    return { alias: indicator.alias, pane: indicator.pane, points, values };
  });
  const markers: ChartMarker[] = [];
  for (const signal of data.signals) {
    const time = timeByTs.get(signal.ts);
    if (time === undefined) continue;
    const buy = signal.action === "BUY" || signal.action === "SCALE_IN";
    markers.push({
      time,
      position: buy ? "belowBar" : "aboveBar",
      shape: buy ? "arrowUp" : "arrowDown",
      text: MARKER_TEXT[signal.action] ?? signal.action,
      action: signal.action,
      reason: signal.reason,
    });
  }
  return {
    candles: data.candles.map((c) => ({ time: chartTime(c), open: c.open, high: c.high, low: c.low, close: c.close })),
    volumes: data.candles.map((c) => ({ time: chartTime(c), value: c.volume })),
    lines,
    markers,
  };
}
