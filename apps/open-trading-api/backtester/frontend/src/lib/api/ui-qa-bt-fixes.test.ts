import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import ts from "typescript";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { IngestionObservationCards } from "../../components/markets/IngestionObservationCards";
import { problemText } from "../../components/markets/provider-bad-rows-display";
import { OptimizationControls } from "../../components/backtest/OptimizationControls";
import { runtimeParamLabel } from "../../components/strategy-editor/RuntimeParamInputs";
import { decodeIngestionObservability } from "./ingestion-observability";
import { expectedEvidencePresentation } from "./ingestion-controls";
import type { PublicItem } from "./provider-bad-rows";

const block = (extra = {}) => ({
  market_timezone: "Asia/Seoul", authority: "kr_update_checkpoint", scope: "frozen_campaign", unit: "planned_task",
  snapshot_id: "kr-one", observed_at: "2026-09-04T01:00:00Z", source_updated_at: "2026-09-04T01:00:00Z",
  availability: "available", reason: null, target: { target_date: "2026-09-04" }, coverage_state: "reported_complete",
  coverage_complete: true, reported_coverage_complete: true, total: 2, processed_count: 2,
  processing_rate_percent: 100, coverage_rate_percent: 100, blocker_count: 0, projection_age_ms: 1,
  projection_stale: false, target_freshness: "not_evaluated", evidence_level: "checkpoint_reported",
  current_store_verification: "not_performed", ...extra,
});
const unavailableEnvelope = () => ({
  schema_version: 3,
  ingestion_observability: {
    schema_version: 1,
    ectl: block({ authority: "ectl_request_ledger", scope: "retained_request_history", unit: "request", market_timezone: null, availability: "unavailable", coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null, total: null, processed_count: null, processing_rate_percent: null, coverage_rate_percent: null, blocker_count: null, projection_age_ms: null, projection_stale: true, evidence_level: "request_state_reported" }),
    kr_incremental: block({ availability: "unavailable", coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null, total: null, processed_count: null, processing_rate_percent: null, coverage_rate_percent: null, blocker_count: null, projection_age_ms: null, projection_stale: true }),
    us_incremental: block({ authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York", availability: "unavailable", coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null, total: null, processed_count: null, processing_rate_percent: null, coverage_rate_percent: null, blocker_count: null, projection_age_ms: null, projection_stale: true }),
  },
});

test("BT-UI-05: initial summary load shows calm loading state, while failures/unavailable stay fail-closed", () => {
  const loading = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: null,
    freshness: { receivedAtMs: null, readFailed: false },
    loading: true,
  }));
  assert.match(loading, /aria-busy="true"/);
  assert.ok(!loading.includes("불러오는 중"));
  assert.ok(!loading.includes("수집 상태를 확인하지 못했어요"));
  assert.ok(!loading.includes("확인 필요"));

  const emptyFailure = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: null,
    freshness: { receivedAtMs: null, readFailed: false },
    loading: false,
  }));
  assert.match(emptyFailure, /수집 상태를 확인하지 못했어요/);
  assert.match(emptyFailure, /다시 확인/);
  assert.ok(!emptyFailure.includes('data-coverage-complete="true"'));

  const failedInitial = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: null,
    freshness: { receivedAtMs: null, readFailed: true },
    loading: true,
  }));
  assert.match(failedInitial, /수집 상태를 확인하지 못했어요/);
  assert.match(failedInitial, /다시 확인/);
  assert.ok(!failedInitial.includes("상태 미확인"));

  const unavailable = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: decodeIngestionObservability(unavailableEnvelope()),
    freshness: { receivedAtMs: performance.now(), readFailed: false },
    loading: false,
  }));
  assert.match(unavailable, /자료 미제공/);
  assert.ok(!unavailable.includes('data-coverage-complete="true"'));
  assert.ok(!unavailable.includes("불러오는 중"));

  const panel = fs.readFileSync(new URL("../../components/markets/CandleIngestionPanel.tsx", import.meta.url), "utf8");
  assert.match(panel, /loading=\{summaryLoading\}/);
  assert.match(panel, /const summaryLoading = status === null && !summaryPoll\.failed && summaryPoll\.failureSincePerfMs === null;/);
});

