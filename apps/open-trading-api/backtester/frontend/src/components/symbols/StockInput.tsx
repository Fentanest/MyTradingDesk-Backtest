"use client";

import { useState, useCallback, useEffect, useRef } from "react";
import { X, Search, Loader2, AlertTriangle } from "@/generated/frontend-shared/ui/icons";
import {
  searchSymbols,
  getSymbolByCode,
  getMasterStatus,
} from "@/lib/api/symbols";
import {
  listBacktesterWorkspaceStocks,
  syncBacktesterWorkspaceStocks,
} from "@/lib/api/workspace-state";
import { searchTargetSymbols } from "@/lib/api/collection-targets";
type Symbol = { code: string; name: string; exchange_name?: string };
const validCode = (code: string, market: "kr" | "us") => market === "kr" ? /^[A-Z0-9]{6}$/.test(code) : /^[A-Z][A-Z0-9.-]{0,15}$/.test(code);

const STORAGE_KEY = "kis_backtester_stocks";
const LEGACY_STORAGE_KEY = "kis_backtest_stocks";

interface StockWithName {
  code: string;
  name: string;
}

interface StockInputProps {
  market: "kr" | "us";
  stocks: string[];
  onChange: (stocks: string[]) => void;
}

// 빠른 선택용 코드 목록 (이름은 마스터파일에서 조회)
const POPULAR_CODES = [
  "005930",
  "000660",
  "035720",
  "005380",
  "051910",
  "035420",
];

function mergeStockEntries(
  primary: StockWithName[],
  secondary: StockWithName[],
): StockWithName[] {
  const merged = new Map<string, StockWithName>();
  for (const source of [primary, secondary]) {
    for (const entry of source) {
      const code = entry.code.trim();
      if (!code) continue;
      const name = entry.name.trim();
      const existing = merged.get(code);
      if (!existing) {
        merged.set(code, { code, name });
      } else if (!existing.name && name) {
        merged.set(code, { code, name });
      }
    }
  }
  return Array.from(merged.values());
}

function readCachedStocks(): StockWithName[] {
  if (typeof window === "undefined") {
    return [];
  }
  try {
    const raw =
      localStorage.getItem(STORAGE_KEY) ??
      localStorage.getItem(LEGACY_STORAGE_KEY);
    if (!raw) {
      return [];
    }
    const parsed = JSON.parse(raw) as StockWithName[];
    return Array.isArray(parsed) ? mergeStockEntries(parsed, []) : [];
  } catch {
    return [];
  }
}

function persistCachedStocks(entries: StockWithName[]) {
  if (typeof window === "undefined") {
    return;
  }
  if (entries.length === 0) {
    localStorage.removeItem(STORAGE_KEY);
    localStorage.removeItem(LEGACY_STORAGE_KEY);
    return;
  }
  localStorage.setItem(STORAGE_KEY, JSON.stringify(entries));
  localStorage.removeItem(LEGACY_STORAGE_KEY);
}

