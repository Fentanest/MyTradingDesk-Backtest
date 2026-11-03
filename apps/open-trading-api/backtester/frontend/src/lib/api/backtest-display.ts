/** Both engines return annual volatility as a ratio (0.2033 = 20.33%). */
export function volatilityPercent(ratio: number): number {
  return ratio * 100;
}
