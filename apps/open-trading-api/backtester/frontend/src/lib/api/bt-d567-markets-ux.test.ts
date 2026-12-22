import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import type { CapacityProjection } from "./collection-targets";
import { decodeIngestionObservability } from "./ingestion-observability";
import { CapacityProjectionCard, humanizeProviderLabel } from "../../components/markets/CapacityProjectionCard";
import { IngestionObservationCards } from "../../components/markets/IngestionObservationCards";
import { ModeSwitchDialog } from "../../components/markets/ModeSwitchDialog";
import { RosterToolbar } from "../../components/markets/RosterToolbar";
import { ScopeBar } from "../../components/markets/ScopeBar";
import { StoredDataView } from "../../components/markets/StoredDataView";

const MARKET_COMPONENTS = new URL("../../components/markets/", import.meta.url);
const readMarket = (name: string) => fs.readFileSync(new URL(name, MARKET_COMPONENTS), "utf8");
const css = fs.readFileSync(new URL("markets-redesign.css", MARKET_COMPONENTS), "utf8");

function cssBlock(selector: string): string {
  const pattern = selector
    .trim()
    .split(/\s*,\s*/)
    .map(part => part.trim().split(/\s+/).map(token => token.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("\\s+"))
    .join("\\s*,\\s*");
  const match = css.match(new RegExp(`${pattern}\\s*\\{([^}]*)\\}`));
  assert.ok(match, `missing CSS block for ${selector}`);
  return match[1];
}

const projection: CapacityProjection = {
  effective_daily_symbols: 4308,
  effective_minute_symbols: 4308,
  active_minute_periods: ["1m"],
  provider_label: `KIS 5 ${"req"}/s 수집 예산(1m 조립)`,
  by_key_count: [{
    keys: 1,
    daily: { estimated_seconds: 60, pct_of_window: 10, fits_budget: true, max_symbols_in_budget: 4308 },
    minute: {
      min_seconds: 60,
      max_seconds: 120,
      min_pct_of_window: 10,
      max_pct_of_window: 20,
      fits_budget_min: true,
      fits_budget_max: true,
      max_symbols_in_budget_conservative: 4308,
      max_symbols_in_budget_optimistic: 4308,
    },
  }],
};

test("UX-P1-1: drawer single grid track, sticky header, progress row wrap, and projection scroll isolation", () => {
  const panel = cssBlock(".mr-drawer-panel");
  assert.match(panel, /width:\s*min\(520px,\s*100vw\);/);
  assert.match(panel, /max-width:\s*100vw;/);
  assert.match(panel, /overflow-y:\s*auto;/);
  assert.match(panel, /overflow-x:\s*hidden;/);
  assert.match(panel, /display:\s*grid;/);
  assert.match(panel, /grid-template-columns:\s*minmax\(0,\s*1fr\);/);
  assert.match(panel, /box-sizing:\s*border-box;/);
  assert.match(css, /\.mr-drawer-panel \*,\s*\.mr-drawer-panel \*::before,\s*\.mr-drawer-panel \*::after\s*\{\s*box-sizing:\s*border-box;/);
  const childRule = cssBlock(".mr-drawer-panel > *, .mr-drawer-panel .ds-stack, .mr-drawer-panel .mr-details, .mr-drawer-panel .mr-details-body, .mr-drawer-panel .mr-projection");
  assert.match(childRule, /min-width:\s*0;/);
  assert.match(childRule, /max-width:\s*100%;/);

  const head = cssBlock(".mr-drawer-head");
  assert.match(head, /position:\s*sticky;/);
  assert.match(head, /top:\s*calc\(-1 \* var\(--ds-space-lg\)\);/);
  assert.match(head, /z-index:\s*3;/);
  assert.match(cssBlock(".mr-drawer-head h2"), /min-width:\s*0;/);
  assert.match(cssBlock(".mr-drawer-head h2"), /overflow-wrap:\s*anywhere;/);
  assert.match(cssBlock(".mr-drawer-head .ds-icon-btn"), /flex:\s*none;/);
  assert.match(css, /\.mr-drawer-head\s*\{[^}]*top:\s*calc\(-1 \* var\(--ds-space-md\)\);/);

  const drawerProgress = cssBlock(".mr-drawer-panel .mr-progress-row");
  assert.match(drawerProgress, /grid-template-columns:\s*44px minmax\(0,\s*1fr\) auto;/);
  const drawerCaption = cssBlock(".mr-drawer-panel .mr-progress-row .mr-caption");
  assert.match(drawerCaption, /grid-column:\s*2 \/ -1;/);
  assert.match(drawerCaption, /text-align:\s*left;/);
  assert.match(drawerCaption, /white-space:\s*normal;/);

  const projectionScroll = cssBlock(".mr-projection-scroll");
  assert.match(projectionScroll, /max-width:\s*100%;/);
  assert.match(projectionScroll, /min-width:\s*0;/);
  assert.match(projectionScroll, /overflow-x:\s*auto;/);
  const projectionTable = cssBlock(".mr-projection-scroll > .ds-table");
  assert.match(projectionTable, /min-width:\s*520px;/);
  assert.match(projectionTable, /table-layout:\s*auto;/);
  const projectionCells = cssBlock(".mr-projection-scroll > .ds-table th, .mr-projection-scroll > .ds-table td");
  assert.match(projectionCells, /white-space:\s*normal;/);
  assert.match(projectionCells, /word-break:\s*keep-all;/);

  const cardSource = readMarket("CapacityProjectionCard.tsx");
  assert.ok(cardSource.includes('<div className="mr-table-scroll mr-projection-scroll"><table className="ds-table">'));
  assert.ok(!cardSource.includes("ds-table-scroll"));
  assert.ok(!cardSource.includes("mr-table-fixed"));
  assert.ok(cardSource.includes('new RegExp("(\\\\d+(?:\\\\.\\\\d+)?)\\\\s*req" + "/s", "gi")'));
  const rawLabel = `KIS 5 ${"req"}/s 수집 예산(1m 조립)`;
  assert.equal(humanizeProviderLabel(rawLabel), "KIS 초당 5회 수집 예산(1m 조립)");
  assert.equal(humanizeProviderLabel(`2.5 ${"req"}/s 상한`), "초당 2.5회 상한");
  const rendered = renderToStaticMarkup(React.createElement(CapacityProjectionCard, { market: "kr", projection }));
  assert.ok(rendered.includes('class="mr-table-scroll mr-projection-scroll"'));
  assert.ok(rendered.includes("KIS 초당 5회 수집 예산(1m 조립)"));
  assert.ok(!rendered.includes(rawLabel));
  assert.ok(!rendered.includes("req" + "/s"));
});

test("UX-P1-3: '내가 담은 종목' panel renders counts, guidance, action buttons, and removable name/code chips", () => {
  const draft = renderToStaticMarkup(React.createElement(ScopeBar, {
    mode: "all",
    minuteCount: 4308,
    projection: null,
    busy: false,
    loading: false,
    draftMode: true,
    draftCount: 2,
    draftItems: [
      { code: "005930", name: "삼성전자" },
      { code: "000660", name: "" },
    ],
    refreshTitle: "tooltip",
    onRefresh: () => {},
    onRequestMode: () => {},
    onOpenDrawer: () => {},
    onConfirmDraft: () => {},
    onCancelDraft: () => {},
    onRemoveDraftCode: () => {},
    onClearDraft: () => {},
  }));
  assert.match(draft, /data-testid="draft-picked-panel"/);
  assert.match(draft, /class="mr-draft-panel"/);
  assert.match(draft, /내가 담은 종목 2개/);
  assert.match(draft, /목록을 확인한 뒤 오른쪽 적용 버튼을 누르면 이 종목들만 수집합니다\./);
  assert.match(draft, /모두 비우기/);
  assert.match(draft, /2종목만 받기 적용/);
  assert.match(draft, /취소/);
  assert.match(draft, /role="list" aria-label="담은 종목 목록"/);
  assert.match(draft, /class="mr-chip mr-chip--active" aria-label="삼성전자 담기 해제"[^>]*>삼성전자 \(005930\) <span aria-hidden="true">×<\/span>/);
  assert.match(draft, /class="mr-chip mr-chip--active" aria-label="000660 담기 해제"[^>]*>000660 <span aria-hidden="true">×<\/span>/);
  assert.ok(!draft.includes('<strong>담은 종목 '));
  assert.ok(!draft.includes('담은 종목 1 ·'));

  const emptyDraft = renderToStaticMarkup(React.createElement(ScopeBar, {
    mode: "all",
    minuteCount: 4308,
    projection: null,
    busy: false,
    loading: false,
    draftMode: true,
    draftCount: 0,
    draftItems: [],
    refreshTitle: "tooltip",
    onRefresh: () => {},
    onRequestMode: () => {},
    onOpenDrawer: () => {},
    onConfirmDraft: () => {},
    onCancelDraft: () => {},
  }));
  assert.match(emptyDraft, /data-testid="draft-picked-panel"/);
  assert.match(emptyDraft, /내가 담은 종목 0개/);
  assert.match(emptyDraft, /아래 검색창에서 \[담기\]를 누르거나 목록에서 체크해 종목을 골라 주세요\./);
  assert.match(emptyDraft, /class="ds-btn ds-btn--secondary ds-btn--sm"[^>]*>취소/);
  assert.ok(!emptyDraft.includes("모두 비우기"));
  assert.ok(!emptyDraft.includes("종목만 받기 적용"));
  assert.ok(!emptyDraft.includes('aria-hidden="true">·</span>'));

  const scopeSource = readMarket("ScopeBar.tsx");
  for (const needle of [
    'data-testid="draft-picked-panel"',
    'className="mr-draft-panel"',
    '내가 담은 종목 {draftCount}개',
    'role="list" aria-label="담은 종목 목록"',
    "mr-chip mr-chip--active",
    "onRemoveDraftCode?.(item.code)",
  ]) {
    assert.ok(scopeSource.includes(needle), `ScopeBar.tsx missing ${needle}`);
  }
});

test("UX-P1-3: toolbar path A, draft-view tabs, and dialog/path B seeding are wired", () => {
  const toolbar = renderToStaticMarkup(React.createElement(RosterToolbar, {
    filter: "all",
    onFilterChange: () => {},
    counts: { all: 12, minute: 3, period: 9, excluded: 1 },
    showExcluded: true,
    selectedCount: 3,
    busy: false,
    onBulkMinute: () => {},
    onBulkExclude: () => {},
    onClearSelection: () => {},
    mode: "all",
    onPickSelectedForDraft: () => {},
  }));
  assert.match(toolbar, /class="ds-btn ds-btn--secondary ds-btn--sm"[^>]*>선택한 3종목만 받기…/);

  const listModeToolbar = renderToStaticMarkup(React.createElement(RosterToolbar, {
    filter: "all",
    onFilterChange: () => {},
    counts: { all: 12, minute: 3, period: 9, excluded: 1 },
    showExcluded: true,
    selectedCount: 3,
    busy: false,
    onBulkMinute: () => {},
    onBulkExclude: () => {},
    onClearSelection: () => {},
    mode: "list",
    onPickSelectedForDraft: () => {},
  }));
  assert.ok(!listModeToolbar.includes("선택한 3종목만 받기…"));

  const draftToolbar = renderToStaticMarkup(React.createElement(RosterToolbar, {
    filter: "all",
    onFilterChange: () => {},
    counts: { all: 12, minute: 3, period: 9, excluded: 1 },
    showExcluded: true,
    selectedCount: 3,
    busy: false,
    onBulkMinute: () => {},
    onBulkExclude: () => {},
    onClearSelection: () => {},
    mode: "all",
    draftMode: true,
    draftView: "picked",
    draftCount: 2,
    onDraftViewChange: () => {},
  }));
  assert.match(draftToolbar, /전체 목록에서 고르기 \(12\)/);
  assert.match(draftToolbar, /담은 종목만 보기 \(2\)/);
  assert.ok(!draftToolbar.includes("분봉 켜기"));
  assert.ok(!draftToolbar.includes("선택한 3종목만 받기…"));

  const dialog = renderToStaticMarkup(React.createElement(ModeSwitchDialog, {
    open: true,
    fromMode: "all",
    toMode: "list",
    allCount: 4308,
    listCount: 0,
    selectedCount: 4,
    busy: false,
    onConfirm: () => {},
    onPickSymbols: () => {},
    onCancel: () => {},
  }));
  assert.match(dialog, /먼저 받을 종목을 골라 주세요\./);
  assert.match(dialog, /종목 고르기/);
  assert.match(dialog, /선택해 둔 4종목/);

  const panelSource = readMarket("CollectionTargetsPanel.tsx");
  assert.match(panelSource, /const \[draftView, setDraftView\] = useState<"all" \| "picked">\("all"\)/);
  assert.match(panelSource, /draftView === "picked"/);
  assert.match(panelSource, /useSymbolNames\(draftCodes\.map\(code => \(\{ market, code \}\)\)\)/);
  assert.match(panelSource, /draftItems=\{draftItems\}/);
  assert.match(panelSource, /onPickSelectedForDraft=\{/);
  assert.match(panelSource, /setDraftMode\(true\);\s*setDraftCodes\(\[\.\.\.state\.selected\]\);\s*setDraftView\("all"\);/);
  assert.match(panelSource, /selected=\{draftMode \? draftCodes : state\.selected\}/);
  assert.match(panelSource, /checked \? \[\.\.\.new Set\(\[\.\.\.previous, code\]\)\] : previous\.filter\(item => item !== code\)/);
  assert.match(panelSource, /onPickSymbols=\{\(\) => \{[\s\S]*?setDraftCodes\(state\.selected\.length > 0 \? \[\.\.\.state\.selected\] : \[\]\)/);
});

test("UX-P1-3: SymbolOmnibox closes on outside click, Escape, and draft mode transitions", () => {
  const source = readMarket("SymbolOmnibox.tsx");
  assert.match(source, /const \[panelOpen, setPanelOpen\] = useState\(false\);/);
  assert.match(source, /const showPanel = panelOpen && Boolean\(trimmed\);/);
  assert.ok(!source.includes("const showPanel = Boolean(trimmed);"));
  assert.match(source, /const containerRef = useRef<HTMLDivElement \| null>\(null\);/);
  assert.match(source, /const inputRef = useRef<HTMLInputElement \| null>\(null\);/);
  assert.match(source, /<div className="mr-omnibox" ref=\{containerRef\}>/);
  assert.match(source, /id="symbol-omnibox"\s+ref=\{inputRef\}/);
  assert.match(source, /setPanelOpen\(Boolean\(val\.trim\(\)\)\);/);
  assert.match(source, /onFocus=\{\(\) => \{ if \(trimmed\) setPanelOpen\(true\); \}\}/);
  assert.match(source, /document\.addEventListener\("mousedown", handleOutsideMouseDown\)/);
  assert.match(source, /containerRef\.current\.contains\(event\.target as Node\)/);
  assert.match(source, /document\.addEventListener\("keydown", handleEscape\)/);
  assert.match(source, /if \(document\.querySelector\("\.mr-modal-layer, \.mr-drawer-layer"\)\) return;/);

  const escapeStart = source.indexOf("function handleEscape");
  const escapeEnd = source.indexOf('document.addEventListener("keydown", handleEscape)', escapeStart);
  const escapeHandler = source.slice(escapeStart, escapeEnd);
  assert.ok(escapeStart >= 0 && escapeEnd > escapeStart);
  assert.match(escapeHandler, /event\.key !== "Escape"/);
  assert.match(escapeHandler, /setPanelOpen\(false\);/);
  assert.match(escapeHandler, /inputRef\.current\?\.focus\(\);/);

  const draftEffectStart = source.indexOf("}, [draftMode]);");
  assert.ok(draftEffectStart > 0);
  const draftEffect = source.slice(source.lastIndexOf("useEffect(() => {", draftEffectStart), draftEffectStart + "}, [draftMode]);".length);
  assert.match(draftEffect, /searchSequence\.current \+= 1;/);
  assert.match(draftEffect, /setQuery\(""\);/);
  assert.match(draftEffect, /setMatches\(\[\]\);/);
  assert.match(draftEffect, /setPanelOpen\(false\);/);
  assert.match(draftEffect, /setSearchError\(null\);/);
  assert.match(draftEffect, /if \(draftMode\) inputRef\.current\?\.focus\(\);/);
  const runAction = source.slice(source.indexOf("async function runResultAction"), source.indexOf("function primaryAction"));
  assert.match(runAction, /setPanelOpen\(false\);/);
});

const observationBlock = (extra: Record<string, unknown> = {}) => ({
  market_timezone: "Asia/Seoul",
  authority: "kr_update_checkpoint",
  scope: "frozen_campaign",
  unit: "planned_task",
  snapshot_id: "kr-one",
  observed_at: "2026-09-04T01:00:00Z",
  source_updated_at: "2026-09-04T01:00:00Z",
  availability: "available",
  reason: null,
  target: { target_date: "2026-09-04" },
  coverage_state: "reported_complete",
  coverage_complete: true,
  reported_coverage_complete: true,
  total: 2,
  processed_count: 2,
  processing_rate_percent: 100,
  coverage_rate_percent: 100,
  blocker_count: 0,
  projection_age_ms: 1,
  projection_stale: false,
  target_freshness: "not_evaluated",
  evidence_level: "checkpoint_reported",
  current_store_verification: "not_performed",
  ...extra,
});

const observationEnvelope = (krExtra: Record<string, unknown> = {}) => ({
  schema_version: 3,
  basis_changes: { schema_version: 1, total: 0, truncated: false, items: [] },
  ingestion_observability: {
    schema_version: 1,
    ectl: observationBlock({
      authority: "ectl_request_ledger",
      scope: "retained_request_history",
      unit: "request",
      market_timezone: null,
      evidence_level: "request_state_reported",
      coverage_state: "unavailable",
      coverage_complete: false,
      reported_coverage_complete: null,
      coverage_rate_percent: null,
    }),
    kr_incremental: observationBlock(krExtra),
    us_incremental: observationBlock({
      authority: "us_update_checkpoint",
      scope: "frozen_run_with_retained_isolation",
      unit: "planned_leg",
      market_timezone: "America/New_York",
      reported_coverage_complete: false,
      coverage_complete: false,
      coverage_state: "reported_incomplete",
    }),
  },
});

test("UX-P2-2: incomplete coverage never prints '모두 최신' while truly complete still does", () => {
  const partial = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: decodeIngestionObservability(observationEnvelope({ coverage_rate_percent: 32.1, processed_count: 1 })),
    freshness: { receivedAtMs: performance.now(), readFailed: false },
  }));
  assert.match(partial, /32\.1% 최신/);
  assert.match(partial, /세부 현황 확인 중/);
  assert.ok(!partial.includes(">모두 최신<"));

  const incompleteFlag = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: decodeIngestionObservability(observationEnvelope({
      coverage_state: "reported_incomplete",
      coverage_complete: false,
      reported_coverage_complete: false,
      coverage_rate_percent: 100,
    })),
    freshness: { receivedAtMs: performance.now(), readFailed: false },
  }));
  assert.match(incompleteFlag, /세부 현황 확인 중/);
  assert.ok(!incompleteFlag.includes(">모두 최신<"));

  const complete = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: decodeIngestionObservability(observationEnvelope()),
    freshness: { receivedAtMs: performance.now(), readFailed: false },
  }));
  assert.match(complete, />모두 최신</);

  const cardsSource = readMarket("IngestionObservationCards.tsx");
  assert.ok(cardsSource.includes('const isTrulyComplete = entry.view.complete && (pct === null || pct >= 99.95);'));
  assert.ok(cardsSource.includes('? "세부 현황 확인 중"'));
  assert.ok(cardsSource.includes('entry.view.label || "나머지 확인 중"'));

  const panelSource = readMarket("CoordinateIssuesPanel.tsx");
  assert.ok(panelSource.includes('<div className="mr-table-scroll"><table className="ds-table ing-table">'));
  assert.ok(!panelSource.includes('<div className="ds-table-scroll"><table className="ds-table ing-table mr-table-fixed">'));
  assert.match(cssBlock(".mr-table-scroll"), /overflow-x:\s*auto;/);
  assert.match(cssBlock(".mr-table-scroll"), /contain:\s*inline-size;/);
  for (const selector of ["#coordinate-issues", ".mr-details-body"]) {
    const block = cssBlock(selector);
    assert.match(block, /min-width:\s*0;/);
    assert.match(block, /max-width:\s*100%;/);
    assert.match(block, /overflow-x:\s*hidden;/);
  }
});

