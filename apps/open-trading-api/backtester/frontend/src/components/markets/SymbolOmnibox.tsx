"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { useListboxNavigation } from "@/generated/frontend-shared/hooks/use-listbox-navigation";
import { useOutsideClick } from "@/generated/frontend-shared/hooks/use-outside-click";
import { searchTargetSymbols, type Market, type TargetView } from "@/lib/api/collection-targets";
import { formatOperatorError, operatorErrorDetail } from "@/lib/api/system-status";
import { ErrorNotice } from "./ErrorNotice";
import { parseCodeList } from "./markets-format";
import { SymbolResultRow } from "./SymbolResultRow";
import { readMinuteOverride, type SearchMatch } from "./markets-format";
import type { MutationOutcome } from "./useCollectionTargets";

export function SymbolOmnibox({
  market,
  mode,
  targets,
  busy,
  draftMode,
  draftCodes,
  onAdd,
  onRemove,
  onExclude,
  onInclude,
  onAddDraftCodes,
  onRemoveDraftCode,
  onToggleMinute,
}: {
  market: Market;
  mode: "all" | "list";
  targets: TargetView | null;
  busy: boolean;
  draftMode: boolean;
  draftCodes: string[];
  onAdd: (codes: string[], label?: string) => Promise<MutationOutcome>;
  onRemove: (code: string, label?: string) => Promise<MutationOutcome>;
  onExclude: (codes: string[], label?: string) => Promise<MutationOutcome>;
  onInclude: (code: string, label?: string) => Promise<MutationOutcome>;
  onAddDraftCodes: (codes: string[]) => void;
  onRemoveDraftCode: (code: string) => void;
  onToggleMinute: (code: string, enabled: boolean) => void;
}) {
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<SearchMatch[]>([]);
  const [searching, setSearching] = useState(false);
  const [searchError, setSearchError] = useState<{ message: string; detail: string } | null>(null);
  const [panelOpen, setPanelOpen] = useState(false);
  const searchSequence = useRef(0);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const suppressNextFocusOpenRef = useRef(false);

  const trimmed = query.trim();
  const bulkMode = /[,\n]/.test(trimmed);
  const bulkCodes = useMemo(() => bulkMode ? parseCodeList(trimmed) : [], [bulkMode, trimmed]);

  useEffect(() => {
    setQuery("");
    setMatches([]);
    setPanelOpen(false);
    setSearchError(null);
    searchSequence.current += 1;
  }, [market]);

  useEffect(() => {
    searchSequence.current += 1;
    setQuery("");
    setMatches([]);
    setPanelOpen(false);
    setSearchError(null);
    if (draftMode) inputRef.current?.focus();
  }, [draftMode]);

  useOutsideClick(containerRef, () => setPanelOpen(false));

  useEffect(() => {
    const showPanel = panelOpen && Boolean(trimmed);
    if (!showPanel) return;
    function handleEscape(event: KeyboardEvent) {
      if (event.key !== "Escape") return;
      if (document.querySelector(".mr-modal-layer, .mr-drawer-layer")) return;
      if (document.querySelector(".mr-session-modal-layer")) return;
      event.preventDefault();
      suppressNextFocusOpenRef.current = true;
      inputRef.current?.focus();
      setPanelOpen(false);
      window.setTimeout(() => { suppressNextFocusOpenRef.current = false; }, 0);
    }
    document.addEventListener("keydown", handleEscape);
    return () => document.removeEventListener("keydown", handleEscape);
  }, [panelOpen, trimmed]);

  useEffect(() => {
    if (!trimmed || bulkMode) {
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
        setMatches(next);
      } catch (cause) {
        if (sequence !== searchSequence.current) return;
        setMatches([]);
        setSearchError({ message: formatOperatorError(cause), detail: operatorErrorDetail(cause) });
      } finally {
        if (sequence === searchSequence.current) setSearching(false);
      }
    }, 250);
    return () => clearTimeout(timer);
  }, [market, trimmed, bulkMode]);

  const effectiveList = targets?.effective_symbols;
  const effectiveSet = useMemo(() => new Set((effectiveList ?? []).map(item => item.code)), [effectiveList]);
  const effectiveKnown = Array.isArray(effectiveList);
  const excludedSet = useMemo(() => {
    const excludedList = targets?.excluded_symbols ?? targets?.targets.excluded_symbols ?? [];
    return new Set(excludedList.map(item => item.code));
  }, [targets]);
  const listSet = useMemo(() => new Set((targets?.targets.symbols ?? []).map(item => item.code)), [targets]);
  const draftSet = useMemo(() => new Set(draftCodes), [draftCodes]);
  const overrides = targets?.symbol_minute_overrides ?? targets?.targets.symbol_minute_overrides;
  const minuteDefault = targets?.minute_collection_default ?? targets?.targets.minute_collection_default;
  const minuteRaw = (code: string) => readMinuteOverride(overrides, code, minuteDefault);

  const rowState = (item: SearchMatch) => {
    const inList = mode === "list" && listSet.has(item.code);
    const inEffective = effectiveKnown ? effectiveSet.has(item.code) : (mode === "all" ? !excludedSet.has(item.code) : false);
    const excluded = excludedSet.has(item.code);
    const minuteValue = minuteRaw(item.code);
    return {
      inList,
      inEffective,
      excluded,
      minuteKnown: minuteValue !== undefined,
      minuteEnabled: minuteValue === true,
      drafted: draftSet.has(item.code),
      receiving: mode === "list" ? listSet.has(item.code) : inEffective,
    };
  };

  const top = matches.slice(0, 8);
  const receivingGroup = top.filter(item => rowState(item).receiving);
  const restGroup = top.filter(item => !rowState(item).receiving);
  const shown = [...receivingGroup, ...restGroup];
  const showPanel = panelOpen && Boolean(trimmed);

  async function runResultAction(run: () => Promise<MutationOutcome> | void, clearOnDone = true) {
    const result = await Promise.resolve(run());
    if (clearOnDone && (!result || result.ok || result.unsupported)) {
      setQuery("");
      setMatches([]);
      listbox.setActiveIndex(0);
      setPanelOpen(false);
    }
  }

  function primaryAction(item: SearchMatch) {
    const state = rowState(item);
    if (draftMode) {
      if (state.drafted) onRemoveDraftCode(item.code);
      else onAddDraftCodes([item.code]);
      return;
    }
    if (mode === "list") {
      if (state.inList) void runResultAction(() => onRemove(item.code, item.name));
      else void runResultAction(() => onAdd([item.code], item.name));
      return;
    }
    if (state.excluded && !state.inEffective) void runResultAction(() => onInclude(item.code, item.name));
    else if (state.inEffective) void runResultAction(() => onExclude([item.code], item.name));
  }

  const listbox = useListboxNavigation({
    itemCount: bulkMode ? 0 : shown.length,
    open: showPanel && !bulkMode,
    listboxId: "symbol-omnibox-listbox",
    initialIndex: 0,
    wrap: false,
    onSelect: (index) => {
      if (searching || busy) return;
      const target = shown[index];
      if (target) primaryAction(target);
    },
    onClose: () => {
      if (!query) return;
      searchSequence.current += 1;
      setQuery("");
      setMatches([]);
      setSearching(false);
      setPanelOpen(false);
    },
  });

  function renderGroup(items: SearchMatch[], title: string) {
    if (items.length === 0) return null;
    return (
      <div role="group" aria-label={title}>
        <div className="mr-result-group-title">{title}</div>
        {items.map(item => {
          const state = rowState(item);
          const index = shown.findIndex(row => row.code === item.code);
          return (
            <SymbolResultRow
              key={`${title}:${item.code}`}
              code={item.code}
              name={item.name}
              mode={mode}
              draftMode={draftMode}
              drafted={state.drafted}
              inList={state.inList}
              inEffective={state.inEffective}
              excluded={state.excluded}
              minuteKnown={state.minuteKnown}
              minuteEnabled={state.minuteEnabled}
              selected={index === listbox.activeIndex}
              busy={busy}
              onAdd={() => { void runResultAction(() => onAdd([item.code], item.name)); }}
              onRemove={() => { void runResultAction(() => onRemove(item.code, item.name)); }}
              onExclude={() => { void runResultAction(() => onExclude([item.code], item.name)); }}
              onInclude={() => { void runResultAction(() => onInclude(item.code, item.name)); }}
              onDraftAdd={() => onAddDraftCodes([item.code])}
              onDraftRemove={() => onRemoveDraftCode(item.code)}
              onToggleMinute={() => onToggleMinute(item.code, !state.minuteEnabled)}
            />
          );
        })}
      </div>
    );
  }

  return (
    <div className="mr-omnibox" ref={containerRef}>
      <input
        id="symbol-omnibox"
        ref={inputRef}
        className="ds-input mr-search"
        role="combobox"
        aria-label="수집 종목 검색"
        aria-expanded={showPanel}
        aria-controls="symbol-omnibox-listbox"
        aria-autocomplete="list"
        aria-activedescendant={showPanel && !bulkMode && listbox.activeIndex >= 0 && shown[listbox.activeIndex] ? `symbol-option-${shown[listbox.activeIndex].code}` : undefined}
        placeholder="종목명·코드 입력 (추가/제외)"
        autoComplete="off"
        value={query}
        onFocus={() => { if (trimmed) setPanelOpen(true); }}
        onFocusCapture={(event) => {
          if (!suppressNextFocusOpenRef.current) return;
          suppressNextFocusOpenRef.current = false;
          event.stopPropagation();
        }}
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
          if (event.key === "Enter") {
            if (searching || busy) {
              event.preventDefault();
              return;
            }
            if (draftMode && bulkMode && bulkCodes.length > 0) {
              event.preventDefault();
              onAddDraftCodes(bulkCodes);
              return;
            }
          }
          if (event.key === "Escape" && bulkMode && query) {
            event.preventDefault();
            searchSequence.current += 1;
            setQuery("");
            setMatches([]);
            setSearching(false);
            setPanelOpen(false);
            return;
          }
          listbox.onKeyDown(event);
        }}
      />
      {searchError ? <ErrorNotice message={searchError.message} detail={searchError.detail} /> : null}
      {showPanel ? (
        <div id="symbol-omnibox-listbox" className="mr-omnibox-panel" role="listbox" aria-label="종목 검색 결과">
          {bulkMode ? (
            <>
              <div className="mr-chip-row">
                {bulkCodes.map(code => <span key={code} className="mr-chip">{code}</span>)}
              </div>
              <div className="mr-inline-controls">
                {bulkCodes.length > 0 ? (
                  <button
                    type="button"
                    className="ds-btn ds-btn--secondary ds-btn--sm"
                    disabled={busy}
                    onClick={() => {
                      if (draftMode) {
                        onAddDraftCodes(bulkCodes);
                      } else {
                        void runResultAction(() => onAdd(bulkCodes, bulkCodes[0]));
                      }
                    }}
                  >
                    {draftMode ? `${bulkCodes.length}종목 담기` : `${bulkCodes.length}종목 추가`}
                  </button>
                ) : null}
              </div>
            </>
          ) : searching && matches.length === 0 ? (
            <p className="mr-caption">찾는 중…</p>
          ) : matches.length === 0 && !searching ? (
            <p className="mr-caption">검색 결과가 없습니다. 종목명이나 코드를 확인해 주세요.</p>
          ) : (
            <>
              {renderGroup(receivingGroup, "받는 중")}
              {renderGroup(restGroup, "받지 않는 종목")}
              {searching ? <p className="mr-caption">찾는 중…</p> : null}
            </>
          )}
        </div>
      ) : null}
    </div>
  );
}
