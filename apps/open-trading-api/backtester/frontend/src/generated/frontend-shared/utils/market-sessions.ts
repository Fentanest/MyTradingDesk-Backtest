/**
 * Canonical market-session and chart-axis labels shared by WTS and BT.
 *
 * Compact desk labels and formal operator/backtest labels intentionally differ
 * for Korean venues (J/NX/UN); keep both variants explicit so UI copy stays
 * byte-identical during unification.
 */
export type UsSessionWindow = "daytime" | "premarket" | "regular" | "after";
export type KrSessionAxis = "J" | "NX" | "UN";
export type MarketSessionAxis = KrSessionAxis | UsSessionWindow;
export type SessionLabelVariant = "compact" | "formal";

export const US_SESSION_LABELS: Record<UsSessionWindow, string> = {
  daytime: "주간거래",
  premarket: "프리마켓",
  regular: "정규장",
  after: "애프터마켓",
};

/** Desk chart/series axis labels (WTS DeskChartPanel, series-empty). */
export const MARKET_SESSION_AXIS_LABELS: Record<MarketSessionAxis, string> = {
  J: "KRX 정규장",
  NX: "NXT",
  UN: "통합(KRX+NXT)",
  daytime: "주간거래",
  premarket: "프리마켓",
  regular: "정규장",
  after: "애프터마켓",
};

/** Operator/backtest formal session labels (BT bad-rows panel, backtest page). */
export const MARKET_SESSION_FORMAL_LABELS: Record<MarketSessionAxis, string> = {
  J: "한국거래소",
  NX: "넥스트레이드",
  UN: "통합",
  daytime: "주간거래",
  premarket: "프리마켓",
  regular: "정규장",
  after: "애프터마켓",
};

/** "last observation" labels for secondary US/KR quote observations. */
export const SECONDARY_SESSION_LABELS: Partial<Record<MarketSessionAxis, string>> = {
  after: "애프터 마지막",
  premarket: "프리마켓 마지막",
  daytime: "주간 마지막",
  regular: "정규장 마지막",
};

export function isUsSessionWindow(value: unknown): value is UsSessionWindow {
  return (
    value === "daytime" ||
    value === "premarket" ||
    value === "regular" ||
    value === "after"
  );
}

export function sessionAxisLabel(
  session: string | null | undefined,
  variant: SessionLabelVariant = "compact",
): string | undefined {
  if (!session) return undefined;
  const labels: Record<string, string> =
    variant === "formal" ? MARKET_SESSION_FORMAL_LABELS : MARKET_SESSION_AXIS_LABELS;
  return labels[session];
}

export function formatSessionLabel(
  session: string | null | undefined,
  options: { variant?: SessionLabelVariant; fallback?: string } = {},
): string | undefined {
  const label = sessionAxisLabel(session, options.variant);
  if (label !== undefined) return label;
  return options.fallback ?? (session || undefined);
}

export function usSessionLabel(
  session: string | null | undefined,
): string | undefined {
  if (!session) return undefined;
  return (US_SESSION_LABELS as Record<string, string>)[session];
}

export function secondarySessionLabel(
  axis: string | null | undefined,
): string | undefined {
  if (!axis) return undefined;
  return (SECONDARY_SESSION_LABELS as Record<string, string>)[axis];
}
