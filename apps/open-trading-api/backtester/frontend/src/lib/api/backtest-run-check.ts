import type { UsOrderWindow } from "@/types/backtest";

// 시장·거래소 입력 → 백테스트 요청 값. KR 은 거래소 선택값, US 는 고정 "us".
export function resolveBacktestVenue(market: "kr" | "us", venue: string): string {
  return market === "kr" ? venue : "us";
}

// 시장·거래소·미장 세션 → 백테스트 세션 코드(KR: J/NX/UN, US: 미장 세션).
export function resolveBacktestSession<U extends UsOrderWindow | undefined>(
  market: "kr" | "us",
  venue: string,
  usSession: U,
): U | "J" | "NX" | "UN" {
  if (market === "us") return usSession;
  return venue === "nxt" ? "NX" : venue === "unified" ? "UN" : "J";
}

/** 증권사 데이터 오류 영향 미리보기 질의. 미장은 선택한 세션 그대로, 전체 세션(undefined)이면 session 을 생략한다. */
export function buildGapPreviewParams(a: {
  market: "kr" | "us"; venue: string; usSession: UsOrderWindow | undefined;
  symbol: string; period: string; dateFrom: string; dateTo: string;
}): URLSearchParams {
  const session = a.market === "us" ? a.usSession : resolveBacktestSession(a.market, a.venue, "regular");
  return new URLSearchParams({
    market: a.market, venue: resolveBacktestVenue(a.market, a.venue), symbol: a.symbol,
    ...(session ? { session } : {}),
    period: a.period, date_from: a.dateFrom, date_to: a.dateTo,
  });
}
