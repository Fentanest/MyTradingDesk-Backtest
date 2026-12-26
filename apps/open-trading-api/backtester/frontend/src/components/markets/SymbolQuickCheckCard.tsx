"use client";

import Link from "next/link";
import { useEffect, useRef, useState } from "react";
import { useListboxNavigation } from "@/generated/frontend-shared/hooks/use-listbox-navigation";
import { useOutsideClick } from "@/generated/frontend-shared/hooks/use-outside-click";
import {
  coordinateLabels,
  displayTargetSymbol,
  getStoredDataForSymbol,
  getTargets,
  normalizeTargetCode,
  searchTargetSymbols,
  type Market,
  type StoredSymbol,
} from "@/lib/api/collection-targets";
import { candleMarketLabel, candlePeriodLabel, type ObservationView } from "@/lib/api/ingestion-observability";
import { getBadRows } from "@/lib/api/provider-bad-rows";
import { formatOperatorError, operatorErrorDetail } from "@/lib/api/system-status";
import { ErrorNotice } from "./ErrorNotice";
import { formatCoordinateRangeText, formatMinuteOverride, readMinuteOverride, type SearchMatch } from "./markets-format";
import { isMinuteTimeframe } from "@/generated/frontend-shared/strategy/strategy-timeframes";

export type QuickCheckVerdict = "ok" | "recheck" | "empty";
export const QUICK_CHECK_LABELS: Record<QuickCheckVerdict, string> = {
  ok: "백테스트 가능",
  recheck: "다시 받기 권장",
  empty: "데이터 없음",
};

export function quickCheckVerdict(input: { receiving: boolean; storedAvailable: boolean; hasBasisChange: boolean }): QuickCheckVerdict {
  if (!input.receiving && !input.storedAvailable) return "empty";
  if (input.hasBasisChange) return "recheck";
  return "ok";
}

/** Match only the exact queried symbol so legacy backends that ignore `?symbol=` never display another stock's dates. */
export function matchStoredSymbol(items: StoredSymbol[] | undefined, code: string): StoredSymbol | null {
  if (!items || items.length === 0) return null;
  const normalized = normalizeTargetCode(code);
  return items.find(item =>
    normalizeTargetCode(displayTargetSymbol(item)) === normalized
    || normalizeTargetCode(item.symbol) === normalized,
  ) ?? null;
}

type AnalysisResult = {
  market: Market;
  code: string;
  name: string;
  verdict: QuickCheckVerdict;
  receiving: boolean;
  minuteSetting: string;
  storedLines: Array<{ label: string; range: string; note: string }>;
  badRowsCount: number | null;
  hasBasisChange: boolean;
};

function storedLinesFor(item: StoredSymbol, market: Market) {
  const rows = item.coordinates.map(value => {
    const labels = coordinateLabels(value);
    return { timeframe: labels.timeframe, range: value.range };
  });
  const rangeText = (subset: typeof rows) => formatCoordinateRangeText(subset, market);
  const daily = rows.filter(row => !isMinuteTimeframe(row.timeframe));
  const minute = rows.filter(row => isMinuteTimeframe(row.timeframe));
  const lines: Array<{ label: string; range: string; note: string }> = [];
  if (daily.length > 0) lines.push({ label: "일봉 (주·월·연봉 포함)", range: rangeText(daily), note: "보관 중" });
  if (minute.length > 0) lines.push({ label: "1분봉 (3·5·15·60분 포함)", range: rangeText(minute), note: "보관 중" });
  if (lines.length === 0) {
    const all = rows.length > 0 ? rangeText(rows) : "기간 미확인";
    const first = item.coordinates[0];
    const labels = first ? coordinateLabels(first) : null;
    lines.push({ label: labels ? `${candleMarketLabel(labels.venue)} · ${candlePeriodLabel(labels.timeframe)}` : "보관 봉", range: all, note: "보관 중" });
  }
  return lines;
}

