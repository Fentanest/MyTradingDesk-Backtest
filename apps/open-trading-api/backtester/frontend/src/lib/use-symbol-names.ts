"use client";
/** 종목 코드 → 종목명(표시 전용). 시장별 단일 종목 조회를 재사용하고 메모리에 캐시한다. 못 찾으면 코드만 쓴다.
 * 진행 중인 검색도 키별로 한 번만 보내고 결과를 모든 사용처에 알린다. */
import { useEffect, useState } from "react";
import { getSymbolByCode } from "@/lib/api/symbols";
import { indexName } from "@/lib/api/ingestion-display";
import { createSymbolNameStores, fetchSymbolNameOnce } from "@/lib/api/symbol-names-cache";
import { createListenerHub } from "@/generated/frontend-shared/utils/listener-hub";

const stores = createSymbolNameStores(); // cache 빈 문자열 = 이름 없음. 오류는 캐시하지 않는다.
const { cache } = stores;
const listeners = createListenerHub();
export type SymbolRef = { market: unknown; code: string; asset?: unknown };
const marketOf = (market: unknown): "kr" | "us" => String(market).toLowerCase().startsWith("us") ? "us" : "kr";

export function symbolLookupKey({ market, code, asset }: SymbolRef): string | undefined {
  // Incremental collection checkpoints use "equity" for either market.
  if (asset !== undefined && asset !== "equity" && !String(asset).startsWith("equity_")) return undefined;
  if (!code || code === "undefined") return undefined;
  return `${marketOf(market)}:${code}`;
}

export function useSymbolNames(refs: SymbolRef[]): (market: unknown, code: string, asset?: unknown) => string {
  const [, bump] = useState(0);
  useEffect(() => {
    const listener = () => bump(n => n + 1);
    return listeners.subscribe(listener);
  }, []);
  const key = [...new Set(refs.map(symbolLookupKey))]
    .filter(k => k !== undefined && !cache.has(k))
    .sort()
    .join(",");
  useEffect(() => {
    for (const k of key ? key.split(",") : []) {
      const [market, code] = k.split(":");
      void fetchSymbolNameOnce(k, async () => (await getSymbolByCode(code, market as "kr" | "us"))?.name, stores, Date.now())
        .then(changed => { if (changed) listeners.notify(); });
    }
  }, [key]);
  return (market, code, asset) => {
    const lookup = symbolLookupKey({ market, code, asset });
    return lookup === undefined ? indexName(asset, code) : cache.get(lookup) ?? "";
  };
}
