import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import {
  applySignalPreviewInitial,
  resolveSignalPreviewInitial,
  signalPreviewSyncSignature,
} from "./signal-preview-sync";
import { formatMobileBadgeCount } from "../mobile-nav-badge";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");

test("BT-UI-R3-01: 공유 strategy-flow-editor.css 는 정식 디자인 토큰을 사용한다", () => {
  const css = read("../../generated/frontend-shared/design/strategy-flow-editor.css");
  for (const banned of ["--ds-text", "--ds-surface-2", "--ds-border", "--font-geist-mono"]) {
    assert.ok(!css.includes(banned), `banned token remains: ${banned}`);
  }
  assert.match(css, /var\(--ds-surface\)/);
  assert.match(css, /var\(--ds-ink\)/);
  assert.match(css, /var\(--ds-font-mono\)/);
});

test("BT-UI-R3-03: 결과 전환 시 SignalPreviewPanel 초기 상태가 KR → US → KR 로 동기화된다", () => {
  const page = read("../../app/backtest/page.tsx");
  const panel = read("../../components/charts/SignalPreviewPanel.tsx");
  assert.match(page, /<SignalPreviewPanel\b[^>]*\bkey=\{`\$\{result\.run_id \?\? ""\}:\$\{market\}:\$\{selectedStocks\[0\] \?\? ""\}:\$\{interval\}:\$\{startDate\}:\$\{endDate\}`\}/);
  assert.match(panel, /useEffect\(\(\) => \{/);
  assert.match(panel, /applySignalPreviewInitial\(/);
  assert.match(panel, /setData\(null\)/);
  assert.match(panel, /setError\(""\)/);

  const krInitial = { market: "kr" as const, symbol: "000250", timeframe: "1d", startDate: "2025-01-02", endDate: "2025-06-30" };
  const usInitial = { market: "us" as const, symbol: "AAPL", timeframe: "60m", startDate: "2025-03-03", endDate: "2025-09-30" };
  const krAgain = { market: "kr" as const, symbol: "005930", timeframe: "1d", startDate: "2024-11-01", endDate: "2025-04-30" };

  const first = resolveSignalPreviewInitial(krInitial, ["000250"]);
  assert.deepEqual(first, { market: "kr", symbol: "000250", timeframe: "1d", startDate: "2025-01-02", endDate: "2025-06-30" });
  const same = applySignalPreviewInitial(first, krInitial, ["000250"]);
  assert.equal(same.resetResult, false);
  assert.equal(same.state, first);

  const toUs = applySignalPreviewInitial(first, usInitial, ["AAPL"]);
  assert.equal(toUs.resetResult, true);
  assert.deepEqual(toUs.state, { market: "us", symbol: "AAPL", timeframe: "60m", startDate: "2025-03-03", endDate: "2025-09-30" });

  const backToKr = applySignalPreviewInitial(toUs.state, krAgain, ["005930"]);
  assert.equal(backToKr.resetResult, true);
  assert.deepEqual(backToKr.state, { market: "kr", symbol: "005930", timeframe: "1d", startDate: "2024-11-01", endDate: "2025-04-30" });
  assert.notEqual(signalPreviewSyncSignature(first), signalPreviewSyncSignature(toUs.state));
});

test("BT-UI-R3-04: BacktesterShell 모바일 배지는 축약되고 CSS 토큰 규칙을 유지한다", () => {
  assert.equal(formatMobileBadgeCount(32305), "999+");
  assert.equal(formatMobileBadgeCount(1000), "999+");
  assert.equal(formatMobileBadgeCount(999), "999");
  assert.equal(formatMobileBadgeCount(42), "42");
  const shell = read("../../components/layout/BacktesterShell.tsx");
  assert.match(shell, /aria-label=\{`미처리 \$\{unhandled\}건`\}>\{formatMobileBadgeCount\(unhandled \?\? 0\)\}/);
  assert.doesNotMatch(shell, /style=\{\{ position: "absolute", top: -7, right: -12 \}\}/);
  const shellCss = read("../../components/layout/shell-redesign.css");
  assert.match(shellCss, /\.ds-backtester-mobile-nav-badge\s*\{[^}]*top:\s*-6px;[^}]*left:\s*calc\(100%\s*\+\s*2px\);/);

  const css = read("../../app/globals.css");
  assert.match(css, /@media \(max-width: 900px\) \{[\s\S]*?\.ds-backtest-chart-tooltip\s*\{[^}]*max-height:[^}]*overflow-y:\s*auto/);
  assert.doesNotMatch(css, /\.ds-backtest-equity-chart\s*\{[^}]*margin-top:\s*(?:210|280)px/);
});
