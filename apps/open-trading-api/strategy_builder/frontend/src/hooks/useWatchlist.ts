"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  getDomesticTrendWatchlist,
  syncDomesticTrendWatchlist,
} from "@/lib/api/trend-recorder";
import type { Symbol } from "@/types/symbols";
import {
  DEFAULT_WATCHLIST_ENTRIES,
  buildSubscribedStockFromEntry,
  type WatchlistEntrySeed,
} from "@/lib/subscribed-stocks";
import {
  normalizeDomesticStockCodeWithPrefix,
} from "@/lib/domestic-stock-code";
// 키·이벤트·정규화는 lib/watchlist-cache 단일 출처를 쓴다. 여기서 재선언하면
// 같은 목록을 저장하는 다른 화면과 규약이 갈리지 않게 공용 저장 계약을 유지한다.
import {
  WATCHLIST_EVENT_NAME,
  WATCHLIST_STORAGE_KEY,
  normalizeWatchlistEntries as normalizeEntries,
  normalizeWatchlistEntry as normalizeEntry,
  persistCachedWatchlistEntries,
  readCachedWatchlistEntries,
} from "@/lib/watchlist-cache";

function watchlistSignature(entries: WatchlistEntrySeed[]) {
  return JSON.stringify(normalizeEntries(entries));
}

function isDefaultWatchlistEntries(entries: WatchlistEntrySeed[]) {
  return (
    watchlistSignature(entries) === watchlistSignature(DEFAULT_WATCHLIST_ENTRIES)
  );
}

export function useWatchlist() {
  const [entries, setEntries] = useState<WatchlistEntrySeed[]>(() => DEFAULT_WATCHLIST_ENTRIES);
  const [ready, setReady] = useState(false);
  const syncedSignatureRef = useRef("");

  useEffect(() => {
    let cancelled = false;

    const syncFromCache = () => {
      const cachedEntries = readCachedWatchlistEntries();
      if (cachedEntries.length > 0) {
        setEntries(cachedEntries);
      }
    };

    const sync = async () => {
      const cachedEntries = readCachedWatchlistEntries();
      try {
        const response = await getDomesticTrendWatchlist();
        if (cancelled) {
          return;
        }
        const remoteEntries = normalizeEntries(response.data?.entries ?? []);
        const hasCachedEntries = cachedEntries.length > 0;
        const hasRemoteEntries = remoteEntries.length > 0;

        let nextEntries = remoteEntries;
        let shouldPromoteToRemote = false;

        if (!hasRemoteEntries) {
          if (hasCachedEntries && !isDefaultWatchlistEntries(cachedEntries)) {
            nextEntries = cachedEntries;
          } else {
            nextEntries = DEFAULT_WATCHLIST_ENTRIES;
          }
          shouldPromoteToRemote = true;
        } else if (
          hasCachedEntries &&
          cachedEntries.length > remoteEntries.length &&
          isDefaultWatchlistEntries(remoteEntries) &&
          !isDefaultWatchlistEntries(cachedEntries)
        ) {
          nextEntries = cachedEntries;
          shouldPromoteToRemote = true;
        }

        persistCachedWatchlistEntries(nextEntries);
        setEntries(nextEntries);
        if (shouldPromoteToRemote) {
          await syncDomesticTrendWatchlist(nextEntries);
          syncedSignatureRef.current = watchlistSignature(nextEntries);
        }
      } catch {
        if (cancelled) {
          return;
        }
        setEntries(
          cachedEntries.length > 0 ? cachedEntries : DEFAULT_WATCHLIST_ENTRIES,
        );
      } finally {
        if (!cancelled) {
          setReady(true);
        }
      }
    };

    void sync();

    const handleStorage = (event: StorageEvent) => {
      if (event.key && event.key !== WATCHLIST_STORAGE_KEY) {
        return;
      }
      syncFromCache();
    };

    window.addEventListener("storage", handleStorage);
    window.addEventListener(
      WATCHLIST_EVENT_NAME,
      syncFromCache as EventListener,
    );
    return () => {
      cancelled = true;
      window.removeEventListener("storage", handleStorage);
      window.removeEventListener(
        WATCHLIST_EVENT_NAME,
        syncFromCache as EventListener,
      );
    };
  }, []);

  useEffect(() => {
    if (!ready) {
      return;
    }
    const signature = watchlistSignature(entries);
    if (syncedSignatureRef.current === signature) {
      return;
    }
    syncedSignatureRef.current = signature;
    void syncDomesticTrendWatchlist(entries).catch(() => {
      syncedSignatureRef.current = "";
    });
  }, [entries, ready]);

  const updateEntries = useCallback((updater: (current: WatchlistEntrySeed[]) => WatchlistEntrySeed[]) => {
    setEntries((current) => {
      const next = normalizeEntries(updater(current));
      persistCachedWatchlistEntries(next);
      return next;
    });
  }, []);

  const addSymbol = useCallback((symbol: Symbol) => {
    updateEntries((current) => {
      const code = normalizeDomesticStockCodeWithPrefix(symbol.code);
      if (!code) {
        return current;
      }
      if (current.some((entry) => entry.code === code)) {
        return current;
      }
      return [
        ...current,
        normalizeEntry({
          code,
          name: symbol.name,
          exchange: symbol.exchange,
          exchange_name: symbol.exchange_name,
        }),
      ];
    });
  }, [updateEntries]);

  const removeSymbol = useCallback((code: string) => {
    const normalizedCode = normalizeDomesticStockCodeWithPrefix(code);
    updateEntries((current) => current.filter((entry) => entry.code !== normalizedCode));
  }, [updateEntries]);

  const resetDefaults = useCallback(() => {
    setEntries(DEFAULT_WATCHLIST_ENTRIES);
    persistCachedWatchlistEntries(DEFAULT_WATCHLIST_ENTRIES);
  }, []);

  const containsCode = useCallback((code: string) => {
    const normalizedCode = normalizeDomesticStockCodeWithPrefix(code);
    return entries.some((entry) => entry.code === normalizedCode);
  }, [entries]);

  const stocks = useMemo(
    () => entries.map((entry, index) => buildSubscribedStockFromEntry(entry, index)),
    [entries],
  );

  return {
    entries,
    stocks,
    ready,
    addSymbol,
    removeSymbol,
    resetDefaults,
    containsCode,
  };
}