test("UX-P2-4: loading feedback distinguishes scope summary and stored data loading states", () => {
  const loadingScope = renderToStaticMarkup(React.createElement(ScopeBar, {
    mode: "all",
    minuteCount: null,
    projection: null,
    busy: false,
    loading: true,
    draftMode: false,
    draftCount: 0,
    refreshTitle: "tooltip",
    onRefresh: () => {},
    onRequestMode: () => {},
    onOpenDrawer: () => {},
    onConfirmDraft: () => {},
    onCancelDraft: () => {},
  }));
  assert.match(loadingScope, /종목 목록과 수집 용량을 확인하고 있어요…/);

  const idleScope = renderToStaticMarkup(React.createElement(ScopeBar, {
    mode: "all",
    minuteCount: null,
    projection: null,
    busy: false,
    loading: false,
    draftMode: false,
    draftCount: 0,
    refreshTitle: "tooltip",
    onRefresh: () => {},
    onRequestMode: () => {},
    onOpenDrawer: () => {},
    onConfirmDraft: () => {},
    onCancelDraft: () => {},
  }));
  assert.match(idleScope, /용량 정보를 확인하고 있어요/);
  assert.ok(!idleScope.includes("종목 목록과 수집 용량을 확인하고 있어요"));

  const storedLoading = renderToStaticMarkup(React.createElement(StoredDataView, {
    market: "us",
    data: null,
    loading: true,
    busy: false,
    offset: 0,
    trashOpen: false,
    trash: null,
    trashLoading: false,
    trashOffset: 0,
    onPage: () => {},
    onDelete: () => {},
    onToggleTrash: () => {},
    onTrashPage: () => {},
    onRestore: () => {},
  }));
  assert.match(storedLoading, /role="status" class="mr-status-line">저장된 시세 파일과 디스크 사용량을 확인하고 있어요…</);
  assert.match(storedLoading, /aria-busy="true"/);
  assert.match(storedLoading, /mr-skeleton-block/);
  const storedSource = readMarket("StoredDataView.tsx");
  assert.ok(storedSource.includes('<p role="status" className="mr-status-line">저장된 시세 파일과 디스크 사용량을 확인하고 있어요…</p>'));
});
