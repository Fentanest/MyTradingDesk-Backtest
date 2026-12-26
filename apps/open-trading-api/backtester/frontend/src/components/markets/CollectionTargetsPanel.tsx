"use client";

import { useEffect, useState } from "react";
import type { Market, TargetView } from "@/lib/api/collection-targets";
import { ensureOpsSession } from "@/lib/api/ops-session";
import { statusTimestamp } from "@/lib/display";
import { useSymbolNames } from "@/lib/use-symbol-names";
import { ActivityStrip } from "./ActivityStrip";
import { ExcludeGuideSheet } from "./ExcludeGuideSheet";
import { MinuteCapacityDrawer } from "./MinuteCapacityDrawer";
import { ModeSwitchDialog } from "./ModeSwitchDialog";
import { RosterTable, type RosterRow } from "./RosterTable";
import { RosterToolbar, type RosterFilter } from "./RosterToolbar";
import { ScopeBar } from "./ScopeBar";
import { StoredDataView } from "./StoredDataView";
import { SymbolOmnibox } from "./SymbolOmnibox";
import { useCollectionTargets, type CollectionTab } from "./useCollectionTargets";
import { readMinuteOverride } from "./markets-format";
import "./markets-redesign.css";

export function CollectionTargetsPanel() {
  const [market, setMarket] = useState<Market>("kr");
  const [sessionFailed, setSessionFailed] = useState(false);
  const [sessionTick, setSessionTick] = useState(0);

  useEffect(() => {
    let active = true;
    void ensureOpsSession(sessionTick > 0)
      .then(() => { if (active) setSessionFailed(false); })
      .catch(() => { if (active) setSessionFailed(true); });
    return () => { active = false; };
  }, [sessionTick]);

  return (
    <div className="mr-page mr-page--targets">
      <header className="mr-targets-head">
        <div className="ds-segment" role="tablist" aria-label="시장">
          {(["kr", "us"] as const).map(value => (
            <button
              key={value}
              type="button"
              role="tab"
              aria-selected={market === value}
              className={market === value ? "is-active" : undefined}
              onClick={() => setMarket(value)}
            >
              {value === "kr" ? "국내 주식" : "미국 주식"}
            </button>
          ))}
        </div>
      </header>
      {sessionFailed ? (
        <div className="mr-uncertain" role="status">
          <span>서버와 연결을 준비하지 못했어요.</span>
          <button
            type="button"
            className="ds-btn ds-btn--secondary ds-btn--sm"
            onClick={() => { setSessionFailed(false); setSessionTick(value => value + 1); }}
          >
            다시 연결
          </button>
        </div>
      ) : null}
      <CollectionTargetsWorkspace key={market} market={market} />
    </div>
  );
}

