/**
 * 지수 워크벤치의 단일 차트 수명주기와 시리즈 조립 경계.
 *
 * 결론: 절대값 모드는 primary+primary SMA=right, 첫 comparison=left,
 * 이후 comparison=각자 overlay scale로 고정한다. 값 크기 기반 축 재배정은
 * primary 전환 때 축 의미를 뒤집으므로 기각하며 comparison SMA는 범위 밖이다.
 */
"use client";

import { useEffect, useMemo, useRef } from "react";
import {
  CandlestickSeries,
  HistogramSeries,
  LineSeries,
  createChart,
  type IChartApi,
  type IPriceLine,
  type ISeriesApi,
  type MouseEventParams,
  type Time,
  type UTCTimestamp,
} from "lightweight-charts";
import {
  SERIES_PALETTE,
  TRADING_VIEW_THEMES,
  directionColors,
  withAlpha,
  type MarketId,
} from "@/generated/frontend-shared/design/tokens";
import { formatIndexTime } from "@/lib/boards/index-series";
import { assignPriceScales } from "./price-scale-assignment";

import { toLineData, toChartRows, type LineRow, type ChartRow, type OverlayPoint } from "./overlay-points";
export { buildOverlayPoints, type OverlayPoint } from "./overlay-points";

export interface OverlaySeries {
  key: string;
  label: string;
  color: string;
  points: OverlayPoint[];
}

export type IndicesChartType = "candles" | "line";
export type IndicesChartTool = "cursor" | "horizontal-line";
export type IndicesRangePreset =
  "1D" | "5D" | "1M" | "3M" | "6M" | "YTD" | "1Y" | "5Y" | "ALL";

export type IndicesIndicatorConfig = {
  ma20: boolean;
  ma50: boolean;
  ma100: boolean;
  ma200: boolean;
  volume: boolean;
};

interface IndicesWorkbenchChartProps {
  series: OverlaySeries[];
  primaryKey?: string;
  market?: MarketId;
  chartType: IndicesChartType;
  indicators: IndicesIndicatorConfig;
  tool: IndicesChartTool;
  rangePreset: IndicesRangePreset;
  // % change from the first point — single axis. For comparing indices whose absolute
  // levels differ too much for even a secondary axis to help.
  normalize: boolean;
  // Show date on the time axis (daily/weekly/… timeframes) vs intraday time only.
  showDate?: boolean;
  clearDrawingsToken?: number;
  resetViewToken?: number;
  renderHeight?: number;
  onToolChange?: (tool: IndicesChartTool) => void;
  onDrawingsChange?: (count: number) => void;
}

type PrimarySeries = ISeriesApi<"Candlestick"> | ISeriesApi<"Line">;

const TV_COLORS = {
  ...TRADING_VIEW_THEMES.dark,
  // 방향색은 활성 지수의 market prop으로 계산한다. 국장은 빨강↑/파랑↓,
  // 미국은 초록↑/빨강↓이며 자체 다크 배경이라 dark 램프를 쓴다.
  // MA 램프도 공용 팔레트에서 가져온다. 종전 ma200 빨강은
  // 상승색과 충돌했다 — 공용 램프에는 빨강/파랑이 없어 방향색과 겹치지 않는다.
  ma20: SERIES_PALETTE.dark.ma20,
  ma50: SERIES_PALETTE.dark.wma30,
  ma100: SERIES_PALETTE.dark.ma60,
  ma200: SERIES_PALETTE.dark.ma120,
};

const MA_DEFINITIONS: {
  key: keyof Omit<IndicesIndicatorConfig, "volume">;
  label: string;
  period: number;
  color: string;
}[] = [
  { key: "ma20", label: "SMA 20", period: 20, color: TV_COLORS.ma20 },
  { key: "ma50", label: "SMA 50", period: 50, color: TV_COLORS.ma50 },
  { key: "ma100", label: "SMA 100", period: 100, color: TV_COLORS.ma100 },
  { key: "ma200", label: "SMA 200", period: 200, color: TV_COLORS.ma200 },
];

