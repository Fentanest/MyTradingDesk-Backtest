import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { ActivityStrip } from "../../components/markets/ActivityStrip";
import { RosterTable } from "../../components/markets/RosterTable";
import { ScopeBar } from "../../components/markets/ScopeBar";
import { SymbolQuickCheckCard } from "../../components/markets/SymbolQuickCheckCard";

const readRel = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");

test("BB-FE-002 / BB-BT-UI-014 / BB-FE-031: password modal z-index 300, focus trap, --ds-scrim, omnibox guard", () => {
  const shellCss = readRel("../../components/layout/shell-redesign.css");
  const marketsCss = readRel("../../components/markets/markets-redesign.css");
  const shellTsx = readRel("../../components/layout/BacktesterShell.tsx");
  const omniboxTsx = readRel("../../components/markets/SymbolOmnibox.tsx");

  assert.match(shellCss, /\.mr-session-modal-layer\s*\{[^}]*z-index:\s*300;[^}]*background:\s*var\(--ds-scrim\);/);
  assert.ok(!shellCss.includes("color-mix(in srgb, var(--ds-ink) 42%, transparent)"));
  assert.ok(!marketsCss.includes("color-mix(in srgb, var(--ds-ink) 42%, transparent)"));
  assert.match(marketsCss, /\.mr-modal-layer\s*\{[^}]*background:\s*var\(--ds-scrim\);/);
  assert.match(marketsCss, /\.mr-drawer-layer\s*\{[^}]*background:\s*var\(--ds-scrim\);/);

  assert.match(shellTsx, /useFocusTrap/);
  assert.match(shellTsx, /const passwordFormRef = useFocusTrap<HTMLFormElement>\(passwordOpen,\s*cancelPassword,\s*undefined,\s*\{[\s\S]*?closeOnEscape:\s*!passwordBusy[\s\S]*?lockBodyScroll:\s*true[\s\S]*?\}\)/);
  assert.match(shellTsx, /ref=\{passwordFormRef\}/);
  assert.ok(omniboxTsx.includes(".mr-session-modal-layer"));
});

test("BB-FE-033 / BB-FE-044: ModalDialog scroll lock + dismissible busy guards + MinuteCapacityDrawer orphan guard", () => {
  const modal = readRel("../../components/markets/ModalDialog.tsx");
  const confirm = readRel("../../components/markets/ConfirmDialog.tsx");
  const modeSwitch = readRel("../../components/markets/ModeSwitchDialog.tsx");
  const guide = readRel("../../components/markets/ExcludeGuideSheet.tsx");
  const drawer = readRel("../../components/markets/MinuteCapacityDrawer.tsx");

  assert.match(modal, /dismissible\?: boolean/);
  assert.match(modal, /useFocusTrap<HTMLDivElement>\(open,\s*handleClose,\s*undefined,\s*\{[\s\S]*?lockBodyScroll:\s*true[\s\S]*?closeOnEscape:\s*dismissible[\s\S]*?\}\)/);
  assert.match(modal, /event\.target === event\.currentTarget && dismissible/);

  for (const [name, src] of [
    ["ConfirmDialog", confirm],
    ["ModeSwitchDialog", modeSwitch],
    ["ExcludeGuideSheet", guide],
    ["MinuteCapacityDrawer", drawer],
  ] as const) {
    assert.match(src, /dismissible=\{!busy\}/, `${name} passes dismissible={!busy}`);
  }
  assert.match(drawer, /open=\{open && pendingBulk !== null\}/);
});

test("BB-FE-015: ActivityStrip disables toast action while busy/loading and keeps toast when blocked", () => {
  const loadingHtml = renderToStaticMarkup(React.createElement(ActivityStrip, {
    busy: false,
    loading: true,
    error: null,
    toast: { message: "제외했어요.", actionLabel: "되돌리기", onAction: () => false },
    partial: null,
    uncertain: null,
    batchProgress: null,
    progressDelayed: false,
    onRetryUncertain: () => {},
    onReloadUncertain: () => {},
    onRetryPending: () => {},
    onClearToast: () => {},
  }));
  assert.match(loadingHtml, /disabled=""[^>]*>되돌리기/);

  const stripSrc = readRel("../../components/markets/ActivityStrip.tsx");
  const hookSrc = readRel("../../components/markets/useCollectionTargets.ts");
  assert.match(stripSrc, /disabled=\{busy \|\| loading\}/);
  assert.match(stripSrc, /if \(result === false\) return;/);
  assert.match(hookSrc, /addCodes\(codes, label\)\.then\(outcome => outcome\.ok\)/);
  assert.match(hookSrc, /includeCode\(codes\[0\], label, true\)\.then\(result => result\.ok\)/);
});

