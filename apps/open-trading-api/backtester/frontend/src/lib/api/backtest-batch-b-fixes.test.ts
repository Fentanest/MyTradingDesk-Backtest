import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { extractPastedStockCodes } from "../../components/symbols/stock-paste";

const SRC_ROOT = path.resolve(import.meta.dirname, "../..");
const read = (rel: string) => readFileSync(path.join(SRC_ROOT, rel), "utf8");

test("BB-FE-013: extractPastedStockCodes intercepts code lists and KR 6-digit codes, never symbol names", () => {
  assert.deepEqual(extractPastedStockCodes("005930", "kr"), ["005930"]);
  assert.deepEqual(extractPastedStockCodes("005930, 000660\n035420", "kr"), ["005930", "000660", "035420"]);
  assert.equal(extractPastedStockCodes("삼성전자", "kr"), null);
  assert.equal(extractPastedStockCodes("삼성전자 현대차", "kr"), null);

  assert.deepEqual(extractPastedStockCodes("AAPL, NVDA, MSFT", "us"), ["AAPL", "NVDA", "MSFT"]);
  assert.deepEqual(extractPastedStockCodes("BRK.B\nGOOGL", "us"), ["BRK.B", "GOOGL"]);
  assert.equal(extractPastedStockCodes("Apple", "us"), null);
  assert.equal(extractPastedStockCodes("Berkshire Hathaway", "us"), null);
  assert.equal(extractPastedStockCodes("삼성전자", "us"), null);
  assert.equal(extractPastedStockCodes("   ", "kr"), null);
});

test("BB-FE-006 / BB-FE-032 / BB-FE-035 / BB-FE-045 / BB-BT-UI-016: backtest page contracts", () => {
  const page = read("app/backtest/page.tsx");
  assert.match(page, /if\s*\(\(queryMarket === "kr" \|\| queryMarket === "us" \|\| querySymbol\) && !queryRun\)\s*\{\s*handoffRequested\.current = true;/);
  assert.match(page, /id="period"\s+align="right"/);
  assert.match(page, /id="settings"\s+align="right"/);
  assert.match(page, /<RecentBacktests[\s\S]*open=\{runPopover === "history"\}/);
  assert.match(page, /resultTab === "signals" && activeYaml/);
  assert.match(page, /shiftMonthsYmd\(anchorText, -months\)/);

  const factsheetCalls = page.match(/onClick=\{\(\) => void handleFactsheetDownload\(\)\}/g) ?? [];
  assert.equal(factsheetCalls.length, 1, "factsheet PDF download button should appear exactly once");
  assert.match(page, /label:\s*"추정 수용 규모",\s*value:\s*formatCurrency\(result\.metrics\.other\.estimated_capacity\)/);
});

test("BB-FE-032 / BB-FE-041: RunPopover & RecentBacktests outside click and controlled state", () => {
  const popover = read("components/backtest/RunPopover.tsx");
  const recent = read("components/backtest/RecentBacktests.tsx");
  assert.match(popover, /useOutsideClick\(\[triggerRef, popoverRef\]/);
  assert.match(recent, /useOutsideClick\(\[triggerRef, popoverRef\]/);
  assert.match(recent, /open\?: boolean;\s*onOpenChange\?: \(next: boolean\) => void;/);
});

test("BB-FE-035 / BB-BT-UI-012: SignalPreviewPanel abort & PriceSignalChart volume/padding/hover guards", () => {
  const panel = read("components/charts/SignalPreviewPanel.tsx");
  const chart = read("components/charts/PriceSignalChart.tsx");
  assert.match(panel, /abortRef\.current\?\.abort\(\)/);
  assert.match(panel, /previewStrategySignals\(buildSignalPreviewRequest\([\s\S]*?\),\s*controller\.signal\)/);
  assert.match(chart, /lastValueVisible:\s*false,\s*priceLineVisible:\s*false/);
  assert.match(chart, /rightOffset:\s*2/);
  assert.match(chart, /from:\s*-2/);
  assert.match(chart, /rawHover < data\.candles\.length/);
});

test("BB-FE-042: layout.tsx theme init script and fallbackFontVars", () => {
  const layout = read("app/layout.tsx");
  assert.match(layout, /<html lang="ko" suppressHydrationWarning>/);
  assert.match(layout, /ds-theme/);
  assert.match(layout, /const fallbackFontVars\s*=/);
});

test("BB-FE-007 / BB-FE-012 / BB-FE-038 / BB-BT-UI-001..015: globals.css stacking, dark, and layout rules", () => {
  const css = read("app/globals.css");
  assert.match(css, /@custom-variant dark \(&:where\(\[data-theme="dark"\], \[data-theme="dark"\] \*\)\);/);
  assert.match(css, /\.se-drawer-layer\s*\{[^}]*background:\s*var\(--ds-scrim\)/);
  assert.match(css, /\.se-bt-runbar::before\s*\{[^}]*backdrop-filter:\s*blur\(10px\)/);
  assert.match(css, /\.se-topbar::before\s*\{[^}]*backdrop-filter:\s*blur\(8px\)/);
  assert.match(css, /\.se-bt-runbar:has\(\.se-bt-popover\)\s*\{\s*z-index:\s*65;\s*\}/);
  assert.match(css, /\.se-topbar:has\(\.se-menu\)\s*\{\s*z-index:\s*65;\s*\}/);
  assert.match(css, /\.se-page \.se-intent-card\s*\{\s*position:\s*static;\s*top:\s*auto;\s*\}/);
  assert.match(css, /\.se-page input:not\(\[type=checkbox\]\):not\(\.pl-10\)/);
  assert.match(css, /\.se-page input\.pl-10\s*\{[^}]*padding:\s*10px 10px 10px 2\.5rem;/);
  assert.match(css, /\.se-risk-unit-group\s*\{[^}]*white-space:\s*nowrap;/);
  assert.match(css, /\.se-studio\.se-studio--graph\s*\{\s*grid-template-columns:\s*minmax\(0, 1fr\);\s*\}/);
  assert.match(css, /\.se-graph-node\s*\{\s*scroll-margin-top:\s*120px;\s*\}/);
  assert.match(css, /\.se-exec-tf-select\s*\{[^}]*width:\s*auto;/);
  assert.match(
    css,
    /\.se-page select\.se-exec-tf-select,\s*\.ds-select\.se-exec-tf-select\s*\{[^}]*width:\s*auto;\s*min-width:\s*110px;\s*max-width:\s*180px;\s*margin-left:\s*auto;/,
  );
  assert.match(css, /\.ds-empty \.ds-row\s*\{\s*justify-content:\s*center;\s*\}/);
  assert.match(css, /\.se-bt-chart-stage--compact\s*\{\s*min-height:\s*0;\s*\}/);
  assert.doesNotMatch(css, /\.ds-backtest-equity-chart\s*\{\s*margin-top:\s*(210|280)px;/);
});