function formatSeriesValue(value: number, normalize: boolean) {
  if (normalize) return `${value >= 0 ? "+" : ""}${value.toFixed(2)}%`;
  return value.toLocaleString(undefined, {
    maximumFractionDigits: Math.abs(value) >= 100 ? 2 : 4,
  });
}

function hasOhlc(point: OverlayPoint) {
  return (
    Number.isFinite(point.open) &&
    Number.isFinite(point.high) &&
    Number.isFinite(point.low) &&
    Number.isFinite(point.close ?? point.value)
  );
}

function movingAverage(rows: ChartRow[], period: number) {
  const result: LineRow[] = [];
  let sum = 0;
  rows.forEach((row, index) => {
    sum += row.close;
    if (index >= period) sum -= rows[index - period].close;
    if (index >= period - 1) {
      result.push({ time: row.time, value: sum / period });
    }
  });
  return result;
}

function rangeBarCount(preset: IndicesRangePreset, total: number) {
  if (preset === "ALL") return total;
  if (preset === "1D") return Math.min(total, 120);
  if (preset === "5D") return Math.min(total, 5 * 120);
  if (preset === "1M") return Math.min(total, 22);
  if (preset === "3M") return Math.min(total, 66);
  if (preset === "6M") return Math.min(total, 132);
  if (preset === "YTD") return Math.min(total, 180);
  if (preset === "1Y") return Math.min(total, 252);
  return Math.min(total, 252 * 5);
}

function latestValue(row: ChartRow | LineRow | undefined) {
  return row ? ("close" in row ? row.close : row.value) : null;
}

