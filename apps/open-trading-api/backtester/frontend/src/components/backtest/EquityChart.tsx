"use client";

import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent } from "react";
import {
  AreaChart,
  Area,
  Line,
  XAxis,
  YAxis,
  CartesianGrid,
  Tooltip,
  ResponsiveContainer,
  ReferenceLine,
  ReferenceDot,
} from "recharts";
import { formatTooltipLabel, formatXAxisLabel } from "@/lib/backtest-time";
import { cn, formatPercent } from "@/lib/utils";
import { formatMarketMoney } from "@/lib/api/backtest-report";

/* eslint-disable @typescript-eslint/no-explicit-any */

/** Chart color constants */
export const CHART_COLORS = {
  strategy: "var(--ds-primary)",
  benchmark: "var(--ds-warning)",
  buy: "var(--ds-up)",
  sell: "var(--ds-down)",
  drawdown: "var(--ds-down)",
  grid: "var(--ds-hairline)",
  reference: "var(--ds-ink-faint)",
  symbols: [
    "var(--ds-sticker-purple)",
    "var(--ds-sticker-sky)",
    "var(--ds-sticker-orange)",
    "var(--ds-sticker-green)",
    "var(--ds-sticker-pink)",
    "var(--ds-sticker-teal)",
    "var(--ds-warning)",
    "var(--ds-primary)",
  ],
} as const;

export interface ChartDataPoint {
  date: string;
  value: number;
  returnPct: number;
  benchmarkPct: number | null;
  benchmark: number | null;
  drawdown: number;
  [key: string]: string | number | null | undefined;
}

export interface TradeMarker {
  date: string;
  type: "buy" | "sell";
  price: number;
}

export interface SymbolCurveSeries {
  symbol: string;
  label?: string;
  dataKey: string;
  color: string;
}

/** Grouped marker for rendering (same date trades aggregated) */
interface GroupedMarker {
  date: string;
  type: "buy" | "sell";
  count: number;
}

interface EquityChartProps {
  chartData: ChartDataPoint[];
  tradeMarkers: TradeMarker[];
  initialCapital: number;
  yAxisDomain: [number, number];
  symbolSeries?: SymbolCurveSeries[];
  currency?: "KRW" | "USD";
  benchmarkLabel?: string;
  market?: string;
  windowRange?: [number, number] | null;
  onWindowRangeChange?: (next: [number, number] | null) => void;
}

/** Format axis values in Korean units (억/만) */
function formatAxisValue(v: number, currency: "KRW" | "USD"): string {
  if (currency === "USD") return `$${new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 }).format(v)}`;
  if (v >= 100_000_000) return `${(v / 100_000_000).toFixed(1)}억`;
  return `${Math.round(v / 10_000).toLocaleString()}만`;
}

/** Format drawdown axis (%) */
function formatDrawdownAxis(v: number): string {
  return `${v.toFixed(0)}%`;
}

