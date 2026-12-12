export const DEFAULT_INITIAL_CAPITAL = { kr: 100_000_000, us: 100_000 } as const;

export function isValidInitialCapital(value: number): boolean {
  return Number.isFinite(value) && value > 0;
}

export function safeReturnPct(equity: number, capital: number): number {
  return capital > 0 && Number.isFinite(capital) && Number.isFinite(equity)
    ? ((equity - capital) / capital) * 100
    : 0;
}

export function canSubmitBacktest(input: {
  activeYaml: unknown;
  selectedId: unknown;
  importedYaml: unknown;
  selectedStocks: readonly unknown[];
  startDate: string;
  endDate: string;
  broker: unknown;
  initialCapital: number;
}): boolean {
  return Boolean(
    input.activeYaml &&
      (input.selectedId || input.importedYaml) &&
      input.selectedStocks.length > 0 &&
      input.startDate && input.endDate && input.startDate <= input.endDate &&
      input.broker &&
      isValidInitialCapital(input.initialCapital),
  );
}
