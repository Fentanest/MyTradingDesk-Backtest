"use client";
/** 종목 코드 → 종목명(표시 전용). 「잘못된 봉 처리」와 같은 종목 검색(searchTargetSymbols)을 재사용하고 메모리에 캐시한다. 못 찾으면 코드만 쓴다.
 * 진행 중인 검색도 키별로 한 번만 보내고 결과를 모든 사용처에 알린다. */
import { useEffect, useState } from "react";
import { searchTargetSymbols } from "@/lib/api/collection-targets";

const cache = new Map<string, string>(); // 빈 문자열 = 이름 없음
const inflight = new Set<string>();
const listeners = new Set<() => void>();
export type SymbolRef = { market: unknown; code: string };
const marketOf = (market: unknown): "kr" | "us" => String(market).toLowerCase().startsWith("us") ? "us" : "kr";
const keyOf = (ref: SymbolRef) => `${marketOf(ref.market)}:${ref.code}`;

export function useSymbolNames(refs: SymbolRef[]): (market: unknown, code: string) => string {
  const [, bump] = useState(0);
  useEffect(() => {
    const listener = () => bump(n => n + 1);
    listeners.add(listener);
    return () => { listeners.delete(listener); };
  }, []);
  const key = [...new Set(refs.filter(ref => ref.code && ref.code !== "undefined").map(keyOf))].filter(k => !cache.has(k)).sort().join(",");
  useEffect(() => {
    for (const k of key ? key.split(",") : []) {
      if (inflight.has(k)) continue;
      inflight.add(k);
      const [market, code] = k.split(":");
      void searchTargetSymbols(market as "kr" | "us", code)
        .then(found => found.find(x => x.code.toUpperCase() === code.toUpperCase())?.name ?? "", () => "")
        .then(name => { cache.set(k, name); inflight.delete(k); listeners.forEach(fn => fn()); });
    }
  }, [key]);
  return (market, code) => cache.get(keyOf({ market, code })) ?? "";
}
