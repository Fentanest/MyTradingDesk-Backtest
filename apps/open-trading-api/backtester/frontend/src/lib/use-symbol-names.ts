"use client";
/** 종목 코드 → 종목명(표시 전용). 「잘못된 봉 처리」와 같은 종목 검색(searchTargetSymbols)을 재사용하고 메모리에 캐시한다. 못 찾으면 코드만 쓴다. */
import { useEffect, useState } from "react";
import { searchTargetSymbols } from "@/lib/api/collection-targets";

const cache = new Map<string, string>(); // 빈 문자열 = 이름 없음
export type SymbolRef = { market: unknown; code: string };
const marketOf = (market: unknown): "kr" | "us" => String(market).toLowerCase().startsWith("us") ? "us" : "kr";
const keyOf = (ref: SymbolRef) => `${marketOf(ref.market)}:${ref.code}`;

export function useSymbolNames(refs: SymbolRef[]): (market: unknown, code: string) => string {
  const [, bump] = useState(0);
  const key = [...new Set(refs.filter(ref => ref.code && ref.code !== "undefined").map(keyOf))].filter(k => !cache.has(k)).sort().join(",");
  useEffect(() => {
    if (!key) return;
    let active = true;
    void Promise.all(key.split(",").map(async k => {
      const [market, code] = k.split(":");
      try { cache.set(k, (await searchTargetSymbols(market as "kr" | "us", code)).find(x => x.code.toUpperCase() === code.toUpperCase())?.name ?? ""); }
      catch { cache.set(k, ""); }
    })).then(() => { if (active) bump(n => n + 1); });
    return () => { active = false; };
  }, [key]);
  return (market, code) => cache.get(keyOf({ market, code })) ?? "";
}