export function IndicesWorkbenchChart({
  series,
  primaryKey,
  market = "kr",
  chartType,
  indicators,
  tool,
  rangePreset,
  normalize,
  showDate = false,
  clearDrawingsToken = 0,
  resetViewToken = 0,
  renderHeight,
  onToolChange,
  onDrawingsChange,
}: IndicesWorkbenchChartProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const legendRef = useRef<HTMLDivElement | null>(null);
  const chartRef = useRef<IChartApi | null>(null);
  const primarySeriesRef = useRef<PrimarySeries | null>(null);
  const volumeSeriesRef = useRef<ISeriesApi<"Histogram"> | null>(null);
  const priceLinesRef = useRef<IPriceLine[]>([]);
  const drawingLevelsRef = useRef<number[]>([]);
  const lineSeriesMapRef = useRef<Map<string, ISeriesApi<"Line">>>(new Map());
  const metaRef = useRef<Map<string, { label: string; color: string }>>(
    new Map(),
  );
  const normalizeRef = useRef(normalize);
  const directionRef = useRef(directionColors("dark", market));
  const toolRef = useRef(tool);
  const latestRowCountRef = useRef(0);
  const lastFitKeyRef = useRef("");
  // 시리즈 "구조"(종류/옵션에 구워지는 값들)의 시그니처. 구조가 그대로면 5초
  // 데이터 갱신 때 시리즈를 파괴/재생성하지 않고 setData만 호출해 팬/줌·그린
  // 수평선을 유지한다. 구조가 바뀌면 기존과 동일하게 전체 재생성한다.
  const seriesStructureKeyRef = useRef("");
  const renderHeightRef = useRef(renderHeight);
  const onToolChangeRef = useRef(onToolChange);
  const onDrawingsChangeRef = useRef(onDrawingsChange);

  const primary = useMemo(
    () => series.find((item) => item.key === primaryKey) ?? series[0] ?? null,
    [primaryKey, series],
  );
  const priceScales = useMemo(
    () =>
      assignPriceScales(
        series.map((item) => item.key),
        primary?.key ?? null,
        normalize,
      ),
    [normalize, primary?.key, series],
  );
  const priceScaleDebug = useMemo(
    () => JSON.stringify(Object.fromEntries(priceScales)),
    [priceScales],
  );

  useEffect(() => {
    normalizeRef.current = normalize;
  }, [normalize]);

  useEffect(() => {
    directionRef.current = directionColors("dark", market);
  }, [market]);

  useEffect(() => {
    renderHeightRef.current = renderHeight;
  }, [renderHeight]);

  useEffect(() => {
    toolRef.current = tool;
  }, [tool]);

  useEffect(() => {
    onToolChangeRef.current = onToolChange;
    onDrawingsChangeRef.current = onDrawingsChange;
  }, [onToolChange, onDrawingsChange]);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const initialRect = el.getBoundingClientRect();
    const chart = createChart(el, {
      width: Math.max(1, Math.floor(initialRect.width || el.clientWidth || 1)),
      height: Math.max(
        1,
        Math.floor(
          initialRect.height ||
            el.clientHeight ||
            renderHeightRef.current ||
            540,
        ),
      ),
      layout: {
        background: { color: TV_COLORS.bg },
        fontFamily:
          "-apple-system, BlinkMacSystemFont, 'Trebuchet MS', Roboto, Ubuntu, sans-serif",
        textColor: TV_COLORS.text,
        attributionLogo: false,
      },
      grid: {
        vertLines: { color: TV_COLORS.grid },
        horzLines: { color: TV_COLORS.grid },
      },
      trackingMode: { exitMode: 1 },
      handleScroll: {
        mouseWheel: true,
        pressedMouseMove: true,
        horzTouchDrag: true,
        vertTouchDrag: false,
      },
      handleScale: {
        axisPressedMouseMove: true,
        mouseWheel: true,
        pinch: true,
      },
      rightPriceScale: {
        borderVisible: false,
        visible: true,
        scaleMargins: { top: 0.12, bottom: 0.24 },
      },
      leftPriceScale: {
        borderVisible: false,
        visible: false,
        scaleMargins: { top: 0.12, bottom: 0.24 },
      },
      timeScale: {
        borderVisible: false,
        barSpacing: 8,
        minBarSpacing: 2,
        rightOffset: 10,
        timeVisible: true,
        secondsVisible: false,
      },
      crosshair: {
        mode: 0,
        vertLine: {
          color: TV_COLORS.crosshair,
          labelBackgroundColor: TV_COLORS.blue,
          style: 3,
          width: 1,
        },
        horzLine: {
          color: TV_COLORS.crosshair,
          labelBackgroundColor: TV_COLORS.blue,
          style: 3,
          width: 1,
        },
      },
      localization: {
        priceFormatter: (price: number) =>
          formatSeriesValue(price, normalizeRef.current),
      },
    });
    chartRef.current = chart;
    const lineSeriesMap = lineSeriesMapRef.current;
    const metaMap = metaRef.current;

    const resizeObserver = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (!entry) return;
      const { width, height } = entry.contentRect;
      if (width > 0 && height > 0) {
        chart.resize(Math.floor(width), Math.floor(height));
      }
    });
    resizeObserver.observe(el);

    const handleClick = (param: MouseEventParams<Time>) => {
      if (toolRef.current !== "horizontal-line") return;
      if (!param.point || !primarySeriesRef.current) return;
      const price = primarySeriesRef.current.coordinateToPrice(param.point.y);
      if (price == null || !Number.isFinite(price)) return;
      drawingLevelsRef.current = [...drawingLevelsRef.current, price];
      const line = primarySeriesRef.current.createPriceLine({
        price,
        color: TV_COLORS.blue,
        lineWidth: 2,
        lineStyle: 2,
        axisLabelVisible: true,
        title: formatSeriesValue(price, normalizeRef.current),
      });
      priceLinesRef.current.push(line);
      onDrawingsChangeRef.current?.(drawingLevelsRef.current.length);
      onToolChangeRef.current?.("cursor");
    };

    chart.subscribeClick(handleClick);

    chart.subscribeCrosshairMove((param) => {
      const legend = legendRef.current;
      if (!legend) return;
      if (param.time == null) {
        legend.style.display = "none";
        return;
      }
      const rows: string[] = [];
      const primarySeries = primarySeriesRef.current;
      if (primarySeries) {
        const primaryData = param.seriesData.get(primarySeries) as
          | {
              open?: number;
              high?: number;
              low?: number;
              close?: number;
              value?: number;
            }
          | undefined;
        if (primaryData) {
          if (
            primaryData.open != null &&
            primaryData.high != null &&
            primaryData.low != null &&
            primaryData.close != null
          ) {
            const up = primaryData.close >= primaryData.open;
            rows.push(
              `<div style="color:${up ? directionRef.current.up : directionRef.current.down};white-space:nowrap">시 ${formatSeriesValue(primaryData.open, normalizeRef.current)} 고 ${formatSeriesValue(primaryData.high, normalizeRef.current)} 저 ${formatSeriesValue(primaryData.low, normalizeRef.current)} 종 ${formatSeriesValue(primaryData.close, normalizeRef.current)}</div>`,
            );
          } else if (primaryData.value != null) {
            rows.push(
              `<div style="color:${TV_COLORS.strongText};white-space:nowrap">${formatSeriesValue(primaryData.value, normalizeRef.current)}</div>`,
            );
          }
        }
      }

      for (const [key, lineSeries] of lineSeriesMapRef.current) {
        const data = param.seriesData.get(lineSeries) as
          { value?: number } | undefined;
        if (data?.value == null) continue;
        const meta = metaRef.current.get(key);
        const text = formatSeriesValue(data.value, normalizeRef.current);
        rows.push(
          `<div style="display:flex;align-items:center;gap:8px;white-space:nowrap"><span style="color:${meta?.color ?? TV_COLORS.muted}">●</span><span>${meta?.label ?? key}</span><b style="margin-left:auto;color:${TV_COLORS.strongText}">${text}</b></div>`,
        );
      }
      legend.innerHTML = rows.join("");
      legend.style.display = rows.length ? "block" : "none";
    });

    return () => {
      resizeObserver.disconnect();
      chart.unsubscribeClick(handleClick);
      chart.remove();
      chartRef.current = null;
      primarySeriesRef.current = null;
      volumeSeriesRef.current = null;
      priceLinesRef.current = [];
      lineSeriesMap.clear();
      metaMap.clear();
      // 차트 인스턴스가 사라졌으므로 다음 마운트에서는 반드시 재생성 경로를 타야 한다.
      seriesStructureKeyRef.current = "";
    };
  }, []);

  useEffect(() => {
    const chart = chartRef.current;
    if (chart) {
      chart.applyOptions({
        localization: { timeFormatter: (time: Time) => typeof time === "number" ? formatIndexTime(time, showDate, market === "us" ? "us" : "kr") : String(time) },
        timeScale: { timeVisible: !showDate, secondsVisible: false, tickMarkFormatter: (time: Time) => typeof time === "number" ? formatIndexTime(time, showDate, market === "us" ? "us" : "kr") : String(time) },
      });
    }
  }, [showDate, market]);

  useEffect(() => {
    const chart = chartRef.current;
    if (!chart) return;
    if (rangePreset === "ALL") {
      chart.timeScale().fitContent();
      return;
    }
    const count = rangeBarCount(rangePreset, latestRowCountRef.current);
    if (count > 0) {
      chart.timeScale().setVisibleLogicalRange({
        from: Math.max(0, latestRowCountRef.current - count),
        to: latestRowCountRef.current + 8,
      });
    }
  }, [rangePreset]);

  useEffect(() => {
    const chart = chartRef.current;
    if (!chart) return;
    chart.timeScale().fitContent();
  }, [resetViewToken]);

  useEffect(() => {
    if (clearDrawingsToken <= 0) return;
    const primarySeries = primarySeriesRef.current;
    if (primarySeries) {
      for (const line of priceLinesRef.current) {
        primarySeries.removePriceLine(line);
      }
    }
    drawingLevelsRef.current = [];
    priceLinesRef.current = [];
    onDrawingsChangeRef.current?.(0);
  }, [clearDrawingsToken]);

  useEffect(() => {
    const chart = chartRef.current;
    if (!chart) return;

    const hasPrimaryCandles = Boolean(
      primary?.points.some(hasOhlc) && chartType === "candles" && !normalize,
    );
    const primaryRows = primary ? toChartRows(primary.points, normalize) : [];
    const primaryLineData = primary
      ? toLineData(primary.points, normalize)
      : [];
    latestRowCountRef.current = Math.max(
      primaryRows.length,
      primaryLineData.length,
      ...series.map((item) => item.points.length),
    );

    const primaryData: ChartRow[] | LineRow[] = hasPrimaryCandles
      ? primaryRows
      : primaryLineData;

    const comparisonSeries = series.filter((item) => item.key !== primary?.key);
    const usesLeft = [...priceScales.values()].some(
      (scaleId) => scaleId === "left",
    );
    const leftAxisSeries = series.find(
      (item) => priceScales.get(item.key) === "left",
    );
    const activeMas =
      primaryRows.length > 0
        ? MA_DEFINITIONS.filter((ma) => indicators[ma.key])
        : [];
    const volumeActive =
      indicators.volume && !normalize && primaryRows.length > 0;
    const direction = directionColors("dark", market);

    // 시리즈 생성 시점 옵션에 구워지는 값 전부의 시그니처. 이 값이 그대로면
    // 시리즈 구성(종류·색·라벨·축·지표 구성)이 완전히 동일하다는 뜻이므로
    // setData만으로 갱신할 수 있다.
    const structureKey = JSON.stringify({
      primary: primary
        ? { key: primary.key, label: primary.label, color: primary.color }
        : null,
      candles: hasPrimaryCandles,
      chartType,
      normalize,
      comparisons: comparisonSeries.map((item) => [
        item.key,
        item.label,
        item.color,
        priceScales.get(item.key) ?? "right",
      ]),
      mas: activeMas.map((ma) => ma.key),
      volume: volumeActive,
      market,
    });

    const canReuse =
      structureKey === seriesStructureKeyRef.current &&
      (primary == null) === (primarySeriesRef.current == null) &&
      (!volumeActive || volumeSeriesRef.current != null);

    if (canReuse) {
      // 구조 동일(5초 데이터 리프레시 등) — 기존 시리즈에 새 데이터만 반영해
      // 팬/줌 상태와 이미 그린 수평선을 그대로 보존한다.
      const primarySeries = primarySeriesRef.current;
      if (primarySeries) {
        if (hasPrimaryCandles) {
          (primarySeries as ISeriesApi<"Candlestick">).setData(
            primaryRows.map((row) => ({
              time: row.time,
              open: row.open,
              high: row.high,
              low: row.low,
              close: row.close,
            })),
          );
        } else {
          (primarySeries as ISeriesApi<"Line">).setData(primaryLineData);
        }
      }
      for (const item of comparisonSeries) {
        lineSeriesMapRef.current
          .get(item.key)
          ?.setData(toLineData(item.points, normalize));
      }
      for (const ma of activeMas) {
        lineSeriesMapRef.current
          .get(ma.key)
          ?.setData(movingAverage(primaryRows, ma.period));
      }
      if (volumeActive) {
        volumeSeriesRef.current?.setData(
          primaryRows.map((row) => ({
            time: row.time,
            value: row.volume,
            color:
              row.close >= row.open
                ? withAlpha(direction.up, 0.35)
                : withAlpha(direction.down, 0.35),
          })),
        );
      }
    } else {
      seriesStructureKeyRef.current = structureKey;

      if (primarySeriesRef.current) {
        chart.removeSeries(primarySeriesRef.current);
        primarySeriesRef.current = null;
      }
      if (volumeSeriesRef.current) {
        chart.removeSeries(volumeSeriesRef.current);
        volumeSeriesRef.current = null;
      }
      for (const lineSeries of lineSeriesMapRef.current.values()) {
        chart.removeSeries(lineSeries);
      }
      lineSeriesMapRef.current.clear();
      metaRef.current.clear();
      priceLinesRef.current = [];

      if (primary && hasPrimaryCandles) {
        const candleSeries = chart.addSeries(CandlestickSeries, {
          upColor: direction.up,
          downColor: direction.down,
          borderUpColor: direction.up,
          borderDownColor: direction.down,
          wickUpColor: direction.up,
          wickDownColor: direction.down,
          lastValueVisible: true,
          priceLineVisible: true,
          priceLineColor: primary.color,
          priceLineStyle: 2,
          priceScaleId: "right",
          title: primary.label,
        });
        candleSeries.setData(
          primaryRows.map((row) => ({
            time: row.time,
            open: row.open,
            high: row.high,
            low: row.low,
            close: row.close,
          })),
        );
        primarySeriesRef.current = candleSeries;
      } else if (primary) {
        const primaryLine = chart.addSeries(LineSeries, {
          pointMarkersVisible: true,
          pointMarkersRadius: 2,
          color: primary.color,
          crosshairMarkerBorderColor: TV_COLORS.bg,
          crosshairMarkerBorderWidth: 2,
          crosshairMarkerRadius: 4,
          crosshairMarkerVisible: true,
          lastValueVisible: true,
          lineWidth: 2,
          priceLineColor: primary.color,
          priceLineStyle: 2,
          priceLineVisible: true,
          priceScaleId: "right",
          title: primary.label,
        });
        primaryLine.setData(primaryLineData);
        primarySeriesRef.current = primaryLine;
      }

      if (primarySeriesRef.current) {
        for (const level of drawingLevelsRef.current) {
          priceLinesRef.current.push(
            primarySeriesRef.current.createPriceLine({
              price: level,
              color: TV_COLORS.blue,
              lineWidth: 2,
              lineStyle: 2,
              axisLabelVisible: true,
              title: formatSeriesValue(level, normalize),
            }),
          );
        }
      }

      for (const item of comparisonSeries) {
        const scaleId = priceScales.get(item.key) ?? "right";
        const lineSeries = chart.addSeries(LineSeries, {
          pointMarkersVisible: true,
          pointMarkersRadius: 2,
          color: item.color,
          crosshairMarkerBorderColor: TV_COLORS.bg,
          crosshairMarkerBorderWidth: 2,
          crosshairMarkerRadius: 4,
          crosshairMarkerVisible: true,
          lastValueVisible: true,
          lineWidth: 2,
          priceScaleId: scaleId,
          priceLineColor: item.color,
          priceLineStyle: 2,
          priceLineVisible: true,
          title: item.label,
        });
        lineSeries.setData(toLineData(item.points, normalize));
        if (scaleId !== "right" && scaleId !== "left") {
          chart.priceScale(scaleId).applyOptions({ autoScale: true });
        }
        lineSeriesMapRef.current.set(item.key, lineSeries);
        metaRef.current.set(item.key, { label: item.label, color: item.color });
      }

      for (const ma of activeMas) {
        const maSeries = chart.addSeries(LineSeries, {
          pointMarkersVisible: true,
          pointMarkersRadius: 2,
          color: ma.color,
          lineWidth: ma.period >= 100 ? 1 : 2,
          priceLineVisible: false,
          lastValueVisible: false,
          crosshairMarkerVisible: false,
          priceScaleId: "right",
          title: ma.label,
        });
        maSeries.setData(movingAverage(primaryRows, ma.period));
        lineSeriesMapRef.current.set(ma.key, maSeries);
        metaRef.current.set(ma.key, { label: ma.label, color: ma.color });
      }

      if (volumeActive) {
        const volume = chart.addSeries(HistogramSeries, {
          priceFormat: {
            type: "volume",
          },
          priceScaleId: "",
          lastValueVisible: false,
          priceLineVisible: false,
        });
        volume.setData(
          primaryRows.map((row) => ({
            time: row.time,
            value: row.volume,
            color:
              row.close >= row.open
                ? withAlpha(direction.up, 0.35)
                : withAlpha(direction.down, 0.35),
          })),
        );
        volumeSeriesRef.current = volume;
        chart.priceScale("").applyOptions({
          scaleMargins: { top: 0.82, bottom: 0 },
        });
      }
    }

    chart.priceScale("right").applyOptions({
      visible: true,
      textColor: normalize ? TV_COLORS.text : (primary?.color ?? TV_COLORS.text),
    });
    chart.priceScale("left").applyOptions({
      visible: usesLeft && !normalize,
      textColor: leftAxisSeries?.color ?? TV_COLORS.text,
    });
    const fitKey = [
      primary?.key ?? "",
      chartType,
      normalize ? "pct" : "abs",
      rangePreset,
      primaryData.at(0)?.time ?? "",
      primaryData.length,
    ].join(":");
    if (primaryData.length > 0 && fitKey !== lastFitKeyRef.current) {
      lastFitKeyRef.current = fitKey;
      if (rangePreset === "ALL") {
        chart.timeScale().fitContent();
      } else {
        const count = rangeBarCount(rangePreset, latestRowCountRef.current);
        chart.timeScale().setVisibleLogicalRange({
          from: Math.max(0, latestRowCountRef.current - count),
          to: latestRowCountRef.current + 8,
        });
      }
    }
  }, [
    series,
    primary,
    chartType,
    indicators,
    normalize,
    rangePreset,
    market,
    priceScales,
  ]);

  const latestRows = useMemo(() => {
    const rows: {
      key: string;
      label: string;
      color: string;
      value: number;
      isPrimary: boolean;
      pointCount: number;
      firstTime?: UTCTimestamp;
      lastTime?: UTCTimestamp;
    }[] = [];
    for (const item of series) {
      const data = toLineData(item.points, normalize);
      const value = latestValue(data.at(-1));
      if (value == null || !Number.isFinite(value)) continue;
      rows.push({
        key: item.key,
        label: item.label,
        color: item.color,
        value,
        isPrimary: item.key === primary?.key,
        pointCount: data.length,
        firstTime: data[0]?.time,
        lastTime: data.at(-1)?.time,
      });
    }
    return rows.sort((a, b) => Number(b.isPrimary) - Number(a.isPrimary));
  }, [series, normalize, primary?.key]);

  return (
    <div
      className="ds-indices-chart relative w-full overflow-hidden"
      data-left-axis-color={
        series.find((item) => priceScales.get(item.key) === "left")?.color ?? ""
      }
      data-price-scales={priceScaleDebug}
      data-right-axis-color={
        normalize ? TV_COLORS.text : (primary?.color ?? TV_COLORS.text)
      }
      style={{ height: renderHeight ?? 540, background: TV_COLORS.bg }}
    >
      <div ref={containerRef} className="h-full w-full" />
      <div
        ref={legendRef}
        className="pointer-events-none absolute left-3 top-3 z-20 min-w-56 rounded-sm border px-3 py-2 text-[11px] leading-5 shadow-xl"
        style={{ display: "none", borderColor: TV_COLORS.border, background: TV_COLORS.bg, color: TV_COLORS.text }}
      />
      {latestRows.length > 0 ? (
        <div className="pointer-events-none absolute left-3 top-3 z-10 flex max-w-[calc(100%-112px)] flex-wrap gap-x-4 gap-y-1 text-[11px] font-medium" style={{ color: TV_COLORS.text }}>
          {latestRows.slice(0, 10).map((item) => (
            <span
              key={item.key}
              className="inline-flex items-center gap-1.5"
              data-price-scale={priceScales.get(item.key) ?? "right"}
              data-series-color={item.color}
              data-series-key={item.key}
              data-series-point-count={item.pointCount}
              data-series-first-time={item.firstTime}
              data-series-last-time={item.lastTime}
            >
              <span
                className="h-1.5 w-1.5 rounded-full"
                style={{ background: item.color }}
              />
              <span>{item.label}</span>
              <span style={{ color: TV_COLORS.strongText }}>
                {formatSeriesValue(item.value, normalize)}
              </span>
            </span>
          ))}
        </div>
      ) : null}
      {tool === "horizontal-line" ? (
        <div className="pointer-events-none absolute left-3 top-12 z-10 rounded-sm border px-3 py-1.5 text-xs" style={{ borderColor: TV_COLORS.blue, background: TV_COLORS.panel, color: TV_COLORS.text }}>
          수평선 모드
        </div>
      ) : null}
      {series.length === 0 ? (
        <div className="pointer-events-none absolute inset-0 flex items-center justify-center text-sm" style={{ color: TV_COLORS.muted }}>
          선택한 조건의 차트 데이터가 없습니다.
        </div>
      ) : null}
      <div className="pointer-events-none absolute bottom-5 left-4 text-lg font-bold text-white/90">
        TradingView
      </div>
    </div>
  );
}
