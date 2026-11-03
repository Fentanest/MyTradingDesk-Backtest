/** Both engines return annual volatility as a ratio (0.2033 = 20.33%). */
export function volatilityPercent(ratio: number): number {
  return ratio * 100;
}

/** Rust bt-* results (including saved runs) already store tracking error in percent. */
export function trackingErrorPercent(value: number, runId: string): number {
  return runId.startsWith("bt-") ? value : value * 100;
}