export function SymbolQuickCheckCard({ observations = null }: { observations?: ObservationView | null }) {
  const [market, setMarket] = useState<Market>("kr");
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<SearchMatch[]>([]);
  const [panelOpen, setPanelOpen] = useState(false);
  const [searching, setSearching] = useState(false);
  const [searchError, setSearchError] = useState<{ message: string; detail: string } | null>(null);
  const [analyzing, setAnalyzing] = useState(false);
  const [analysisError, setAnalysisError] = useState<{ message: string; detail: string } | null>(null);
  const [result, setResult] = useState<AnalysisResult | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const searchSequence = useRef(0);
  const analyzeSequence = useRef(0);

  const trimmed = query.trim();
  const showPanel = panelOpen && Boolean(trimmed);

  useOutsideClick(containerRef, () => setPanelOpen(false));

  const listbox = useListboxNavigation({
    itemCount: matches.length,
    open: showPanel,
    listboxId: "quick-check-listbox",
    initialIndex: 0,
    wrap: false,
    onSelect: (index) => {
      if (searching || analyzing) return;
      const target = matches[index];
      if (target) void analyze(target, market);
    },
    onClose: () => {
      setPanelOpen(false);
    },
  });

  useEffect(() => {
    setQuery("");
    setMatches([]);
    setPanelOpen(false);
    setResult(null);
    setAnalysisError(null);
    searchSequence.current += 1;
    analyzeSequence.current += 1;
  }, [market]);

  useEffect(() => {
    if (!trimmed) {
      searchSequence.current += 1;
      setMatches([]);
      setSearching(false);
      setSearchError(null);
      return;
    }
    const sequence = ++searchSequence.current;
    setSearching(true);
    setSearchError(null);
    const timer = setTimeout(async () => {
      try {
        const next = await searchTargetSymbols(market, trimmed);
        if (sequence !== searchSequence.current) return;
        setMatches(next.slice(0, 8));
      } catch (cause) {
        if (sequence !== searchSequence.current) return;
        setMatches([]);
        setSearchError({ message: formatOperatorError(cause), detail: operatorErrorDetail(cause) });
      } finally {
        if (sequence === searchSequence.current) setSearching(false);
      }
    }, 250);
    return () => clearTimeout(timer);
  }, [market, trimmed]);

  async function analyze(match: SearchMatch, marketAt: Market) {
    const sequence = ++analyzeSequence.current;
    setAnalyzing(true);
    setAnalysisError(null);
    setResult(null);
    setQuery("");
    setMatches([]);
    setPanelOpen(false);
    listbox.resetActiveIndex();
    try {
      const [targetsResult, storedResult, badRowsResult] = await Promise.allSettled([
        getTargets(marketAt),
        getStoredDataForSymbol(marketAt, match.code),
        getBadRows({ market: marketAt, symbol: match.code }),
      ]);
      if (sequence !== analyzeSequence.current) return;
      if (targetsResult.status !== "fulfilled") throw targetsResult.reason;
      const targets = targetsResult.value;
      const stored = storedResult.status === "fulfilled" ? storedResult.value : null;
      const badRowsPage = badRowsResult.status === "fulfilled" ? badRowsResult.value : null;
      const effective = new Set((targets.effective_symbols ?? []).map(item => item.code));
      const excluded = new Set((targets.excluded_symbols ?? targets.targets.excluded_symbols ?? []).map(item => item.code));
      const normalized = normalizeTargetCode(match.code);
      const effectiveKnown = Array.isArray(targets.effective_symbols);
      const receiving = effectiveKnown
        ? effective.has(normalized) || effective.has(match.code)
        : targets.targets.mode === "list"
          ? targets.targets.symbols.some(item => normalizeTargetCode(item.code) === normalized)
          : !excluded.has(normalized) && !excluded.has(match.code);
      const overrides = targets.symbol_minute_overrides ?? targets.targets.symbol_minute_overrides;
      const minuteDefault = targets.minute_collection_default ?? targets.targets.minute_collection_default;
      const normalizedOverride = readMinuteOverride(overrides, normalized, undefined);
      const minuteValue = normalizedOverride !== undefined ? normalizedOverride : readMinuteOverride(overrides, match.code, minuteDefault);
      const minuteSetting = formatMinuteOverride(minuteValue);
      const storedItem = matchStoredSymbol(stored?.items, match.code);
      const storedBars = storedItem ? storedItem.coordinates.length : 0;
      const storedAvailable = storedBars > 0;
      const basisChanges = observations?.basisChanges;
      const hasBasisChange = Boolean(
        basisChanges?.status === "ok"
        && basisChanges.value.items.some(item => item.market === marketAt && item.symbol.toUpperCase() === normalized.toUpperCase()),
      );
      const verdict = quickCheckVerdict({ receiving, storedAvailable, hasBasisChange });
      setResult({
        market: marketAt,
        code: match.code,
        name: match.name,
        verdict,
        receiving,
        minuteSetting,
        storedLines: storedItem && storedAvailable ? storedLinesFor(storedItem, marketAt) : [],
        badRowsCount: badRowsPage ? badRowsPage.total : null,
        hasBasisChange,
      });
    } catch (cause) {
      if (sequence !== analyzeSequence.current) return;
      setAnalysisError({ message: formatOperatorError(cause), detail: operatorErrorDetail(cause) });
    } finally {
      if (sequence === analyzeSequence.current) setAnalyzing(false);
    }
  }

  return (
    <section className="mr-quick-card" aria-label="종목 퀵 체크">
      <div className="mr-quick-search">
        <div className="ds-segment" role="tablist" aria-label="퀵 체크 시장">
          {(["kr", "us"] as const).map(value => (
            <button
              key={value}
              type="button"
              role="tab"
              aria-selected={market === value}
              className={market === value ? "is-active" : undefined}
              onClick={() => setMarket(value)}
            >
              {value === "kr" ? "국내" : "미국"}
            </button>
          ))}
        </div>
        <div className="mr-omnibox" ref={containerRef}>
          <input
            className="ds-input mr-search"
            role="combobox"
            aria-label="종목 퀵 체크 검색"
            aria-expanded={showPanel}
            aria-controls="quick-check-listbox"
            aria-autocomplete="list"
            aria-activedescendant={listbox.activeDescendantId}
            placeholder="종목명·코드로 백테스트 가능 여부 확인"
            title="종목을 입력하면 백테스트할 수 있는지 바로 알려 드려요"
            autoComplete="off"
            value={query}
            onFocus={() => { if (trimmed) setPanelOpen(true); }}
            onChange={event => {
              const val = event.target.value;
              if (val.trim() !== trimmed) {
                setMatches([]);
                setSearchError(null);
              }
              setQuery(val);
              listbox.setActiveIndex(0);
              setPanelOpen(Boolean(val.trim()));
            }}
            onKeyDown={event => {
              if (event.key === "Enter" && (searching || analyzing)) {
                event.preventDefault();
                return;
              }
              listbox.onKeyDown(event);
            }}
          />
          {searchError ? <ErrorNotice message={searchError.message} detail={searchError.detail} /> : null}
          {showPanel ? (
            <div id="quick-check-listbox" className="mr-omnibox-panel" role="listbox" aria-label="종목 퀵 체크 검색 결과">
              {searching && matches.length === 0 ? <p className="mr-caption">찾는 중…</p> : null}
              {!searching && matches.length === 0 && !searchError ? (
                <p className="mr-caption">검색 결과가 없습니다. 종목명이나 코드를 확인해 주세요.</p>
              ) : null}
              {matches.map((match, index) => (
                <div
                  key={match.code}
                  id={listbox.getOptionId(index)}
                  className="mr-result-row"
                  role="option"
                  aria-selected={index === listbox.activeIndex}
                  onMouseEnter={() => listbox.setActiveIndex(index)}
                  onClick={() => { void analyze(match, market); }}
                >
                  <div className="mr-result-main">
                    <span className="mr-result-name">{match.name || "종목명 미확인"}</span>
                    <span className="mr-result-meta">{match.code}</span>
                  </div>
                  <div className="mr-result-actions">
                    <span className="ds-badge ds-badge--muted" aria-hidden="true">확인</span>
                  </div>
                </div>
              ))}
            </div>
          ) : null}
        </div>
      </div>

      {analysisError ? <ErrorNotice message={analysisError.message} detail={analysisError.detail} /> : null}

      {analyzing ? (
        <div className="mr-quick-result" aria-busy="true" aria-label="종목 상태를 확인하고 있어요">
          <span className="mr-skeleton-line mr-skeleton-line--wide" />
          <span className="mr-skeleton-line mr-skeleton-line--short" />
          <span className="mr-skeleton-line mr-skeleton-line--wide" />
        </div>
      ) : null}

      {result ? (
        <div className="mr-quick-result">
          <div className="mr-quick-head">
            <h2 className="mr-quick-title">
              {result.name || "종목명 미확인"} <span className="mr-caption">{result.code} · {result.market === "kr" ? "국내" : "미국"}</span>
            </h2>
            <span className={`ds-badge ${result.verdict === "ok" ? "ds-badge--success" : result.verdict === "recheck" ? "ds-badge--warning" : "ds-badge--muted"}`}>
              ● {QUICK_CHECK_LABELS[result.verdict]}
            </span>
          </div>
          <ul className="mr-quick-lines">
            <li>
              <span>{result.receiving ? "받는 종목에 포함" : "받는 종목 아님"}</span>
              <span className="mr-caption">· {result.minuteSetting}</span>
            </li>
            {result.storedLines.map(line => (
              <li key={line.label}>
                <span>{line.label}</span>
                <span>{line.range}</span>
                <span className="mr-caption">· {line.note}</span>
              </li>
            ))}
            {result.badRowsCount !== null ? (
              <li>
                <span>걸러낸 오류 봉 {result.badRowsCount.toLocaleString("ko-KR")}개</span>
                {result.badRowsCount > 0 ? <span className="mr-caption">→ 그 날짜는 비어 있어요</span> : null}
                {result.badRowsCount > 0 ? (
                  <Link className="ds-link" href={`/provider-bad-rows?market=${result.market}&symbol=${encodeURIComponent(result.code)}`}>
                    보기
                  </Link>
                ) : null}
              </li>
            ) : null}
            <li>
              <span>주가 기준 변동 {result.hasBasisChange ? "있음 · 다시 받기 전에는 옛 가격이 섞일 수 있어요" : "없음"}</span>
            </li>
          </ul>
          <div className="mr-quick-actions">
            <Link className="ds-btn ds-btn--secondary ds-btn--sm" href={`/backtest?symbol=${encodeURIComponent(result.code)}&market=${result.market}`}>
              이 종목으로 백테스트 →
            </Link>
            <Link className="ds-btn ds-btn--secondary ds-btn--sm" href={`/markets/candle-reimport?symbol=${encodeURIComponent(result.code)}&market=${result.market}`}>
              다시 받기
            </Link>
            <Link className="ds-btn ds-btn--secondary ds-btn--sm" href="/collection-targets">
              {result.receiving ? "받는 종목에서 제외" : "받는 종목에 추가"}
            </Link>
          </div>
        </div>
      ) : null}
    </section>
  );
}
