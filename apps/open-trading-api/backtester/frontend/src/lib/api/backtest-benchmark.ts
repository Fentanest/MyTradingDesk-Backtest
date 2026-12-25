import type { BacktestResult } from "@/types/backtest";
import { MINUTE_STRATEGY_TIMEFRAMES } from "@/generated/frontend-shared/strategy/strategy-timeframes";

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

/** Canonical index ids per market (store code, label), same table as the Rust/LEAN producers. */
const INDEX_IDS = {
  kr: {
    kospi: { code: "001", label: "KOSPI" },
    kospi200: { code: "101", label: "KOSPI 200" },
    kosdaq: { code: "301", label: "KOSDAQ" },
  },
  us: {
    spx: { code: "SPI@SPX", label: "S&P 500" },
    comp: { code: "NAS@IXIC", label: "NASDAQ Composite" },
  },
} as const;

const MINUTE_FRAMES: readonly string[] = MINUTE_STRATEGY_TIMEFRAMES;

/** Store timeframe of a result interval: `D`, a minute frame, or null (no benchmark frame). */
function benchmarkTimeframe(interval: string | undefined): string | null {
  const value = (interval ?? "1d").trim().toLowerCase();
  if (value === "" || value === "1d") return "D";
  if (value === "1h") return "60m";
  return MINUTE_FRAMES.includes(value) ? value : null;
}

export function resultMarketDisplay(result: BacktestResult | null) {
  const market = result?.assumptions?.market ?? "kr";
  return RESULT_MARKETS[market];
}

/** One decision for chart points, legend, metric labels and Y-axis bounds. */
export function benchmarkSeriesForResult(result: BacktestResult | null) {
  const curve = result?.benchmark_curve;
  if (!curve || Object.keys(curve).length === 0) return null;
  const market = result?.assumptions?.market ?? "kr";
  const identity = result?.benchmark;
  // KR saved runs predate identity metadata. Preserve those curves; any
  // explicitly identified result must match its market's canonical producer.
  if (market === "kr" && !identity) return { ...RESULT_MARKETS.kr.benchmark, curve };
  const timeframe = benchmarkTimeframe(result?.interval);
  const table: Record<string, { code: string; label: string }> = INDEX_IDS[market];
  const entry = identity ? table[identity.id] : undefined;
  if (!identity || !entry || !timeframe) return null;
  // The default S&P 500 has no minute frames; it is never stood in by NASDAQ Composite.
  if (market === "us" && identity.id === "spx" && timeframe !== "D") return null;
  const expectedSource = `candle-store/index/${market === "us" ? "us" : "krx"}/${timeframe}/${entry.code}.csv`;
  if (identity.market !== market || identity.source !== expectedSource ||
      identity.currency !== RESULT_MARKETS[market].currency ||
      identity.session !== (market === "us" ? "regular" : "J")) return null;
  return { id: identity.id, label: entry.label, source: expectedSource, curve };
}