test("BT-UI-07: semantic status badges use market-independent tokens, not direction colors", () => {
  const css = fs.readFileSync(new URL("../../generated/frontend-shared/design/primitives.css", import.meta.url), "utf8");
  for (const [name, token] of [["success", "--ds-success"], ["warning", "--ds-warning"], ["danger", "--ds-danger"]] as const) {
    // primitives.css의 .ds-badge(0,1,0)를 이기려면 compound selector(0,2,0)여야 한다.
    assert.match(css, new RegExp(`\\.ds-badge\\.ds-badge--${name}\\s*\\{[^}]*var\\(${token}\\)`), name);
  }
  const evidence = expectedEvidencePresentation({
    coverage_complete: true, coverage_state: "complete_ls", reason: null, validation: "verified",
  }, false);
  assert.equal(evidence.badge, "자료 있음");
  assert.equal(evidence.tone, "success");
  const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");
  const capacity = read("../../components/markets/CapacityProjectionCard.tsx");
  assert.match(capacity, /"ds-badge--success", "예산 내"/);
  assert.match(capacity, /"ds-badge--danger", "예산 초과"/);
  assert.ok(!/ds-badge--up|ds-badge--down/.test(capacity));
  for (const [rel, expected] of [
    ["../../components/backtest/RecentBacktests.tsx", "ds-badge--warning"],
    ["../../components/layout/BacktesterShell.tsx", "ds-badge--muted"],
    ["../../components/markets/ProviderBadRowsPanel.tsx", "ds-badge--warning"],
    ["../../components/strategy-editor/StrategyCompatibilityPanel.tsx", "COMPATIBILITY_BADGE_CLASS"],
    ["../../components/markets/IngestionObservationCards.tsx", "ds-badge--muted"],
  ] as const) {
    const text = read(rel);
    assert.ok(text.includes(expected), `${rel} uses ${expected}`);
    assert.ok(!/ds-badge--up|ds-badge--down/.test(text), `${rel} has no direction badge misuse`);
  }
  assert.ok(!read("../../components/layout/BacktesterShell.tsx").includes("ds-badge--warning"));
  const badgeLabels = read("../../lib/strategy-editor/display-labels.ts");
  assert.ok(badgeLabels.includes('compatible: "ds-badge--success"'));
  assert.ok(badgeLabels.includes('warning: "ds-badge--warning"'));
  const page = read("../../app/backtest/page.tsx");
  assert.match(page, /ds-badge--warning" data-testid="backtest-result-low-confidence"/);
});

test("BT-UI-11: raw US identity warning codes render as Korean explanations", () => {
  const source = fs.readFileSync(new URL("../../app/backtest/page.tsx", import.meta.url), "utf8");
  const tree = ts.createSourceFile("page.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let expression = "";
  let confidenceInitializer = "";
  function visit(node: ts.Node) {
    if (ts.isVariableDeclaration(node) && node.name.getText(tree) === "isLowConfidence") confidenceInitializer = node.initializer!.getText(tree);
    if (ts.isConditionalExpression(node) && node.getText(tree).includes("result.data_warnings.map")) expression = node.getText(tree);
    ts.forEachChild(node, visit);
  }
  visit(tree);
  assert.ok(expression && confidenceInitializer);
  const compiled = ts.transpileModule(`const isLowConfidence = ${confidenceInitializer}; return (${expression});`, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.React },
  }).outputText;
  const renderWarning = new Function("React", "result", compiled);
  const codeHtml = renderToStaticMarkup(renderWarning(React, { data_warnings: ["us_identity_provisional_unverified"] }));
  assert.ok(codeHtml.includes("미국 종목 상장·식별 이력이 임시 추정 상태여서 생존 편향이나 구간 오차가 있을 수 있습니다."));
  assert.ok(!codeHtml.includes("us_identity_provisional_unverified"));
  const ordinary = "AAPL: 실행 기간의 종목 구성에 포함되었는지 확인할 수 없습니다.";
  const plainHtml = renderToStaticMarkup(renderWarning(React, { data_warnings: [ordinary] }));
  assert.ok(plainHtml.includes(ordinary));
});

test("BT-UI-11: KIS raw field names are mapped only in the human problem summary", () => {
  const fields = ["stck_oprc", "stck_hgpr", "stck_lwpr", "stck_clpr", "stck_prpr", "acml_vol", "cntg_vol"];
  const item = {
    violation_kinds: ["nonpositive_price"],
    problem_fields: fields,
    parsed_ohlcv: { open: 0, high: 0, low: 0, close: 0, volume: 0 },
  } as unknown as PublicItem;
  assert.equal(problemText(item), "가격 0 이하 (시가·고가·저가·종가·현재가·거래량·거래량)");
  assert.deepEqual(item.problem_fields, fields, "raw problem field list is not mutated");
});

