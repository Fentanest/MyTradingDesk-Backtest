/**
 * 구독목록(관심종목) 로컬 캐시 규약 — 국장/미장 공통 단일 출처.
 *
 * 구독목록은 게이트웨이 config **단독** 저장이 아니라 localStorage 캐시와의
 * **2원 저장**이다. `useWatchlist`/`useOverseasWatchlist` 는 마운트 때 remote 가
 * 비어 있으면(또는 remote 가 기본목록인데 캐시가 더 크면) 캐시를 복원한 뒤
 * 그 값을 서버로 되올린다. 그래서 **서버에만 쓰고 캐시를 갱신하지 않은 화면은
 * 다음 마운트에서 stale 캐시에 의해 조용히 되돌려진다** — 특히 "전부 삭제"가
 * 무효화된다.
 *
 * 따라서 구독목록을 저장하는 화면은 실서비스든 프리뷰든 **이 모듈의 키·이벤트
 * 이름만** 쓴다. 키/이벤트 문자열을 각자 재선언하면 한쪽만 바뀌었을 때
 * "저장은 됐는데 다른 탭이 모른다"가 되고, 그건 조용히 되돌아가는 회귀다.
 *
 * 이벤트는 2종을 함께 쓴다.
 * - `storage`(브라우저 기본): localStorage 쓰기가 **다른 탭**에 자동 전파된다.
 * - CustomEvent(여기서 dispatch): `storage` 가 오지 않는 **같은 문서** 안의
 *   다른 컴포넌트에 전파한다.
 * 두 UI(3000/3002/3003/3004)는 8080 단일 진입의 같은 origin 이라 localStorage 를
 * 공유한다 — 즉 한쪽에서 저장하면 열려 있는 다른 탭도 `storage` 로 즉시 받는다.
 */

import { normalizeDomesticStockCodeWithPrefix } from "@/lib/domestic-stock-code";
import type { WatchlistEntrySeed } from "@/lib/subscribed-stocks";
import {
  coerceOverseasWatchlistEntry,
  type OverseasWatchlistEntry,
} from "@/lib/overseas-stocks";

export const WATCHLIST_STORAGE_KEY = "subscribed-stocks:watchlist";
export const WATCHLIST_EVENT_NAME = "subscribed-stocks:watchlist-updated";
export const OVERSEAS_WATCHLIST_STORAGE_KEY = "overseas-stocks:watchlist";
export const OVERSEAS_WATCHLIST_EVENT_NAME = "overseas-stocks:watchlist-updated";

/** 국장 엔트리 정규화 — 코드는 `A`+6자리, 거래소는 kospi/kosdaq, 표시명은 KOSPI/KOSDAQ. */
export function normalizeWatchlistEntry(entry: WatchlistEntrySeed): WatchlistEntrySeed {
  const kosdaq = entry.exchange === "kosdaq";
  return {
    code: normalizeDomesticStockCodeWithPrefix(entry.code),
    name: entry.name.trim(),
    exchange: kosdaq ? "kosdaq" : "kospi",
    exchange_name: kosdaq ? "KOSDAQ" : "KOSPI",
  };
}

/** 국장 목록 정규화 — 빈 코드/이름 제거 + 코드 기준 선착순 중복 제거. */
export function normalizeWatchlistEntries(entries: WatchlistEntrySeed[]) {
  const seen = new Set<string>();
  return entries.reduce<WatchlistEntrySeed[]>((accumulator, entry) => {
    if (!entry?.code || !entry?.name) {
      return accumulator;
    }
    const normalized = normalizeWatchlistEntry(entry);
    if (!normalized.code || seen.has(normalized.code)) {
      return accumulator;
    }
    seen.add(normalized.code);
    accumulator.push(normalized);
    return accumulator;
  }, []);
}

/**
 * 미장 목록 정규화 — `coerceOverseasWatchlistEntry` 로 거래소/주간거래/실시간키까지
 * 복원한다. GET 응답이 symbol/name/exchange/sector 4필드만 주기 때문에 필요하다.
 */
export function normalizeOverseasWatchlistEntries(values: unknown[]) {
  const seen = new Set<string>();
  return values.reduce<OverseasWatchlistEntry[]>((accumulator, value) => {
    const entry = coerceOverseasWatchlistEntry(value);
    if (!entry || seen.has(entry.symbol)) {
      return accumulator;
    }
    seen.add(entry.symbol);
    accumulator.push(entry);
    return accumulator;
  }, []);
}

export function readCachedWatchlistEntries() {
  if (typeof window === "undefined") {
    return [] as WatchlistEntrySeed[];
  }

  try {
    const raw = window.localStorage.getItem(WATCHLIST_STORAGE_KEY);
    if (!raw) {
      return [] as WatchlistEntrySeed[];
    }
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) {
      return [] as WatchlistEntrySeed[];
    }
    return normalizeWatchlistEntries(
      parsed
        .filter((item): item is WatchlistEntrySeed => !!item && typeof item === "object")
        .map((item) => ({
          code: String(item.code ?? ""),
          name: String(item.name ?? ""),
          exchange: item.exchange === "kosdaq" ? "kosdaq" : "kospi",
          exchange_name: item.exchange_name === "KOSDAQ" ? "KOSDAQ" : "KOSPI",
        })),
    );
  } catch {
    return [] as WatchlistEntrySeed[];
  }
}

/** 국장 캐시 기록 + 같은 문서 구독자 통지. 서버 저장에 **성공한 뒤**에만 부른다. */
export function persistCachedWatchlistEntries(entries: WatchlistEntrySeed[]) {
  if (typeof window === "undefined") {
    return;
  }
  const nextEntries = normalizeWatchlistEntries(entries);
  window.localStorage.setItem(WATCHLIST_STORAGE_KEY, JSON.stringify(nextEntries));
  window.dispatchEvent(new CustomEvent(WATCHLIST_EVENT_NAME));
}

export function readCachedOverseasWatchlistEntries() {
  if (typeof window === "undefined") {
    return [] as OverseasWatchlistEntry[];
  }

  try {
    const raw = window.localStorage.getItem(OVERSEAS_WATCHLIST_STORAGE_KEY);
    if (!raw) {
      return [] as OverseasWatchlistEntry[];
    }
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) {
      return [] as OverseasWatchlistEntry[];
    }
    return normalizeOverseasWatchlistEntries(parsed);
  } catch {
    return [] as OverseasWatchlistEntry[];
  }
}

/** 미장 캐시 기록 + 같은 문서 구독자 통지. 서버 저장에 **성공한 뒤**에만 부른다. */
export function persistCachedOverseasWatchlistEntries(entries: OverseasWatchlistEntry[]) {
  if (typeof window === "undefined") {
    return;
  }
  const nextEntries = normalizeOverseasWatchlistEntries(entries);
  window.localStorage.setItem(
    OVERSEAS_WATCHLIST_STORAGE_KEY,
    JSON.stringify(nextEntries),
  );
  window.dispatchEvent(new CustomEvent(OVERSEAS_WATCHLIST_EVENT_NAME));
}
