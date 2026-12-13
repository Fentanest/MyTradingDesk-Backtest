"use client";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  CandlestickSeries, HistogramSeries, LineSeries, createChart, createSeriesMarkers,
  type IChartApi, type Time,
} from "lightweight-charts";
import { useDsTheme } from "@/generated/frontend-shared/hooks/use-ds-theme";
import {
  candleSeriesOptions, categoricalColor, chartThemeOptions, volumeSeriesOptions,
} from "@/generated/frontend-shared/design/tokens";
import {
  buildChartModel, formatPreviewValue, timezoneLabel, type SignalPreviewResponse,
} from "@/lib/api/signal-preview";

/** 국장·미장 공용 가격 캔들 + 지표 오버레이 + 진입/청산 마커 차트. 시장별 복제 없음. */
export function PriceSignalChart({ data, height = 360 }: { data: SignalPreviewResponse; height?: number }) {
  const host = useRef<HTMLDivElement>(null);
  const [theme] = useDsTheme();
  const model = useMemo(() => buildChartModel(data), [data]);
  const market = data.meta.market;
  const [hover, setHover] = useState<number | null>(null);
  const separate = model.lines.filter((l) => l.pane === "separate").length;

  useEffect(() => {
    if (!host.current) return;
    const chart: IChartApi = createChart(host.current, {
      ...chartThemeOptions(theme),
      height: height + separate * 120,
      autoSize: true,
      timeScale: { ...chartThemeOptions(theme).timeScale, timeVisible: data.meta.timeframe.endsWith("m") },
    } as never);
    const candles = chart.addSeries(CandlestickSeries, candleSeriesOptions(theme, market));
    candles.setData(model.candles as never);
    const volume = chart.addSeries(HistogramSeries, { ...volumeSeriesOptions(theme), priceScaleId: "volume" });
    volume.priceScale().applyOptions({ scaleMargins: { top: 0.8, bottom: 0 } });
    volume.setData(model.volumes as never);
    let paneIndex = 0;
    model.lines.forEach((line, i) => {
      const pane = line.pane === "price" ? 0 : ++paneIndex;
      const series = chart.addSeries(
        LineSeries,
        { color: categoricalColor(theme, i), lineWidth: 2, priceLineVisible: false, lastValueVisible: false, title: line.alias },
        pane,
      );
      series.setData(line.points as never);
    });
    createSeriesMarkers(candles, model.markers.map((m) => ({
      time: m.time as Time, position: m.position, shape: m.shape, text: m.text,
      color: m.position === "belowBar" ? candleSeriesOptions(theme, market).upColor : candleSeriesOptions(theme, market).downColor,
    })));
    chart.timeScale().fitContent();
    const byTime = new Map(model.candles.map((c, i) => [String(c.time), i]));
    chart.subscribeCrosshairMove((param) => {
      setHover(param.time === undefined ? null : byTime.get(String(param.time)) ?? null);
    });
    return () => chart.remove();
  }, [model, theme, market, height, separate, data.meta.timeframe]);

  const index = hover ?? data.candles.length - 1;
  const shown = data.candles[index];
  return (
    <figure className="se-stack" aria-label={`${data.meta.symbol} 가격·신호 차트`}>
      <div ref={host} style={{ width: "100%", minHeight: height }} />
      <figcaption className="ds-data-sm">
        {data.meta.symbol} · {data.meta.timeframe} · {timezoneLabel(data.meta.timezone, market)} · 봉 {data.meta.bar_count}개
        {shown && <>
          {" "}| {shown.label} 시 {formatPreviewValue(shown.open)} 고 {formatPreviewValue(shown.high)} 저 {formatPreviewValue(shown.low)} 종 {formatPreviewValue(shown.close)}
          {model.lines.map((line) => <span key={line.alias}> · {line.alias} {formatPreviewValue(line.values.get(shown.ts))}</span>)}
        </>}
      </figcaption>
      {data.meta.warnings.length > 0 && <ul role="status">{data.meta.warnings.map((w) => <li key={w}>{w}</li>)}</ul>}
      {data.signals.length > 0
        ? <details><summary>신호 {data.signals.length}건</summary><ul>{data.signals.map((s) => {
            const c = data.candles.find((x) => x.ts === s.ts);
            return <li key={`${s.ts}-${s.action}`}>{c?.label ?? s.ts} · {s.action} · {formatPreviewValue(s.price)} · {s.reason}</li>;
          })}</ul></details>
        : <p>이 구간에는 진입·청산 신호가 없습니다.</p>}
    </figure>
  );
}