export function StockInput({ stocks, onChange, market }: StockInputProps) {
  const stocksRef = useRef(stocks);
  stocksRef.current = stocks;
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<Symbol[]>([]);
  const [isOpen, setIsOpen] = useState(false);
  const [isLoading, setIsLoading] = useState(false);
  const [highlightIndex, setHighlightIndex] = useState(-1);
  const [stockNames, setStockNames] = useState<Record<string, string>>({});
  const [popularStocks, setPopularStocks] = useState<StockWithName[]>([]);
  const [needsCollection, setNeedsCollection] = useState(false);
  const [searchNotice, setSearchNotice] = useState("");
  const searchSequence = useRef(0);

  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const isInitialLoadRef = useRef(true);

  // 마스터파일에서 종목명 조회 (코드 → 이름)
  const resolveStockName = useCallback(
    async (code: string): Promise<string | null> => {
      try {
        const symbol = market === "us"
          ? (await searchTargetSymbols("us", code)).find(item => item.code === code)
          : await getSymbolByCode(code);
        return symbol?.name ?? null;
      } catch {
        return null;
      }
    },
    [market],
  );

  // 여러 종목 이름 일괄 조회
  const resolveMultipleNames = useCallback(
    async (codes: string[]) => {
      const resolved: Record<string, string> = {};
      // 순차 호출 (rate limit 준수)
      for (const code of codes) {
        const name = await resolveStockName(code);
        if (name) {
          resolved[code] = name;
        }
      }
      return resolved;
    },
    [resolveStockName],
  );

  // 마스터파일 수집 여부 확인 (마운트 + 수집 완료 이벤트 시)
  useEffect(() => {
    if (market === "us") return;
    const check = () =>
      getMasterStatus()
        .then((s) => setNeedsCollection(s.needs_update))
        .catch(() => {});
    check();
    window.addEventListener("symbols-collected", check);
    return () => window.removeEventListener("symbols-collected", check);
  }, [market]);

  // 빠른 선택 종목 로드 (마스터파일에서 개별 조회)
  useEffect(() => {
    let cancelled = false;
    async function loadPopular() {
      try {
        const resolved: StockWithName[] = [];
        for (const code of market === "kr" ? POPULAR_CODES : []) {
          if (cancelled) return;
          const name = await resolveStockName(code);
          if (name) resolved.push({ code, name });
        }
        if (!cancelled) setPopularStocks(resolved);
      } catch {
        // 마스터파일 미수집 시 빈 배열 유지
      }
    }
    loadPopular();
    return () => {
      cancelled = true;
    };
  }, [market, resolveStockName]);

  // Load saved stocks from volume-backed workspace state with legacy browser migration
  useEffect(() => {
    let cancelled = false;
    async function loadSavedStocks() {
      const cached = readCachedStocks();
      let mergedEntries = cached;
      try {
        const remote = await listBacktesterWorkspaceStocks();
        mergedEntries = mergeStockEntries(remote.entries || [], cached);
        if (
          JSON.stringify(remote.entries || []) !== JSON.stringify(mergedEntries)
        ) {
          const synced = await syncBacktesterWorkspaceStocks(mergedEntries);
          mergedEntries = mergeStockEntries(synced.entries || [], []);
        }
      } catch {
        mergedEntries = cached;
      }

      if (cancelled) return;

      persistCachedStocks(mergedEntries);
      mergedEntries = mergedEntries.filter(stock => validCode(stock.code, market));
      if (mergedEntries.length > 0) {
        const codes = mergedEntries.map((stock) => stock.code);
        const names = mergedEntries.reduce(
          (acc, stock) => {
            if (stock.name && stock.name !== stock.code) {
              acc[stock.code] = stock.name;
            }
            return acc;
          },
          {} as Record<string, string>,
        );
        if (stocksRef.current.length === 0) onChange(codes);
        setStockNames(names);


        const missingNameCodes = codes.filter((code) => !names[code]);
        if (missingNameCodes.length > 0) {
          resolveMultipleNames(missingNameCodes).then((resolved) => {
            if (!cancelled && Object.keys(resolved).length > 0) {
              setStockNames((prev) => ({ ...prev, ...resolved }));
            }
          });
        }
      }

      requestAnimationFrame(() => {
        if (!cancelled) {
          isInitialLoadRef.current = false;
        }
      });
    }

    loadSavedStocks();
    return () => {
      cancelled = true;
    };
  }, [market, onChange, resolveMultipleNames]);

  // Save to volume-backed workspace state when stocks change (초기 로드 시 skip)
  useEffect(() => {
    if (isInitialLoadRef.current) return;
    const stocksToSave: StockWithName[] = stocks.map((code) => ({
      code,
      name: stockNames[code] || "",
    }));
    const merged = mergeStockEntries(stocksToSave, readCachedStocks().filter(stock => !validCode(stock.code, market)));
    persistCachedStocks(merged);
    syncBacktesterWorkspaceStocks(merged).catch(() => {
      // Keep local cache as a fallback when the API is temporarily unavailable.
    });
  }, [stocks, stockNames, market]);

  // Invalidate in-flight responses as soon as the query changes.
  useEffect(() => {
    const sequence = ++searchSequence.current;
    setResults([]); setSearchNotice(""); setIsOpen(false);
    if (!query.trim()) { setIsLoading(false); return; }
    setIsLoading(true);
    const timer = setTimeout(async () => {
      try {
        const items = market === "us" ? await searchTargetSymbols(market, query.trim()) : (await searchSymbols(query.trim(), 8)).items;
        if (sequence !== searchSequence.current) return;
        setResults(items); setIsOpen(true); setHighlightIndex(-1);
        setSearchNotice(items.length ? "" : "검색 결과가 없습니다. 종목명이나 코드를 확인해 주세요.");
        if (items.length) setNeedsCollection(false);
      } catch {
        if (sequence === searchSequence.current) setSearchNotice("종목을 검색하지 못했습니다. 잠시 후 다시 시도해 주세요.");
      } finally {
        if (sequence === searchSequence.current) setIsLoading(false);
      }
    }, 200);
    return () => { clearTimeout(timer); searchSequence.current++; };
  }, [query, market]);

  // Close on click outside
  useEffect(() => {
    const handleClickOutside = (event: MouseEvent) => {
      if (
        listRef.current &&
        !listRef.current.contains(event.target as Node) &&
        inputRef.current &&
        !inputRef.current.contains(event.target as Node)
      ) {
        setIsOpen(false);
      }
    };

    document.addEventListener("mousedown", handleClickOutside);
    return () => document.removeEventListener("mousedown", handleClickOutside);
  }, []);

  const handleSelect = useCallback(
    (symbol: Symbol) => {
      if (!stocks.includes(symbol.code)) {
        onChange([...stocks, symbol.code]);
        setStockNames((prev) => ({
          ...prev,
          [symbol.code]: symbol.name,
        }));
      }
      setQuery("");
      setResults([]);
      setIsOpen(false);
    },
    [stocks, onChange],
  );

  const addStockByCode = useCallback(
    async (code: string, name?: string) => {
      const trimmed = code.trim().toUpperCase();
      if (
        validCode(trimmed, market) &&
        !stocks.includes(trimmed)
      ) {
        onChange([...stocks, trimmed]);
        if (name) {
          setStockNames((prev) => ({
            ...prev,
            [trimmed]: name,
          }));
        } else {
          // 이름 없으면 마스터파일에서 조회
          const resolved = await resolveStockName(trimmed);
          if (resolved) {
            setStockNames((prev) => ({
              ...prev,
              [trimmed]: resolved,
            }));
          }
        }
        setQuery("");
      }
    },
    [stocks, onChange, resolveStockName, market],
  );

  const removeStock = useCallback(
    (code: string) => {
      onChange(stocks.filter((s) => s !== code));
      setStockNames((prev) => {
        const updated = { ...prev };
        delete updated[code];
        return updated;
      });
    },
    [stocks, onChange],
  );

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (isOpen && results.length > 0) {
      switch (e.key) {
        case "ArrowDown":
          e.preventDefault();
          setHighlightIndex((prev) => Math.min(prev + 1, results.length - 1));
          break;
        case "ArrowUp":
          e.preventDefault();
          setHighlightIndex((prev) => Math.max(prev - 1, 0));
          break;
        case "Enter":
          e.preventDefault();
          if (highlightIndex >= 0 && highlightIndex < results.length) {
            handleSelect(results[highlightIndex]);
          } else if (validCode(query.trim().toUpperCase(), market)) {
            addStockByCode(query);
          }
          break;
        case "Escape":
          setIsOpen(false);
          break;
      }
    } else if (e.key === "Enter" && validCode(query.trim().toUpperCase(), market)) {
      e.preventDefault();
      addStockByCode(query);
    }
  };

  const handlePaste = useCallback(
    (e: React.ClipboardEvent) => {
      e.preventDefault();
      const pastedText = e.clipboardData.getData("text");
      const codes = pastedText
        .split(/[,\s]+/)
        .map((c) => c.trim().toUpperCase())
        .filter((c) => validCode(c, market));
      const newCodes = codes.filter((c) => !stocks.includes(c));
      if (newCodes.length === 0) return;

      const uniqueCodes = [...new Set([...stocks, ...newCodes])];
      onChange(uniqueCodes);

      // 붙여넣기한 종목 이름 조회
      resolveMultipleNames(newCodes).then((resolved) => {
        if (Object.keys(resolved).length > 0) {
          setStockNames((prev) => ({ ...prev, ...resolved }));
        }
      });
    },
    [stocks, onChange, resolveMultipleNames, market],
  );

  const getStockName = (code: string): string => {
    return stockNames[code] || "";
  };

  return (
    <div className="ds-stack ds-backtest-stock-input">
      <label className="ds-label">종목 검색</label>

      {/* 마스터파일 미수집 안내 */}
      {needsCollection && (
        <div className="ds-backtest-alert ds-backtest-alert--warning ds-data-md">
          <AlertTriangle className="ds-icon ds-icon--sm" />
          종목 데이터가 없습니다. 캔들 관리 화면에서 「국내 주식 종목 목록 갱신」을 실행해 주세요.
        </div>
      )}

      {/* Search Input with Autocomplete */}
      <div className="ds-backtest-stock-search">
        <div className="ds-backtest-stock-search-field">
          <Search className="ds-icon ds-icon--sm" />
          <input
            data-testid="backtest-stock-search-input"
            aria-label="종목 검색"
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={handleKeyDown}
            onPaste={handlePaste}
            onFocus={() => query && results.length > 0 && setIsOpen(true)}
            placeholder={market === "us" ? "종목명 또는 코드 검색 (예: Apple, AAPL)" : "종목명 또는 코드 검색 (예: 삼성전자, 005930)"}
            className="ds-input"
          />
          {query && !isLoading && (
            <button
              onClick={() => {
                setQuery("");
                setResults([]);
                setIsOpen(false);
              }}
              className="ds-icon-btn ds-backtest-stock-clear"
              aria-label="검색어 지우기"
            >
              <X className="ds-icon ds-icon--sm" />
            </button>
          )}
          {isLoading && (
            <div className="ds-backtest-stock-clear">
              <Loader2 className="ds-icon ds-icon--sm ds-backtest-spin" />
            </div>
          )}
        </div>

        {/* Dropdown Results */}
        {isOpen && results.length > 0 && (
          <div ref={listRef} className="ds-backtest-stock-results">
            {results.map((symbol, index) => (
              <button
                key={symbol.code}
                onClick={() => handleSelect(symbol)}
                className={`ds-backtest-stock-result ${index === highlightIndex ? "is-highlighted" : ""}`}
                disabled={stocks.includes(symbol.code)}
              >
                <div className="ds-row">
                  <span className="ds-data-lg ds-num ds-backtest-stock-code">
                    {symbol.code}
                  </span>
                  <span className="ds-data-lg">{symbol.name}</span>
                </div>
                <span className="ds-badge ds-badge--muted">
                  {symbol.exchange_name}
                </span>
              </button>
            ))}
          </div>
        )}
      </div>

      {searchNotice && <p role="status">{searchNotice}</p>}

      {/* Selected Stocks */}
      {stocks.length > 0 && (
        <div className="ds-row ds-backtest-wrap">
          {stocks.map((code) => {
            const name = getStockName(code);
            return (
              <span key={code} className="ds-badge">
                <span className="ds-num">{code}</span>
                {name && <span>{name}</span>}
                <button
                  onClick={() => removeStock(code)}
                  className="ds-backtest-chip-remove"
                  aria-label={`${name || code} 제거`}
                >
                  <X className="ds-icon ds-icon--sm" />
                </button>
              </span>
            );
          })}
        </div>
      )}

      {/* Quick Select (마스터파일 기반) */}
      {popularStocks.length > 0 && (
        <div className="ds-stack">
          <p className="ds-eyebrow">빠른 선택</p>
          <div className="ds-row ds-backtest-wrap">
            {popularStocks
              .filter((s) => !stocks.includes(s.code))
              .map((stock) => (
                <button
                  key={stock.code}
                  data-testid={`backtest-quick-stock-${stock.code}`}
                  onClick={() => addStockByCode(stock.code, stock.name)}
                  className="ds-btn ds-btn--utility ds-btn--pill ds-btn--sm"
                >
                  {stock.name}
                </button>
              ))}
          </div>
        </div>
      )}
    </div>
  );
}

export default StockInput;
