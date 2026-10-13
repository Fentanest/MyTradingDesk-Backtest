import { apiGet, apiPost, type ApiResponse, type ApiRequestOptions } from "./client";
import type { WatchlistEntrySeed } from "@/lib/subscribed-stocks";
import type { OverseasWatchlistEntry } from "@/lib/overseas-stocks";

export type RecordedTrendMarket = "domestic" | "overseas";
export type RecordedTrendSession = "integrated" | "regular" | "nxt";
/** `/trends/history`는 미장 세션별 파일도 읽는다. 국장 전용 타입과 섞지 않는다. */
export type RecordedTrendHistorySession =
  | RecordedTrendSession
  | "daytime"
  | "premarket"
  | "after";

export interface RecordedTrendPoint {
  timestamp: number;
  price: number;
}

export interface RecordedTrendSeries {
  market: RecordedTrendMarket;
  session?: RecordedTrendSession;
  symbol: string;
  name?: string;
  exchange?: string;
  date: string;
  updated_at?: string;
  points: RecordedTrendPoint[];
}

export interface RecordedTrendTodayData {
  market: RecordedTrendMarket;
  session?: RecordedTrendSession;
  date: string;
  series: RecordedTrendSeries[];
}

export interface RecordedTrendHistoryData {
  market: RecordedTrendMarket;
  session?: RecordedTrendSession;
  symbol: string;
  exchange?: string;
  selected_date?: string;
  dates: string[];
  series: RecordedTrendSeries | null;
}

export interface DomesticTrendWatchlistData {
  market: "domestic";
  configured: boolean;
  count: number;
  entries: WatchlistEntrySeed[];
}

export interface OverseasTrendWatchlistData {
  market: "overseas";
  configured: boolean;
  count: number;
  entries: OverseasWatchlistEntry[];
}

export async function getDomesticTrendWatchlist() {
  return apiGet<ApiResponse<DomesticTrendWatchlistData>>(
    "/api/markets/watchlists/domestic",
  );
}

export async function syncDomesticTrendWatchlist(entries: WatchlistEntrySeed[]) {
  return apiPost<ApiResponse<{ market: string; count: number }>>(
    "/api/markets/watchlists/domestic",
    {
      entries,
    },
  );
}

export async function syncOverseasTrendWatchlist(
  entries: OverseasWatchlistEntry[],
) {
  return apiPost<ApiResponse<{ market: string; count: number }>>(
    "/api/markets/watchlists/overseas",
    {
      entries,
    },
  );
}

export async function getOverseasTrendWatchlist(options?: ApiRequestOptions) {
  return apiGet<ApiResponse<OverseasTrendWatchlistData>>(
    "/api/markets/watchlists/overseas", options,
  );
}

export async function getRecordedTrendToday(
  market: RecordedTrendMarket,
  session?: RecordedTrendSession,
  symbols?: string[],
  /**
   * 종목당 **최근 N점**만 받는다. 생략하면 종전대로 전량(종목당 최대 2000점).
   * 64px 곡선 하나를 그리려고 미장 워치리스트 전량 1.2MB 를 30초마다 받던 것을
   * 막기 위한 파라미터다(규칙 7). 서버가 최신 쪽을 남기고 앞을 자른다.
   */
  points?: number,
) {
  const params = new URLSearchParams({ market });
  if (session) {
    params.set("session", session);
  }
  if (symbols && symbols.length > 0) {
    params.set("symbols", symbols.join(","));
  }
  if (points && points > 0) {
    params.set("points", String(points));
  }
  return apiGet<ApiResponse<RecordedTrendTodayData>>(
    `/api/markets/trends/today?${params.toString()}`,
  );
}

export async function getRecordedTrendHistory(params: {
  market: RecordedTrendMarket;
  symbol: string;
  session?: RecordedTrendHistorySession;
  exchange?: string;
  date?: string;
}) {
  const query = new URLSearchParams({
    market: params.market,
    symbol: params.symbol,
  });
  if (params.session) {
    query.set("session", params.session);
  }
  if (params.exchange) {
    query.set("exchange", params.exchange);
  }
  if (params.date) {
    query.set("date", params.date);
  }
  return apiGet<ApiResponse<RecordedTrendHistoryData>>(
    `/api/markets/trends/history?${query.toString()}`,
  );
}
