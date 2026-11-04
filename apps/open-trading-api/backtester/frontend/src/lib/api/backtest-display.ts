import type { BacktestResult } from "@/types/backtest";

export function resultEngine(result: Pick<BacktestResult, "engine" | "run_id">): "rust" | "lean" {
  return result.engine ?? (result.run_id.startsWith("bt-") ? "rust" : "lean");
}

/** Old LEAN's currency parser lost KRW totals; zero without fill fees is unverified. */
export function totalFeesRecorded(result: BacktestResult): boolean {
  return resultEngine(result) !== "lean" || result.metrics.other.total_fees !== 0 || result.trades_count === 0 ||
    (result.trades?.length === result.trades_count && result.trades.every(trade => Number.isFinite(trade.fee)));
}

/** Both engines return annual volatility as a ratio (0.2033 = 20.33%). */
export function volatilityPercent(ratio: number): number {
  return ratio * 100;
}

/** Rust bt-* results (including saved runs) already store tracking error in percent. */
export function trackingErrorPercent(value: number, runId: string, engine?: BacktestResult["engine"]): number {
  return resultEngine({ run_id: runId, engine }) === "rust" ? value : value * 100;
}