/** Custom tooltip for the equity chart */
function EquityTooltipInner({
  active,
  payload,
  tradeMarkers,
  symbolSeries,
  currency,
  benchmarkLabel,
  market,
}: {
  currency: "KRW" | "USD";
  benchmarkLabel: string;
  market?: string;
  active?: boolean;
  payload?: readonly any[];
  tradeMarkers: TradeMarker[];
  symbolSeries: SymbolCurveSeries[];
}) {
  if (!active || !payload?.length) return null;

  const formatCurrency = (value: number) => formatMarketMoney(value, currency === "USD" ? "us" : "kr", {
    suffix: currency === "USD",
    compact: currency !== "USD",
  });
  const data = payload[0].payload as ChartDataPoint;
  const trades = tradeMarkers.filter((t) => t.date === data.date);
  const excessReturn =
    data.benchmarkPct !== null ? data.returnPct - data.benchmarkPct : null;

  return (
    <div className="ds-backtest-chart-tooltip">
      <p className="ds-data-md ds-backtest-tooltip-head">
        {formatTooltipLabel(data.date, market)}
      </p>

      {/* Strategy */}
      <div className="ds-backtest-tooltip-row">
        <span
          className="ds-dot"
          style={{ backgroundColor: CHART_COLORS.strategy }}
        />
        <span className="ds-data-md">전략</span>
        <span className="ds-data-md ds-num ds-backtest-push">
          {formatCurrency(data.value)}
        </span>
      </div>

      {/* Benchmark */}
      {data.benchmark !== null && (
        <div className="ds-backtest-tooltip-row">
          <span
            className="ds-dot"
            style={{ backgroundColor: CHART_COLORS.benchmark }}
          />
          <span className="ds-data-md">{benchmarkLabel}</span>
          <span className="ds-data-md ds-num ds-backtest-push">
            {formatCurrency(data.benchmark)}
          </span>
        </div>
      )}

      {symbolSeries.map((series) => {
        const value = data[series.dataKey];
        if (typeof value !== "number" || Number.isNaN(value)) {
          return null;
        }
        return (
          <div key={series.symbol} className="ds-backtest-tooltip-row">
            <span
              className="ds-dot"
              style={{ backgroundColor: series.color }}
            />
            <span className="ds-data-md">{series.label ?? series.symbol}</span>
            <span className="ds-data-md ds-num ds-backtest-push">
              {formatCurrency(value)}
            </span>
          </div>
        );
      })}

      {/* Returns */}
      <div className="ds-backtest-tooltip-section">
        <div className="ds-backtest-metric-row">
          <span className="ds-data-md">수익률</span>
          <span
            className={cn(
              "ds-data-md ds-num",
              data.returnPct >= 0 ? "ds-up" : "ds-down",
            )}
          >
            {formatPercent(data.returnPct)}
          </span>
        </div>
        {data.benchmarkPct !== null && (
          <div className="ds-backtest-metric-row">
            <span className="ds-data-md">{benchmarkLabel}</span>
            <span className="ds-data-md ds-num">
              {formatPercent(data.benchmarkPct)}
            </span>
          </div>
        )}
        {excessReturn !== null && (
          <div className="ds-backtest-metric-row">
            <span className="ds-data-md">초과수익</span>
            <span
              className={cn(
                "ds-data-md ds-num",
                excessReturn >= 0 ? "ds-up" : "ds-down",
              )}
            >
              {formatPercent(excessReturn)}
            </span>
          </div>
        )}
        {data.drawdown < 0 && (
          <div className="ds-backtest-metric-row">
            <span className="ds-data-md">낙폭</span>
            <span className="ds-data-md ds-down ds-num">
              {data.drawdown.toFixed(2)}%
            </span>
          </div>
        )}
      </div>

      {/* Trade markers */}
      {trades.length > 0 && (
        <div className="ds-backtest-tooltip-section">
          {trades.map((trade, i) => (
            <div key={i} className="ds-backtest-tooltip-row">
              <span
                className="ds-dot"
                style={{
                  backgroundColor:
                    trade.type === "buy" ? CHART_COLORS.buy : CHART_COLORS.sell,
                }}
              />
              <span className="ds-data-md">
                {trade.type === "buy" ? "매수" : "매도"}
              </span>
              <span className="ds-data-md ds-num ds-backtest-push">
                {formatCurrency(trade.price)}
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

/** Drawdown tooltip */
function DrawdownTooltip({
  active,
  payload,
  market,
}: {
  market?: string;
  active?: boolean;
  payload?: readonly any[];
}) {
  if (!active || !payload?.length) return null;
  const data = payload[0].payload as ChartDataPoint;

  return (
    <div className="ds-backtest-chart-tooltip">
      <p className="ds-data-md">{formatTooltipLabel(data.date, market)}</p>
      <p className="ds-data-lg ds-down ds-num">{data.drawdown.toFixed(2)}%</p>
    </div>
  );
}

/** Chart legend */
function ChartLegend({
  hasBenchmark,
  benchmarkLabel,
  hasTrades,
  symbolSeries,
}: {
  hasBenchmark: boolean;
  benchmarkLabel: string;
  hasTrades: boolean;
  symbolSeries: SymbolCurveSeries[];
}) {
  return (
    <div className="ds-row ds-backtest-wrap ds-backtest-chart-legend">
      <div className="ds-row">
        <span
          className="ds-backtest-legend-line"
          style={{ backgroundColor: CHART_COLORS.strategy }}
        />
        <span className="ds-data-md">전략</span>
      </div>
      {hasBenchmark && (
        <div className="ds-row">
          <span
            className="ds-backtest-legend-line"
            style={{ backgroundColor: CHART_COLORS.benchmark }}
          />
          <span className="ds-data-md">{benchmarkLabel}</span>
        </div>
      )}
      {symbolSeries.map((series) => (
        <div key={series.symbol} className="ds-row">
          <span
            className="ds-backtest-legend-line"
            style={{ backgroundColor: series.color }}
          />
          <span className="ds-data-md">{series.label ?? series.symbol}</span>
        </div>
      ))}
      {hasTrades && (
        <>
          <div className="ds-row">
            <span
              className="ds-dot"
              style={{ backgroundColor: CHART_COLORS.buy }}
            />
            <span className="ds-data-md">매수</span>
          </div>
          <div className="ds-row">
            <span
              className="ds-dot"
              style={{ backgroundColor: CHART_COLORS.sell }}
            />
            <span className="ds-data-md">매도</span>
          </div>
        </>
      )}
    </div>
  );
}

export function EquityChart({
  chartData: allChartData,
  tradeMarkers,
  initialCapital,
  yAxisDomain,
  symbolSeries = [],
  currency = "KRW",
  benchmarkLabel = "비교 지수",
  market,
  windowRange: controlledWindowRange,
  onWindowRangeChange,
}: EquityChartProps) {
  const [internalWindowRange, setInternalWindowRange] = useState<[number, number] | null>(null);
  const [dragWindowRange, setDragWindowRange] = useState<[number, number] | null>(null);
  const dragWindowRangeRef = useRef<[number, number] | null>(null);
  const onWindowRangeChangeRef = useRef(onWindowRangeChange);
  onWindowRangeChangeRef.current = onWindowRangeChange;
  const windowRange =
    dragWindowRange ??
    (controlledWindowRange !== undefined ? controlledWindowRange : internalWindowRange);
  const commitWindowRange = useCallback((next: [number, number] | null) => {
    dragWindowRangeRef.current = null;
    setDragWindowRange(null);
    if (onWindowRangeChangeRef.current) onWindowRangeChangeRef.current(next);
    else setInternalWindowRange(next);
  }, []);
  const flushDrag = useCallback(() => {
    const finalRange = dragWindowRangeRef.current;
    if (finalRange === null) return;
    dragWindowRangeRef.current = null;
    setDragWindowRange(null);
    commitWindowRange(finalRange);
  }, [commitWindowRange]);
  useEffect(() => {
    return () => {
      if (dragWindowRangeRef.current !== null && onWindowRangeChangeRef.current) {
        onWindowRangeChangeRef.current(dragWindowRangeRef.current);
        dragWindowRangeRef.current = null;
      }
    };
  }, []);
  const drag = useRef<{ pointerId: number; x: number; start: number; size: number } | null>(null);
  const start = Math.min(windowRange?.[0] ?? 0, Math.max(0, allChartData.length - 2));
  const end = Math.min(windowRange?.[1] ?? allChartData.length, allChartData.length);
  const chartData = allChartData.slice(start, Math.max(start + 2, end));
  const zoom = (factor: number) => {
    const size = Math.max(2, Math.min(allChartData.length, Math.round(chartData.length * factor)));
    const nextStart = Math.max(0, Math.min(allChartData.length - size, start + Math.floor((chartData.length - size) / 2)));
    commitWindowRange([nextStart, nextStart + size]);
  };
  const pan = (direction: number) => {
    const nextStart = Math.max(0, Math.min(allChartData.length - chartData.length, start + direction * Math.max(1, Math.floor(chartData.length / 3))));
    commitWindowRange([nextStart, nextStart + chartData.length]);
  };
  const endDrag = (event: PointerEvent<HTMLDivElement>) => {
    drag.current = null;
    flushDrag();
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };
  const hasBenchmark = useMemo(
    () => chartData.some((d) => d.benchmark !== null),
    [chartData],
  );
  const hasTrades = tradeMarkers.length > 0;

  // Group markers by (date, type) → count per group, split buy/sell on same date
  const groupedMarkers: GroupedMarker[] = useMemo(() => {
    const map = new Map<string, number>();
    for (const m of tradeMarkers) {
      const key = `${m.date}|${m.type}`;
      map.set(key, (map.get(key) || 0) + 1);
    }
    return Array.from(map.entries()).map(([key, count]) => {
      const [date, type] = key.split("|");
      return { date, type: type as "buy" | "sell", count };
    });
  }, [tradeMarkers]);

  /** Drawdown Y-axis domain (always negative) */
  const drawdownDomain = useMemo(() => {
    const minDD = Math.min(...chartData.map((d) => d.drawdown));
    const padding = Math.abs(minDD) * 0.15;
    return [minDD - padding, 0];
  }, [chartData]);

  // Stable tooltip component that captures tradeMarkers via closure
  const renderEquityTooltip = useCallback(
    (props: any) => (
      <EquityTooltipInner
        {...props}
        currency={currency}
        benchmarkLabel={benchmarkLabel}
        market={market}
        tradeMarkers={tradeMarkers}
        symbolSeries={symbolSeries}
      />
    ),
    [symbolSeries, tradeMarkers, currency, benchmarkLabel, market],
  );

  return (
    <div className="ds-card ds-backtest-equity-card">
      <div className="ds-backtest-chart-head">
        <div>
          <div className="ds-eyebrow">자산 변화</div>
          <h3 className="ds-prose-title">자산 추이</h3>
        </div>
        <ChartLegend
          hasBenchmark={hasBenchmark}
          benchmarkLabel={benchmarkLabel}
          hasTrades={hasTrades}
          symbolSeries={symbolSeries}
        />
      </div>

      <div className="ds-row ds-backtest-wrap" aria-label="차트 구간 조작">
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => zoom(0.5)} disabled={chartData.length <= 2}>확대</button>
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => zoom(2)} disabled={chartData.length === allChartData.length}>축소</button>
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => pan(-1)} disabled={start === 0}>이전 구간</button>
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => pan(1)} disabled={end >= allChartData.length}>다음 구간</button>
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => commitWindowRange(null)}>전체 기간</button>
      </div>
      <p className="ds-caption" data-testid="backtest-chart-range">{chartData[0]?.date} ~ {chartData.at(-1)?.date} · 비교선은 초기자본으로 환산한 매수 후 보유 자산입니다.</p>
      {/* Tooltips live in a reserved strip above the plot, away from curves. */}
      {/* Main equity chart */}
      <div
        className="ds-backtest-equity-chart"
        style={{ touchAction: "pan-y", userSelect: "none", cursor: chartData.length < allChartData.length ? "grab" : undefined }}
        onPointerDown={(event) => {
          if (event.button !== 0 || chartData.length === allChartData.length) return;
          drag.current = { pointerId: event.pointerId, x: event.clientX, start, size: chartData.length };
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={(event) => {
          const current = drag.current;
          if (!current || current.pointerId !== event.pointerId) return;
          const plotWidth = Math.max(1, event.currentTarget.clientWidth - 96);
          const offset = Math.round((current.x - event.clientX) * current.size / plotWidth);
          const nextStart = Math.max(0, Math.min(allChartData.length - current.size, current.start + offset));
          const nextRange: [number, number] = [nextStart, nextStart + current.size];
          if (dragWindowRangeRef.current?.[0] === nextRange[0] && dragWindowRangeRef.current?.[1] === nextRange[1]) return;
          dragWindowRangeRef.current = nextRange;
          setDragWindowRange(nextRange);
        }}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onLostPointerCapture={() => {
          drag.current = null;
          flushDrag();
        }}
      >
        <ResponsiveContainer width="100%" height="100%" initialDimension={{ width: 320, height: 240 }}>
          <AreaChart
            data={chartData}
            margin={{ top: 10, right: 26, left: 0, bottom: 10 }}
          >
            <defs>
              <linearGradient id="gradStrategy" x1="0" y1="0" x2="0" y2="1">
                <stop
                  offset="5%"
                  stopColor={CHART_COLORS.strategy}
                  stopOpacity={0.3}
                />
                <stop
                  offset="95%"
                  stopColor={CHART_COLORS.strategy}
                  stopOpacity={0}
                />
              </linearGradient>
              <linearGradient id="gradBenchmark" x1="0" y1="0" x2="0" y2="1">
                <stop
                  offset="5%"
                  stopColor={CHART_COLORS.benchmark}
                  stopOpacity={0.2}
                />
                <stop
                  offset="95%"
                  stopColor={CHART_COLORS.benchmark}
                  stopOpacity={0}
                />
              </linearGradient>
            </defs>
            <CartesianGrid strokeDasharray="3 3" stroke={CHART_COLORS.grid} />
            <XAxis
              dataKey="date"
              tick={{ fontSize: 10 }}
              tickFormatter={(value: string) => formatXAxisLabel(value, market)}
              interval="preserveStartEnd"
              minTickGap={12}
              padding={{ left: 18, right: 24 }}
            />
            <YAxis
              tick={{ fontSize: 10 }}
              tickFormatter={(value: number) => formatAxisValue(value, currency)}
              domain={yAxisDomain}
              width={70}
            />
            <Tooltip content={renderEquityTooltip} wrapperStyle={{ zIndex: 5, pointerEvents: "none" }} />
            <ReferenceLine
              y={initialCapital}
              stroke={CHART_COLORS.reference}
              strokeDasharray="3 3"
              label={{
                value: "초기자본",
                position: "insideBottomRight",
                fontSize: 10,
                fill: CHART_COLORS.reference,
              }}
            />
            {/* Benchmark (behind) */}
            {hasBenchmark && (
              <Area
                type="monotone"
                dataKey="benchmark"
                stroke={CHART_COLORS.benchmark}
                fill="url(#gradBenchmark)"
                name={benchmarkLabel}
                connectNulls
              />
            )}
            {/* Strategy equity (front) */}
            <Area
              type="monotone"
              dataKey="value"
              stroke={CHART_COLORS.strategy}
              fill="url(#gradStrategy)"
              name="전략"
            />
            {symbolSeries.map((series) => (
              <Line
                key={series.symbol}
                type="monotone"
                dataKey={series.dataKey}
                stroke={series.color}
                strokeWidth={1.8}
                dot={false}
                connectNulls
                activeDot={{ r: 3 }}
                name={series.label ?? series.symbol}
              />
            ))}
            {/* Buy/Sell markers (grouped by date+type) */}
            {groupedMarkers.map((marker, idx) => {
              const point = chartData.find((d) => d.date === marker.date);
              if (!point) return null;

              // Check if both buy and sell exist on the same date
              const hasBoth = groupedMarkers.some(
                (m) => m.date === marker.date && m.type !== marker.type,
              );
              // Offset y when both types on same date (buy slightly above, sell slightly below)
              const yRange = yAxisDomain[1] - yAxisDomain[0];
              const yOffset = hasBoth
                ? (marker.type === "buy" ? -1 : 1) * yRange * 0.02
                : 0;
              // Scale dot size by trade count (5 base, +1.5 per extra, max 10)
              const r = Math.min(5 + (marker.count - 1) * 1.5, 10);

              return (
                <ReferenceDot
                  key={`${marker.date}-${marker.type}-${idx}`}
                  x={marker.date}
                  y={point.value + yOffset}
                  r={r}
                  fill={
                    marker.type === "buy" ? CHART_COLORS.buy : CHART_COLORS.sell
                  }
                  stroke="var(--ds-surface)"
                  strokeWidth={2}
                  label={
                    marker.count > 1
                      ? {
                          value: `${marker.count}`,
                          position: "top",
                          fontSize: 9,
                          fontWeight: 600,
                          fill:
                            marker.type === "buy"
                              ? CHART_COLORS.buy
                              : CHART_COLORS.sell,
                        }
                      : undefined
                  }
                />
              );
            })}
          </AreaChart>
        </ResponsiveContainer>
      </div>

      {/* Drawdown subchart */}
      {chartData.some((d) => d.drawdown < 0) && (
        <>
          <div className="ds-backtest-drawdown-head">
            <h4 className="ds-eyebrow">최대 낙폭</h4>
          </div>
          <div className="ds-backtest-drawdown-chart">
            <ResponsiveContainer width="100%" height="100%" initialDimension={{ width: 320, height: 240 }}>
              <AreaChart
                data={chartData}
                margin={{ top: 0, right: 10, left: 0, bottom: 0 }}
              >
                <defs>
                  <linearGradient id="gradDrawdown" x1="0" y1="0" x2="0" y2="1">
                    <stop
                      offset="5%"
                      stopColor={CHART_COLORS.drawdown}
                      stopOpacity={0.4}
                    />
                    <stop
                      offset="95%"
                      stopColor={CHART_COLORS.drawdown}
                      stopOpacity={0.05}
                    />
                  </linearGradient>
                </defs>
                <CartesianGrid
                  strokeDasharray="3 3"
                  stroke={CHART_COLORS.grid}
                  vertical={false}
                />
                <XAxis
                  dataKey="date"
                  tick={{ fontSize: 9 }}
                  tickFormatter={(value: string) => formatXAxisLabel(value, market)}
                  interval="preserveStartEnd"
                  minTickGap={12}
                  padding={{ left: 18, right: 24 }}
                />
                <YAxis
                  tick={{ fontSize: 9 }}
                  tickFormatter={formatDrawdownAxis}
                  domain={drawdownDomain}
                  width={50}
                />
                <Tooltip content={(props: any) => <DrawdownTooltip {...props} market={market} />} />
                <ReferenceLine y={0} stroke={CHART_COLORS.grid} />
                <Area
                  type="monotone"
                  dataKey="drawdown"
                  stroke={CHART_COLORS.drawdown}
                  fill="url(#gradDrawdown)"
                  strokeWidth={1.5}
                />
              </AreaChart>
            </ResponsiveContainer>
          </div>
        </>
      )}
    </div>
  );
}
