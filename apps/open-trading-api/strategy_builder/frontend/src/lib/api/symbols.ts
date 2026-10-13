/**
 * Symbols API
 * 
 * Stock Master File Management System
 */

import { apiGet, apiPost } from "./client";
import type {
  Symbol,
  SymbolSearchResponse,
  MasterStatus,
  CollectResult,
} from "@/types/symbols";

interface SymbolDetailResponse {
  status: string;
  data: Symbol | null;
  message?: string;
}

let symbolCatalogBootstrapPromise: Promise<boolean> | null = null;

function normalizeExchange(value?: string): "kospi" | "kosdaq" {
  return value?.toLowerCase() === "kosdaq" ? "kosdaq" : "kospi";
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
        : exchange === "kosdaq"
          ? "KOSDAQ"
          : "KOSPI",
  };
}

/**
 * 종목 검색
 * @param query 검색어 (종목코드 또는 종목명)
 * @param limit 최대 결과 수 (기본 20)
 * @param exchange 거래소 필터 (kospi, kosdaq)
 */
async function fetchSymbolSearch(
  query: string,
  limit: number,
  exchange?: "kospi" | "kosdaq",
): Promise<SymbolSearchResponse> {
  const params = new URLSearchParams({
    q: query,
    limit: limit.toString(),
  });
  if (exchange) {
    params.append("exchange", exchange);
  }
  const response = await apiGet<Record<string, unknown>>(
    `/api/symbols/search?${params}`,
  );
  const itemsRaw = Array.isArray(response.items)
    ? response.items
    : Array.isArray(response.symbols)
      ? response.symbols
      : [];

  return {
    query: typeof response.query === "string" ? response.query : query,
    total:
      typeof response.total === "number" ? response.total : itemsRaw.length,
    items: itemsRaw
      .filter(
        (item): item is Record<string, unknown> =>
          !!item && typeof item === "object",
      )
      .map(normalizeSymbol),
  };
}

async function ensureSymbolCatalogReady() {
  const status = await getMasterStatus();
  if (!status.needs_update && status.total_count > 10) {
    return true;
  }

  if (!symbolCatalogBootstrapPromise) {
    symbolCatalogBootstrapPromise = collectMasterFiles()
      .then((result) => result.success && result.total_count > 0)
      .catch(() => false)
      .finally(() => {
        symbolCatalogBootstrapPromise = null;
      });
  }

  return symbolCatalogBootstrapPromise;
}

export async function searchSymbols(
  query: string,
  limit: number = 20,
  exchange?: "kospi" | "kosdaq"
): Promise<SymbolSearchResponse> {
  const firstPass = await fetchSymbolSearch(query, limit, exchange);
  if (firstPass.items.length > 0 || !query.trim()) {
    return firstPass;
  }

  const bootstrapped = await ensureSymbolCatalogReady();
  if (!bootstrapped) {
    return firstPass;
  }

  return fetchSymbolSearch(query, limit, exchange);
}

/**
 * 종목코드로 종목 상세 정보 조회 (마스터파일 기반)
 */
export async function getSymbolByCode(code: string): Promise<Symbol | null> {
  try {
    const response = await apiGet<SymbolDetailResponse | Record<string, unknown>>(`/api/symbols/${code}`);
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
export async function getMasterStatus(): Promise<MasterStatus> {
  const response = await apiGet<Record<string, unknown>>("/api/symbols/status");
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

/**
 * 마스터파일 수집 (다운로드 및 저장)
 */
export async function collectMasterFiles(): Promise<CollectResult> {
  const response = await apiPost<Record<string, unknown>>("/api/symbols/collect");
  const total =
    typeof response.total_count === "number"
      ? response.total_count
      : typeof response.count === "number"
        ? response.count
        : 0;

  return {
    success:
      typeof response.success === "boolean"
        ? response.success
        : response.status === "success",
    kospi_count:
      typeof response.kospi_count === "number" ? response.kospi_count : 0,
    kosdaq_count:
      typeof response.kosdaq_count === "number" ? response.kosdaq_count : 0,
    total_count: total,
    errors: Array.isArray(response.errors)
      ? response.errors.filter((item): item is string => typeof item === "string")
      : [],
  };
}
