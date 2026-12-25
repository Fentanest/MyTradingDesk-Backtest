export type CanonicalStrategyTimeframe = "1m" | "3m" | "5m" | "10m" | "15m" | "30m" | "60m" | "120m" | "240m" | "1d" | "1w" | "1mo" | "1y";

export const STRATEGY_TIMEFRAME_OPTIONS: ReadonlyArray<{
  value: CanonicalStrategyTimeframe;
  label: string;
}> = [
  { value: "1m", label: "1분봉" },
  { value: "3m", label: "3분봉" },
  { value: "5m", label: "5분봉" },
  { value: "10m", label: "10분봉" },
  { value: "15m", label: "15분봉" },
  { value: "30m", label: "30분봉" },
  { value: "60m", label: "60분봉" },
  { value: "120m", label: "120분봉" },
  { value: "240m", label: "240분봉" },
  { value: "1d", label: "일봉" },
  { value: "1w", label: "주봉" },
  { value: "1mo", label: "월봉" },
  { value: "1y", label: "연봉" },
] as const;

export type MinuteStrategyTimeframe =
  | "1m"
  | "3m"
  | "5m"
  | "10m"
  | "15m"
  | "30m"
  | "60m"
  | "120m"
  | "240m";

export const MINUTE_STRATEGY_TIMEFRAMES: readonly MinuteStrategyTimeframe[] =
  STRATEGY_TIMEFRAME_OPTIONS.map((option) => option.value).filter(
    (value): value is MinuteStrategyTimeframe => value.endsWith("m"),
  );

const MINUTE_INTERVAL_PATTERN = /^(\d+)m$/i;

/** Parse a minute-bar token like `"15m"` into a positive integer minute count. */
export function parseMinuteInterval(value?: string | null): number | null {
  if (!value) return null;
  const match = MINUTE_INTERVAL_PATTERN.exec(value);
  if (!match) return null;
  const minutes = Number.parseInt(match[1], 10);
  return Number.isSafeInteger(minutes) && minutes > 0 ? minutes : null;
}

export function normalizeStrategyTimeframe(
  value?: string | null,
): CanonicalStrategyTimeframe {
  const trimmed = value?.trim();
  if (!trimmed) {
    return "1d";
  }
  if (trimmed === "D" || trimmed === "d") {
    return "1d";
  }
  if (trimmed === "W" || trimmed === "w") {
    return "1w";
  }
  if (trimmed === "M") {
    return "1mo";
  }
  if (trimmed === "Y" || trimmed === "y") {
    return "1y";
  }
  const normalized = trimmed.toLowerCase();
  switch (normalized) {
    case "minute":
    case "intraday":
    case "min":
    case "1m":
      return "1m";
    case "3m":
    case "5m":
    case "10m":
    case "15m":
    case "30m":
    case "120m":
    case "240m":
      return normalized;
    case "60m":
    case "1h":
      return "60m";
    case "daily":
    case "day":
    case "1d":
      return "1d";
    case "weekly":
    case "week":
    case "1w":
      return "1w";
    case "monthly":
    case "month":
    case "mo":
    case "1mo":
      return "1mo";
    case "yearly":
    case "year":
    case "1y":
      return "1y";
    default:
      return "1d";
  }
}

export function isMinuteStrategyTimeframe(value?: string | null): boolean {
  return normalizeStrategyTimeframe(value).endsWith("m");
}

/** 분봉 여부 판별 — `isMinuteStrategyTimeframe` 과 동일 규약의 별칭. */
export function isMinuteTimeframe(value?: string | null): boolean {
  return isMinuteStrategyTimeframe(value);
}

export function strategyTimeframeLabel(value?: string | null): string {
  const normalized = normalizeStrategyTimeframe(value);
  return (
    STRATEGY_TIMEFRAME_OPTIONS.find((option) => option.value === normalized)?.label ??
    "일봉"
  );
}