test("BB-FE-016 / BB-FE-034: SymbolOmnibox & SymbolQuickCheckCard reuse useListboxNavigation, guard Enter, no nested button", () => {
  const omnibox = readRel("../../components/markets/SymbolOmnibox.tsx");
  const quick = readRel("../../components/markets/SymbolQuickCheckCard.tsx");

  assert.match(omnibox, /useListboxNavigation/);
  assert.match(omnibox, /if \(searching \|\| busy\)/);
  assert.match(omnibox, /if \(val\.trim\(\) !== trimmed\)/);

  assert.match(quick, /useListboxNavigation/);
  assert.match(quick, /useOutsideClick/);
  assert.match(quick, /aria-activedescendant=\{listbox\.activeDescendantId\}/);
  assert.match(quick, /if \(event\.key === "Enter" && \(searching \|\| analyzing\)\)/);
  const listboxSection = quick.slice(quick.indexOf('id="quick-check-listbox"'));
  assert.ok(!listboxSection.includes("<button"), "QuickCheck role=option must not contain nested <button>");
});

test("BB-FE-039: useCollectionTargets single transaction lock for confirmDraftSwitch + mounted guard + ScopeBar chip disabled", () => {
  const hook = readRel("../../components/markets/useCollectionTargets.ts");
  assert.match(hook, /holdLock\?: boolean/);
  const draftFn = hook.slice(hook.indexOf("async function confirmDraftSwitch"), hook.indexOf("function retryUncertain"));
  assert.match(draftFn, /mutationLock\.current = true;/);
  assert.match(draftFn, /setBusy\(true\);/);
  assert.match(draftFn, /holdLock:\s*true/);
  assert.match(draftFn, /finally\s*\{[\s\S]*?mutationLock\.current = false;[\s\S]*?setBusy\(false\);/);
  assert.match(hook, /if \(mounted\.current\) \{\s*setBatchProgress\(null\);\s*setBusy\(false\);\s*\}/);

  const busyScope = renderToStaticMarkup(React.createElement(ScopeBar, {
    mode: "all",
    minuteCount: 10,
    projection: null,
    busy: true,
    loading: false,
    draftMode: true,
    draftCount: 1,
    draftItems: [{ code: "005930", name: "삼성전자" }],
    refreshTitle: "t",
    onRefresh: () => {},
    onRequestMode: () => {},
    onOpenDrawer: () => {},
    onConfirmDraft: () => {},
    onCancelDraft: () => {},
    onRemoveDraftCode: () => {},
    onClearDraft: () => {},
  }));
  assert.match(busyScope, /aria-label="삼성전자 담기 해제" disabled=""/);
});

test("BB-BT-UI-003 / 005 / 008 / 017 / 018: mobile CSS, shell badge, RosterTable status & select-all, concise placeholders", () => {
  const marketsCss = readRel("../../components/markets/markets-redesign.css");
  const shellCss = readRel("../../components/layout/shell-redesign.css");
  const shellTsx = readRel("../../components/layout/BacktesterShell.tsx");
  const omnibox = readRel("../../components/markets/SymbolOmnibox.tsx");

  assert.match(marketsCss, /\.ds-segment\s*\{[^}]*overflow-x:\s*auto;[^}]*-webkit-overflow-scrolling:\s*touch;/);
  assert.match(marketsCss, /\.ds-segment button\s*\{[^}]*flex:\s*0 0 auto;[^}]*white-space:\s*nowrap;/);
  assert.match(marketsCss, /\.mr-table-scroll \.mr-badrow-table\s*\{[^}]*min-width:\s*820px;/);
  assert.match(marketsCss, /\.mr-chip-row\s*\{[^}]*align-items:\s*center;/);
  assert.match(marketsCss, /@media \(max-width: 640px\)[\s\S]*?\.mr-row--end\s*\{[^}]*align-items:\s*flex-end;/);

  assert.doesNotMatch(shellTsx, /top:\s*-7,\s*right:\s*-12/);
  assert.match(
    shellCss,
    /\.ds-backtester-mobile-nav-badge\s*\{[^}]*top:\s*-6px;[^}]*left:\s*calc\(100%\s*\+\s*2px\);[^}]*pointer-events:\s*none;/,
  );

  const rosterHtml = renderToStaticMarkup(React.createElement(RosterTable, {
    market: "kr",
    mode: "all",
    targetsLoaded: true,
    loading: false,
    selected: [],
    rows: [{ code: "005930" }, { code: "000660", excluded: true }],
    busy: false,
    filter: "all",
    minuteRaw: () => true,
    onSelect: () => {},
    onToggleMinute: () => {},
    onRemove: () => {},
    onExclude: () => {},
    onInclude: () => {},
  }));
  assert.match(rosterHtml, /aria-label="현재 페이지 전체 선택"/);
  assert.match(rosterHtml, /수집 대상/);
  assert.match(rosterHtml, /제외됨/);
  assert.ok(!rosterHtml.includes('<td class="mr-col-status"></td>'), "RosterTable must have no empty status cells");

  const quickHtml = renderToStaticMarkup(React.createElement(SymbolQuickCheckCard));
  assert.match(quickHtml, /placeholder="종목명·코드로 백테스트 가능 여부 확인"/);
  assert.match(omnibox, /placeholder="종목명·코드 입력 \(추가\/제외\)"/);
});
