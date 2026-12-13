import type { BacktestResult } from "@/types/backtest";

/**
 * Sources verified at the result producers, not inferred from a curve's values.
 * Rust report::load_benchmark_curve and LEAN _load_benchmark_curve both read
 * canonical index stores. US results must carry the Rust producer's identity.
 * Old KR results predate assumptions; retain their recorded KOSPI behavior.
 */
const RESULT_MARKETS = {
  kr: {
    currency: "KRW",
    benchmark: { id: "kospi", label: "KOSPI", source: "index/krx/1d/kospi" },
    // 요청 종목 전체가 코스닥이면 생산자가 KOSDAQ 지수를 쓴다.
    kosdaq: { id: "kosdaq", label: "KOSDAQ", source: "candle-store/index/krx/D/301.csv" },
  },
  us: {
    currency: "USD",
    benchmark: { id: "spx", label: "S&P 500", source: "candle-store/index/us/D/SPI@SPX.csv", currency: "USD", session: "regular" },
  },
} as const;

const KR_SOURCES = {
  kospi: "candle-store/index/krx/D/001.csv",
  kosdaq: "candle-store/index/krx/D/301.csv",
} as const;

export function resultMarketDisplay(result: BacktestResult | null) {
  const market = result?.assumptions?.market ?? "kr";
  return RESULT_MARKETS[market];
}

/** One decision for chart points, legend, metric labels and Y-axis bounds. */
export function benchmarkSeriesForResult(result: BacktestResult | null) {
  const display = resultMarketDisplay(result);
  const kosdaq = result?.assumptions?.market !== "us" && result?.benchmark?.id === "kosdaq";
  const source = kosdaq ? RESULT_MARKETS.kr.kosdaq : display.benchmark;
  const curve = result?.benchmark_curve;
  if (!source || !curve || Object.keys(curve).length === 0) return null;
  const market = result?.assumptions?.market ?? "kr";
  const identity = result?.benchmark;
  // KR saved runs predate identity metadata. Preserve those curves; any
  // explicitly identified result must match its market's canonical producer.
  if (market === "us" || identity) {
    const expectedSource = market === "kr" ? KR_SOURCES[source.id as "kospi" | "kosdaq"] : source.source;
    if (!identity || identity.market !== market || identity.id !== source.id ||
        identity.source !== expectedSource || identity.currency !== RESULT_MARKETS[market].currency ||
        identity.session !== (market === "us" ? "regular" : "J")) return null;
  }
  return { ...source, curve };
}
