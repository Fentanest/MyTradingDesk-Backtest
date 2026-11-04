import type { BacktestResult } from "@/types/backtest";

/**
 * Sources verified at the result producers, not inferred from a curve's values.
 * Rust report::load_benchmark_curve and LEAN _load_benchmark_curve both read
 * the canonical krx/1d/kospi series. Neither currently emits a US benchmark.
 * Old KR results predate assumptions; retain their recorded KOSPI behavior.
 */
const RESULT_MARKETS = {
  kr: {
    currency: "KRW",
    benchmark: { id: "kospi", label: "KOSPI", source: "index/krx/1d/kospi" },
  },
  us: { currency: "USD", benchmark: null },
} as const;

export function resultMarketDisplay(result: BacktestResult | null) {
  const market = result?.assumptions?.market ?? "kr";
  return RESULT_MARKETS[market];
}

/** One decision for chart points, legend, metric labels and Y-axis bounds. */
export function benchmarkSeriesForResult(result: BacktestResult | null) {
  const source = resultMarketDisplay(result).benchmark;
  const curve = result?.benchmark_curve;
  if (!source || !curve || Object.keys(curve).length === 0) return null;
  return { ...source, curve };
}
