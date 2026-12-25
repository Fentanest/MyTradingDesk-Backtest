/**
 * Symbols API
 * 
 * Stock Master File Management System
 */

import { apiGet, apiPost } from "./client";
import { opsAuthHeaders, withOpsSession } from "./ops-session";
import type { Symbol, SymbolSearchResponse, MasterStatus } from "@/types/symbols";

import type { SymbolDetailResponse as SharedSymbolDetailResponse } from "@/generated/frontend-shared/api/symbol-types";

interface SymbolDetailResponse extends SharedSymbolDetailResponse<Symbol> {}

function normalizeExchange(value?: string): Symbol["exchange"] {
  const key = value?.toLowerCase() ?? "";
  return ({ kospi: "kospi", kosdaq: "kosdaq", nas: "nasdaq", nasd: "nasdaq", nasdaq: "nasdaq", nys: "nyse", nyse: "nyse", ams: "amex", amex: "amex" } as Record<string, Symbol["exchange"]>)[key] ?? "all";
}

function normalizeSymbol(raw: Record<string, unknown>): Symbol {
  const exchange = normalizeExchange(
    typeof raw.exchange === "string"
      ? raw.exchange
      : typeof raw.market === "string"
        ? raw.market
        : undefined
  );

  return {
    code: String(raw.code ?? ""),
    name: String(raw.name ?? ""),
    exchange,
    exchange_name:
      typeof raw.exchange_name === "string"
        ? raw.exchange_name
        : exchange === "all" ? "" : exchange.toUpperCase(),
  };
}

/**
 * 종목 검색
 * @param query 검색어 (종목코드 또는 종목명)
 * @param limit 최대 결과 수 (기본 20)
 * @param exchange 거래소 필터 (kospi, kosdaq)
 */
export async function searchSymbols(
  query: string,
  limit: number = 20,
  exchange?: Symbol["exchange"],
  market: "kr" | "us" = "kr"
): Promise<SymbolSearchResponse> {
  const params = new URLSearchParams({
    q: query,
    limit: limit.toString(),
    ...(market === "us" ? { market } : {}),
  });
  if (exchange) {
    params.append("exchange", exchange);
  }
  const response = await apiGet<Record<string, unknown>>(`/api/symbols/search?${params}`);
  const itemsRaw = Array.isArray(response.items)
    ? response.items
    : Array.isArray(response.symbols)
      ? response.symbols
      : [];

  return {
    query: typeof response.query === "string" ? response.query : query,
    total: typeof response.total === "number" ? response.total : itemsRaw.length,
    items: itemsRaw
      .filter((item): item is Record<string, unknown> => !!item && typeof item === "object")
      .map(normalizeSymbol),
  };
}

/**
 * 종목코드로 종목 상세 정보 조회 (마스터파일 기반)
 */
export async function getSymbolByCode(code: string, market: "kr" | "us" = "kr"): Promise<Symbol | null> {
  try {
    const response = await apiGet<SymbolDetailResponse | Record<string, unknown>>(`/api/symbols/${encodeURIComponent(code)}${market === "us" ? "?market=us" : ""}`);
    if ("data" in response && response.data && typeof response.data === "object") {
      return normalizeSymbol(response.data as Record<string, unknown>);
    }
    if ("code" in response && "name" in response) {
      return normalizeSymbol(response as Record<string, unknown>);
    }
    return null;
  } catch {
    return null;
  }
}

/**
 * 마스터파일 상태 조회
 */
export async function getMasterStatus(market: "kr" | "us" = "kr"): Promise<MasterStatus> {
  const response = await apiGet<Record<string, unknown>>(`/api/symbols/status${market === "us" ? "?market=us" : ""}`);
  const total =
    typeof response.total_count === "number"
      ? response.total_count
      : typeof response.total === "number"
        ? response.total
        : 0;
  const updated =
    typeof response.kospi_updated === "string"
      ? response.kospi_updated
      : typeof response.updated_at === "string"
        ? response.updated_at
        : null;

  return {
    kospi_count:
      typeof response.kospi_count === "number"
        ? response.kospi_count
        : total,
    kosdaq_count:
      typeof response.kosdaq_count === "number"
        ? response.kosdaq_count
        : 0,
    total_count: total,
    kospi_updated: updated,
    kosdaq_updated:
      typeof response.kosdaq_updated === "string" ? response.kosdaq_updated : updated,
    needs_update:
      typeof response.needs_update === "boolean"
        ? response.needs_update
        : response.loaded === false,
  };
}

export type MasterCollectionResult = {
  success: boolean;
  total_count: number;
  updated_at?: string;
  checked_at?: string;
  errors: string[];
};

export function collectSymbolMaster(
  market: "kr" | "us",
  token: string = "",
  body: { scope: { asset: string }; idempotency_key: string; challenge_id: string },
): Promise<MasterCollectionResult> {
  return withOpsSession(
    () => apiPost<MasterCollectionResult>(
      market === "kr" ? "/api/symbols/collect" : "/api/us-symbols/collect",
      body,
      { headers: opsAuthHeaders(token) },
    ),
    token,
  );
}