test("BT-UI-06: no button remains with bare ds-btn class without a variant", () => {
  const root = new URL("../../", import.meta.url);
  const files: string[] = [];
  const walk = (dir: URL) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const child = new URL(entry.name, dir);
      if (entry.isDirectory()) walk(new URL(`${entry.name}/`, dir));
      else if (/\.(ts|tsx)$/.test(entry.name) && !/\.test\.(ts|tsx)$/.test(entry.name)) files.push(fs.readFileSync(child, "utf8"));
    }
  };
  walk(root);
  assert.ok(files.length > 0);
  for (const source of files) {
    assert.ok(!/"ds-btn"|'ds-btn'/.test(source), "bare ds-btn literal remains");
  }
  const manual = fs.readFileSync(new URL("../../components/markets/ManualIngestionPanel.tsx", import.meta.url), "utf8");
  assert.match(manual, /role="tab" aria-selected=\{market === value\}/);
});

test("BT-UI-09: backtester scroll container and strategy fieldset contain absolute sr-only legends", () => {
  const css = fs.readFileSync(new URL("../../app/globals.css", import.meta.url), "utf8");
  assert.match(css, /\.ds-backtester-main\s*\{[^}]*position:\s*relative/);
  assert.match(css, /\.se-fields\s*\{[^}]*position:\s*relative/);
  const editor = fs.readFileSync(new URL("../../components/strategy-editor/StrategyEditor.tsx", import.meta.url), "utf8");
  assert.match(editor, /<fieldset[^>]*className="se-fields"><legend className="sr-only">/);
});

test("BT-UI-11: optimization controls show Korean parameter labels with key suffixes", () => {
  const page = fs.readFileSync(new URL("../../app/backtest/page.tsx", import.meta.url), "utf8");
  assert.match(page, /yamlParamNames\(importedYaml\)\.map\(name => \(\{ name, label: runtimeParamLabel\(\{ name \}\) \}\)\)/);
  assert.match(page, /Object\.entries\(selectedStrategy\?\.params \?\? \{\}\)\.map\(\(\[name, definition\]\) => \(\{ name, label: runtimeParamLabel\(\{ name, label: definition\.label \}\) \}\)\)/);
  assert.ok(!page.includes("label: name"));
  const html = renderToStaticMarkup(React.createElement(OptimizationControls, {
    params: [
      { name: "fast_period", label: runtimeParamLabel({ name: "fast_period" }) },
      { name: "slow_period", label: runtimeParamLabel({ name: "slow_period" }) },
    ],
    drafts: {},
    onDraftsChange: () => {},
    objective: "sharpe",
    onObjectiveChange: () => {},
    walk: { mode: "off", folds: 3, oosRatioPct: 20 },
    onWalkChange: () => {},
  }));
  assert.ok(html.includes("단기 이동평균 기간 탐색 후보"));
  assert.ok(html.includes("장기 이동평균 기간 탐색 후보"));
});

test("BT-UI-04: mobile nav fits four tabs without 88px fixed columns and scrolls active item into view", () => {
  const shell = fs.readFileSync(new URL("../../components/layout/BacktesterShell.tsx", import.meta.url), "utf8");
  const css = fs.readFileSync(new URL("../../components/layout/shell-redesign.css", import.meta.url), "utf8");
  assert.ok(!shell.includes("minmax(88px"));
  assert.match(shell, /activeItemRef\.current\?\.scrollIntoView\(\{ inline: "nearest", block: "nearest" \}\)/);
  assert.match(css, /\.ds-backtester-shell \.ds-backtester-mobile-nav\s*\{[^}]*grid-template-columns: repeat\(4, minmax\(0, 1fr\)\);/);
  assert.match(css, /white-space: nowrap/);
});

test("BT-UI-R2-01: screener fields wrap and backtest workbench does not overflow narrow viewports", () => {
  const css = fs.readFileSync(new URL("../../app/globals.css", import.meta.url), "utf8");
  assert.match(css, /\.ds-screener-fields\s*\{[^}]*flex-wrap:\s*wrap/);
  assert.match(css, /\.ds-screener-fields\s*\{[^}]*min-width:\s*0/);
  assert.match(css, /\.ds-screener-fields\s*\{[^}]*max-width:\s*100%/);
  assert.match(css, /\.ds-screener-fields \.ds-field\s*\{[^}]*max-width:\s*100%/);
  assert.match(css, /\.ds-backtest-settings\s*\{[^}]*min-width:\s*0/);
  assert.match(css, /@media\s*\(max-width:\s*900px\)[\s\S]*?\.ds-backtest-grid\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)/);
});