function CollectionTargetsWorkspace({ market }: { market: Market }) {
  const [tab, setTab] = useState<CollectionTab>("targets");
  const state = useCollectionTargets(market, tab);
  const targets: TargetView | null = state.targets;
  const mode = targets?.targets.mode ?? "all";
  const effectiveList = targets?.effective_symbols;
  const excludedSymbols = targets?.excluded_symbols ?? targets?.targets.excluded_symbols ?? [];
  const listSymbols = targets?.targets.symbols ?? [];
  const rosterItems = mode === "list" ? listSymbols : (effectiveList ?? []);
  const overrides = targets?.symbol_minute_overrides ?? targets?.targets.symbol_minute_overrides;
  const minuteDefault = targets?.minute_collection_default ?? targets?.targets.minute_collection_default;
  const minuteRaw = (code: string): boolean | undefined => readMinuteOverride(overrides, code, minuteDefault);
  const rosterCount = mode === "list" ? listSymbols.length : (effectiveList?.length ?? null);
  const minuteCount = mode === "list"
    ? rosterItems.filter(item => minuteRaw(item.code) === true).length
    : (targets?.effective_minute_count ?? (effectiveList ? rosterItems.filter(item => minuteRaw(item.code) === true).length : null));

  const [filter, setFilter] = useState<RosterFilter>("all");
  const [offsetState, setOffsetState] = useState({ key: "", offset: 0 });
  const [draftMode, setDraftMode] = useState(false);
  const [draftView, setDraftView] = useState<"all" | "picked">("all");
  const [draftCodes, setDraftCodes] = useState<string[]>([]);
  const [modeDialog, setModeDialog] = useState<"all" | "list" | null>(null);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const selectedNames = useSymbolNames(state.selected.map(code => ({ market, code })));
  const draftNames = useSymbolNames(draftCodes.map(code => ({ market, code })));
  const draftItems = draftCodes.map(code => ({ code, name: draftNames(market, code) }));

  const showExcluded = mode === "all" || excludedSymbols.length > 0;
  const activeFilter: RosterFilter = !showExcluded && filter === "excluded" ? "all" : filter;
  const activeDraftView: "all" | "picked" = draftMode ? draftView : "all";
  const filteredRows: RosterRow[] = draftMode
    ? (draftView === "picked"
      ? draftCodes.map(code => ({ code }))
      : rosterItems.map(item => ({ code: item.code })))
    : activeFilter === "excluded"
      ? excludedSymbols.map(item => ({ code: item.code, excluded: true }))
      : (activeFilter === "all"
        ? rosterItems.map(item => ({ code: item.code }))
        : rosterItems.filter(item => minuteRaw(item.code) === (activeFilter === "minute")).map(item => ({ code: item.code })));
  const offsetKey = `${activeFilter}|${mode}|${market}|${draftMode}|${activeDraftView}`;
  const rawOffset = offsetState.key === offsetKey ? offsetState.offset : 0;
  const targetOffset = filteredRows.length === 0
    ? 0
    : rawOffset >= filteredRows.length
      ? Math.floor((filteredRows.length - 1) / 50) * 50
      : rawOffset;
  const setTargetOffset = (next: number) => setOffsetState({ key: offsetKey, offset: next });
  const visibleRows = filteredRows.slice(targetOffset, targetOffset + 50);
  const counts = {
    all: rosterItems.length,
    minute: rosterItems.filter(item => minuteRaw(item.code) === true).length,
    period: rosterItems.filter(item => minuteRaw(item.code) === false).length,
    excluded: excludedSymbols.length,
  };
  const savedPeriods = targets?.minute_periods ?? targets?.targets.minute_periods ?? [];
  const periods = state.periodDraft ?? savedPeriods;
  const overrideCount = Object.keys(overrides ?? {}).length;
  const policyBlocked = !targets || state.loading || state.busy || Boolean(state.uncertain);

  const refreshTitle = `수집 대상 변경: ${statusTimestamp(targets?.targets.updated_at)} · 이번 조회: ${statusTimestamp(targets?.observed_at)}`;

  function changeTab(nextTab: CollectionTab) {
    setTab(nextTab);
    if (nextTab !== "targets") {
      setDraftMode(false);
      setDraftView("all");
      setDrawerOpen(false);
    }
  }

  function handleRequestMode(nextMode: "all" | "list") {
    if (nextMode === mode) return;
    setModeDialog(nextMode);
  }

  function handleDraftConfirm() {
    void state.confirmDraftSwitch(draftCodes).then(result => {
      if (result.ok) {
        setDraftMode(false);
        setDraftCodes([]);
        setDraftView("all");
      }
    });
  }

  function handleBulkExclude() {
    if (state.selected.length === 0) return;
    const firstLabel = state.selected.length === 1
      ? (selectedNames(market, state.selected[0]) || state.selected[0])
      : undefined;
    if (mode === "all") void state.excludeCodes(state.selected, firstLabel);
    else void state.removeCodes(state.selected, firstLabel);
  }

  return (
    <>
      <div className="mr-underline-tabs" role="tablist" aria-label="내 수집 종목 보기">
        <button
          type="button"
          role="tab"
          aria-selected={tab === "targets"}
          className={`mr-underline-tab${tab === "targets" ? " is-active" : ""}`}
          onClick={() => changeTab("targets")}
        >
          받는 종목 {rosterCount === null ? "—" : rosterCount.toLocaleString("ko-KR")}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === "data"}
          className={`mr-underline-tab${tab === "data" ? " is-active" : ""}`}
          onClick={() => changeTab("data")}
        >
          저장 공간
        </button>
      </div>

      <ActivityStrip
        busy={state.busy}
        loading={state.loading}
        error={state.error}
        toast={state.toast}
        partial={state.partial}
        uncertain={state.uncertain}
        batchProgress={state.batchProgress}
        progressDelayed={state.progressDelayed}
        onRetryUncertain={state.retryUncertain}
        onReloadUncertain={state.reloadAfterUncertain}
        onRetryPending={state.retryPending}
        onClearToast={state.clearToast}
      />

      {tab === "targets" ? (
        <>
          <ScopeBar
            mode={mode}
            minuteCount={minuteCount}
            projection={targets?.capacity_projection}
            busy={state.busy}
            loading={state.loading}
            draftMode={draftMode}
            draftCount={draftCodes.length}
            draftItems={draftItems}
            refreshTitle={refreshTitle}
            onRefresh={state.refresh}
            onRequestMode={handleRequestMode}
            onOpenDrawer={() => setDrawerOpen(true)}
            onConfirmDraft={handleDraftConfirm}
            onCancelDraft={() => { setDraftMode(false); setDraftCodes([]); setDraftView("all"); }}
            onRemoveDraftCode={code => setDraftCodes(previous => previous.filter(item => item !== code))}
            onClearDraft={() => setDraftCodes([])}
          />

          <SymbolOmnibox
            market={market}
            mode={mode}
            targets={targets}
            busy={state.busy}
            draftMode={draftMode}
            draftCodes={draftCodes}
            onAdd={(codes, label) => state.addCodes(codes, label)}
            onRemove={(code, label) => state.removeCodes([code], label)}
            onExclude={(codes, label) => state.excludeCodes(codes, label)}
            onInclude={(code, label) => state.includeCode(code, label)}
            onAddDraftCodes={codes => setDraftCodes(previous => [...new Set([...previous, ...codes])])}
            onRemoveDraftCode={code => setDraftCodes(previous => previous.filter(item => item !== code))}
            onToggleMinute={(code, enabled) => { void state.setMinutePolicy({ action: "bulk_selected", codes: [code], enabled }); }}
          />

          <RosterToolbar
            filter={activeFilter}
            onFilterChange={next => {
              setFilter(next);
              setDraftView("all");
            }}
            counts={counts}
            showExcluded={showExcluded}
            selectedCount={state.selected.length}
            busy={state.busy}
            onBulkMinute={enabled => { if (state.selected.length) void state.setMinutePolicy({ action: "bulk_selected", codes: state.selected, enabled }); }}
            onBulkExclude={handleBulkExclude}
            onClearSelection={() => state.selected.forEach(code => state.selectCode(code, false))}
            mode={mode}
            draftMode={draftMode}
            draftView={activeDraftView}
            draftCount={draftCodes.length}
            onDraftViewChange={view => setDraftView(view)}
            onPickSelectedForDraft={() => {
              setDraftMode(true);
              setDraftCodes([...state.selected]);
              setDraftView("all");
            }}
          />

          <RosterTable
            market={market}
            mode={mode}
            rows={visibleRows}
            loading={state.loading}
            targetsLoaded={targets !== null}
            selected={draftMode ? draftCodes : state.selected}
            busy={state.busy}
            draftMode={draftMode}
            filter={draftMode ? "all" : activeFilter}
            progress={state.progress}
            minuteRaw={minuteRaw}
            onSelect={draftMode
              ? (code, checked) => setDraftCodes(previous => checked ? [...new Set([...previous, code])] : previous.filter(item => item !== code))
              : state.selectCode}
            onToggleMinute={(code, enabled) => { void state.setMinutePolicy({ action: "bulk_selected", codes: [code], enabled }); }}
            onRemove={(code, label) => { void state.removeCodes([code], label); }}
            onExclude={(code, label) => { void state.excludeCodes([code], label); }}
            onInclude={(code, label) => { void state.includeCode(code, label); }}
          />

          {filteredRows.length > 0 ? (
            <div className="mr-pagination">
              <span>
                {targetOffset + 1}–{Math.min(targetOffset + 50, filteredRows.length)} / {filteredRows.length.toLocaleString("ko-KR")}
              </span>
              <div className="mr-inline-controls">
                {targetOffset > 0 ? (
                  <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setTargetOffset(Math.max(0, targetOffset - 50))}>
                    ‹ 이전
                  </button>
                ) : null}
                {targetOffset + 50 < filteredRows.length ? (
                  <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setTargetOffset(targetOffset + 50)}>
                    다음 ›
                  </button>
                ) : null}
              </div>
            </div>
          ) : null}
        </>
      ) : (
        <StoredDataView
          market={market}
          data={state.data}
          loading={state.loading}
          busy={state.busy}
          offset={state.offset}
          trashOpen={state.trashOpen}
          trash={state.trash}
          trashLoading={state.trashLoading}
          trashOffset={state.trashOffset}
          onPage={state.changePage}
          onDelete={codes => { void state.trashCodes(codes); }}
          onToggleTrash={state.toggleTrash}
          onTrashPage={state.changeTrashOffset}
          onRestore={(code, label) => { void state.restoreCode(code, label); }}
        />
      )}

      <ModeSwitchDialog
        open={modeDialog !== null}
        fromMode={mode}
        toMode={modeDialog ?? mode}
        allCount={effectiveList?.length ?? null}
        listCount={listSymbols.length}
        selectedCount={state.selected.length}
        busy={state.busy}
        onCancel={() => setModeDialog(null)}
        onConfirm={() => {
          const next = modeDialog;
          if (!next || next === mode) {
            setModeDialog(null);
            return;
          }
          setModeDialog(null);
          void state.changeMode(next);
        }}
        onPickSymbols={() => {
          setModeDialog(null);
          setDraftMode(true);
          setDraftCodes(state.selected.length > 0 ? [...state.selected] : []);
          setDraftView("all");
        }}
        onEditList={() => {
          setModeDialog(null);
          setDraftMode(true);
          setDraftCodes(listSymbols.map(item => item.code));
          setDraftView("all");
        }}
      />

      <ExcludeGuideSheet
        open={state.excludeGuide !== null}
        label={state.excludeGuide?.label}
        code={state.excludeGuide?.codes[0]}
        busy={state.busy}
        onClose={state.closeExcludeGuide}
        onDisableMinute={() => {
          const codes = state.excludeGuide?.codes ?? [];
          state.closeExcludeGuide();
          if (codes.length > 0) void state.setMinutePolicy({ action: "bulk_selected", codes, enabled: false });
        }}
        onChooseList={() => {
          state.closeExcludeGuide();
          setModeDialog("list");
        }}
        onOpenStorage={() => {
          state.closeExcludeGuide();
          changeTab("data");
        }}
      />

      <MinuteCapacityDrawer
        open={drawerOpen}
        market={market}
        targets={targets}
        projection={targets?.capacity_projection}
        policyBlocked={policyBlocked}
        busy={state.busy}
        periods={periods}
        onPeriodsChange={state.setPeriodDraft}
        overrideCount={overrideCount}
        onClose={() => setDrawerOpen(false)}
        onSetDefault={enabled => { void state.setMinutePolicy({ action: "set_default", enabled }); }}
        onBulkAll={enabled => { void state.setMinutePolicy({ action: "bulk_all", enabled }); }}
        onSetPeriods={nextPeriods => {
          void state.setMinutePolicy({ action: "set_periods", periods: nextPeriods }).then(result => {
            if (result.ok) state.setPeriodDraft(null);
          });
        }}
      />
    </>
  );
}
