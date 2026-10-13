"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  getOverseasTrendWatchlist,
  syncOverseasTrendWatchlist,
} from "@/lib/api/trend-recorder";
import {
  DEFAULT_OVERSEAS_WATCHLIST_ENTRIES,
  type OverseasWatchlistEntry,
} from "@/lib/overseas-stocks";
// 키·이벤트·정규화는 lib/watchlist-cache 단일 출처를 쓴다(국장과 같은 이유).
import {
  OVERSEAS_WATCHLIST_EVENT_NAME,
  OVERSEAS_WATCHLIST_STORAGE_KEY,
  normalizeOverseasWatchlistEntries as normalizeWatchlistEntries,
  persistCachedOverseasWatchlistEntries as persistCachedWatchlistEntries,
  readCachedOverseasWatchlistEntries as readCachedWatchlistEntries,
} from "@/lib/watchlist-cache";

function defaultWatchlistEntries() {
  return DEFAULT_OVERSEAS_WATCHLIST_ENTRIES;
}

function watchlistSignature(entries: OverseasWatchlistEntry[]) {
  return JSON.stringify(normalizeWatchlistEntries(entries));
}

function isDefaultWatchlistEntries(entries: OverseasWatchlistEntry[]) {
  return (
    watchlistSignature(entries) === watchlistSignature(defaultWatchlistEntries())
  );
}

export function useOverseasWatchlist() {
  const [entries, setEntries] = useState<OverseasWatchlistEntry[]>(
    defaultWatchlistEntries,
  );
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
        const response = await getOverseasTrendWatchlist();
        if (cancelled) {
          return;
        }
        const remoteEntries = normalizeWatchlistEntries(
          response.data?.entries ?? [],
        );
        const hasCachedEntries = cachedEntries.length > 0;
        const hasRemoteEntries = remoteEntries.length > 0;

        let nextEntries = remoteEntries;
        let shouldPromoteToRemote = false;

        if (!hasRemoteEntries) {
          if (hasCachedEntries && !isDefaultWatchlistEntries(cachedEntries)) {
            nextEntries = cachedEntries;
          } else {
            nextEntries = defaultWatchlistEntries();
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
          await syncOverseasTrendWatchlist(nextEntries);
          syncedSignatureRef.current = watchlistSignature(nextEntries);
        }
      } catch {
        if (cancelled) {
          return;
        }
        setEntries(
          cachedEntries.length > 0 ? cachedEntries : defaultWatchlistEntries(),
        );
      } finally {
        if (!cancelled) {
          setReady(true);
        }
      }
    };

    void sync();

    const handleStorage = (event: StorageEvent) => {
      if (event.key && event.key !== OVERSEAS_WATCHLIST_STORAGE_KEY) {
        return;
      }
      syncFromCache();
    };

    window.addEventListener("storage", handleStorage);
    window.addEventListener(
      OVERSEAS_WATCHLIST_EVENT_NAME,
      syncFromCache as EventListener,
    );
    return () => {
      cancelled = true;
      window.removeEventListener("storage", handleStorage);
      window.removeEventListener(
        OVERSEAS_WATCHLIST_EVENT_NAME,
        syncFromCache as EventListener,
      );
    };
  }, []);

  useEffect(() => {
    if (!ready) {
      return;
    }
    const payload = normalizeWatchlistEntries(entries);
    const signature = watchlistSignature(payload);
    if (syncedSignatureRef.current === signature) {
      return;
    }
    syncedSignatureRef.current = signature;
    void syncOverseasTrendWatchlist(payload).catch(() => {
      syncedSignatureRef.current = "";
    });
  }, [entries, ready]);

  const updateSymbols = useCallback(
    (updater: (current: OverseasWatchlistEntry[]) => OverseasWatchlistEntry[]) => {
      setEntries((current) => {
        const next = normalizeWatchlistEntries(updater(current));
        persistCachedWatchlistEntries(next);
        return next;
      });
    },
    [],
  );

  const addEntry = useCallback(
    (entry: OverseasWatchlistEntry) => {
      updateSymbols((current) => {
        const normalizedSymbol = entry.symbol.trim().toUpperCase();
        const filtered = current.filter((item) => item.symbol !== normalizedSymbol);
        return [...filtered, entry];
      });
    },
    [updateSymbols],
  );

  const removeSymbol = useCallback(
    (symbol: string) => {
      const normalizedSymbol = symbol.trim().toUpperCase();
      updateSymbols((current) =>
        current.filter((item) => item.symbol !== normalizedSymbol),
      );
    },
    [updateSymbols],
  );

  const resetDefaults = useCallback(() => {
    const nextEntries = defaultWatchlistEntries();
    setEntries(nextEntries);
    persistCachedWatchlistEntries(nextEntries);
  }, []);

  const containsSymbol = useCallback(
    (symbol: string) => {
      const normalizedSymbol = symbol.trim().toUpperCase();
      return entries.some((entry) => entry.symbol === normalizedSymbol);
    },
    [entries],
  );

  const symbols = useMemo(() => entries.map((entry) => entry.symbol), [entries]);

  return {
    entries,
    symbols,
    ready,
    addEntry,
    removeSymbol,
    resetDefaults,
    containsSymbol,
  };
}
