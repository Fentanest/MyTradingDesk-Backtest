import type { BacktestResult, MonthlyReturnRow, YearlyReturnRow } from "@/types/backtest";
import { formatCurrency as compactDeskCurrency } from "@/lib/markets/shared/desk-format";
import type { MarketId as Market } from "@/generated/frontend-shared/api/common-types";

export interface MarketMoneyOptions {
  /** USD 를 `$` 접두 대신 `1,234.00 USD` 접미로 표시한다. */
  suffix?: boolean;
  /** KRW 를 공용 압축 표기(`1.2억원`) 대신 전체 자리로 표시한다. */
  compact?: boolean;
  /** 값이 없거나 유한하지 않을 때 표기. */
  invalid?: string;
}

/** 시장 통화 표기: 국장 KRW 는 `원`, 미장 USD 는 `$`. 값이 없으면 "—". */
export function formatMarketMoney(
  value: number | null | undefined,
  market: Market,
  options: MarketMoneyOptions = {},
): string {
  if (typeof value !== "number" || !Number.isFinite(value)) return options.invalid ?? "—";
  if (market === "us") {
    if (options.suffix) {
      return `${value.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 })} USD`;
    }
    return `${value < 0 ? "-" : ""}$${Math.abs(value).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
  }
  if (options.compact) return `${compactDeskCurrency(value)}원`;
  return `${Math.round(value).toLocaleString("ko-KR")}원`;
}

export function resultMarket(result: Pick<BacktestResult, "assumptions"> | null | undefined): Market {
  return result?.assumptions?.market === "us" ? "us" : "kr";
}

/** 평균 보유기간: 청산 거래가 없으면(null/미제공) "—". */
export function formatAvgHolding(
  days: number | null | undefined,
  bars: number | null | undefined,
): string {
  const hasDays = typeof days === "number" && Number.isFinite(days);
  const hasBars = typeof bars === "number" && Number.isFinite(bars);
  if (!hasDays && !hasBars) return "—";
  const parts: string[] = [];
  if (hasDays) parts.push(`${days.toFixed(2)}일`);
  if (hasBars) parts.push(`${bars.toFixed(1)}봉`);
  return parts.join(" / ");
}

export function formatTradeHolding(days: number | null | undefined, bars: number | null | undefined): string {
  const hasDays = typeof days === "number" && Number.isFinite(days);
  const hasBars = typeof bars === "number" && Number.isFinite(bars);
  if (!hasDays && !hasBars) return "—";
  return [hasDays ? `${days.toFixed(2)}일` : null, hasBars ? `${bars.toLocaleString()}봉` : null]
    .filter(Boolean).join(" / ");
}

export interface HeatmapRow {
  year: number;
  /** 1~12월(인덱스 0~11). 데이터가 없는 월은 null. */
  months: Array<number | null>;
  yearly: number | null;
}

/** 연도 행 × 12개월 + 연간 합계. 결측 월·연도는 null 로 두어 화면에서 "—" 로 표시한다. */
export function buildHeatmapRows(
  monthly: readonly MonthlyReturnRow[] | undefined,
  yearly: readonly YearlyReturnRow[] | undefined,
): HeatmapRow[] {
  const rows = new Map<number, HeatmapRow>();
  const row = (year: number) => {
    let r = rows.get(year);
    if (!r) { r = { year, months: Array(12).fill(null), yearly: null }; rows.set(year, r); }
    return r;
  };
  for (const m of monthly ?? []) {
    if (m.month >= 1 && m.month <= 12 && Number.isFinite(m.return_pct)) row(m.year).months[m.month - 1] = m.return_pct;
  }
  for (const y of yearly ?? []) {
    if (Number.isFinite(y.return_pct)) row(y.year).yearly = y.return_pct;
  }
  return [...rows.values()].sort((a, b) => a.year - b.year);
}

export function formatHeatmapCell(value: number | null): string {
  return value === null ? "—" : `${value > 0 ? "+" : ""}${value.toFixed(2)}%`;
}
