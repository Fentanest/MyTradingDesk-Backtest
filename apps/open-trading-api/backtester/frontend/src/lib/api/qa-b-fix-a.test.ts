import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import ts from "typescript";
import * as React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { ApiError } from "./client";
import { userMessage } from "./user-message";
import { benchmarkSeriesForResult } from "./backtest-benchmark";
import { canSubmitBacktest, isValidInitialCapital, safeReturnPct } from "./bt99-guards";
import { formatKstIsoDate, formatKstYmd } from "../markets/shared/desk-format";
import { compareBacktestChartKeys } from "../backtest-time";

// Exercise the actual page helpers without mounting Next's router.
const source = fs.readFileSync(new URL("../../app/backtest/page.tsx", import.meta.url), "utf8");
const ast = ts.createSourceFile("page.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
const names = new Set(["dateInput", "fixed", "buildBacktestChartData", "buildSymbolCurveDataKey"]);
const code = ast.statements.filter(node => ts.isFunctionDeclaration(node) ? names.has(node.name?.text ?? "") : ts.isVariableStatement(node) && node.declarationList.declarations.some(declaration => names.has(declaration.name.getText(ast)))).map(node => node.getText(ast)).join("\n");
const helpers = new Function("formatKstYmd", "formatKstIsoDate", "benchmarkSeriesForResult", "safeReturnPct", "compareBacktestChartKeys", ts.transpile(`${code}\nreturn { dateInput, fixed, buildBacktestChartData };`, { target: ts.ScriptTarget.ES2022 }))(formatKstYmd, formatKstIsoDate, benchmarkSeriesForResult, safeReturnPct, compareBacktestChartKeys);

test("QA-B result returns use stored capital and US has no invented benchmark", () => {
  const result = { initial_capital: 100000, assumptions: { market: "us" }, equity_curve: { "2026-10-01": 100500 }, benchmark_curve: { "2026-10-01": 10 } };
  const [point] = helpers.buildBacktestChartData(result, result.initial_capital);
  assert.equal(point.returnPct, 0.5);
  assert.equal(point.benchmark, null);
});
test("QA-B KST date at UTC evening and nonfinite/null metrics", () => {
  assert.equal(helpers.dateInput(new Date("2026-10-24T18:30:00Z")), "2026-10-25");
  assert.equal(helpers.fixed(null, 2), "미제공");
  assert.equal(helpers.fixed(Infinity, 2), "미제공");
  assert.equal(helpers.fixed(1.25, 2), "1.25");
});

// A deleted/expired job must stop reconnecting. Temporary loss retains the
// original 12-hour recovery contract instead of discarding a running job.
test("QA-B restoring 404 clears the job, transport loss retains it", async () => {
  const start = source.indexOf("    async (jobId: string, options?: { restoring?: boolean }) => {");
  const end = source.indexOf("\n    },\n    [restoreResult],", start) + "\n    }".length;
  assert.ok(start > 0 && end > start);
  const js = ts.transpile(`return (${source.slice(start, end)});`, { target: ts.ScriptTarget.ES2022 });
  for (const status of [404, 503]) {
    let cleared = false;
    const noop = () => {};
    const resolve = new Function("userMessage", "ApiError", "getBacktestJobStatus", "setIsRunning", "setJobProgress", "setActiveJobId", "setJobStatusMessage", "setError", "clearActiveBacktestJob", "jobAbortRef", "jobSeqRef", js)(userMessage, ApiError,
      async () => { throw new ApiError(status, "synthetic failure"); }, noop, noop, noop, noop, noop, () => { cleared = true; }, { current: null }, { current: 0 });
    await resolve("bt-missing", { restoring: true });
    assert.equal(cleared, status === 404);
  }
});

test("QA-B domestic trade price keeps the full won amount", () => {
  const expression = source.match(/\{(resultDisplay.currency === "USD" \? formatCurrency\(trade.price\) : `[^`]+`)\}/)?.[1];
  assert.ok(expression, "actual trade table expression");
  const render = new Function("resultDisplay", "trade", "formatCurrency", `return (${expression});`);
  assert.equal(render({ currency: "KRW" }, { price: 100000000 }, () => { throw Error("must not compact a trade price"); }), "100,000,000원");
});

test("LIVE2 failed execution renders its error beside the desktop run button", async () => {
  let statusCopy: ts.Expression | undefined;
  let feedback: ts.JsxElement | undefined;
  const visit = (node: ts.Node) => {
    if (ts.isVariableDeclaration(node) && node.name.getText(ast) === "runStatusCopy") statusCopy = node.initializer;
    if (ts.isJsxElement(node) && node.openingElement.attributes.properties.some(attribute =>
      ts.isJsxAttribute(attribute) && attribute.name.getText(ast) === "data-testid" &&
      attribute.initializer?.getText(ast) === '"backtest-desktop-run-feedback"')) feedback = node;
    ts.forEachChild(node, visit);
  };
  visit(ast);
  assert.ok(statusCopy && feedback, "actual desktop feedback and shared status expression");
  const start = source.indexOf("    async (jobId: string, options?: { restoring?: boolean }) => {");
  const end = source.indexOf("\n    },\n    [restoreResult],", start) + "\n    }".length;
  const failedMessage = "선택한 기간의 데이터가 없습니다. 기간을 바꿔 주세요.";
  let error: string | null = null;
  let isRunning = false;
  const noop = () => {};
  const bindings = {
    userMessage, ApiError,
    getBacktestJobStatus: async () => ({ success: true, data: { state: "failed", error: failedMessage } }),
    setIsRunning: (value: boolean) => { isRunning = value; },
    setError: (value: string) => { error = value; },
    setJobProgress: noop, setActiveJobId: noop, setJobStatusMessage: noop, clearActiveBacktestJob: noop,
    getJobStatusMessage: () => "실패", jobAbortRef: { current: null }, jobSeqRef: { current: 0 },
  };
  await new Function(...Object.keys(bindings), ts.transpile(`return (${source.slice(start, end)});`))(...Object.values(bindings))("bt-fixture");
  const render = new Function("React", "isRunning", "result", "error", "cn", "resultActionLabel",
    ts.transpile(`const runStatusCopy = ${statusCopy.getText(ast)}; return (${feedback.getText(ast)});`,
      { target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.React }));
  const html = renderToStaticMarkup(render(React, isRunning, null, error, (...parts: unknown[]) => parts.filter(Boolean).join(" "), "오류 보기"));
  const statusText = html.match(/<p\b[^>]*\brole="status"[^>]*>([\s\S]*?)<\/p>/)?.[1].replace(/<[^>]*>/g, "");
  assert.equal(statusText, `⚠ 마지막 실행 오류: ${failedMessage}`, "status body shows the failed job error beside the run button");
});

test("B03 a failed YAML replacement clears the previous strategy and blocks execution", async () => {
  // Follow this file's existing approach: execute the real component callbacks
  // with in-memory state/API fixtures, without a Next server or external files.
  const dropSource = fs.readFileSync(new URL("../../components/file/FileDropZone.tsx", import.meta.url), "utf8");
  const dropAst = ts.createSourceFile("FileDropZone.tsx", dropSource, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const initializer = (tree: ts.SourceFile, name: string) => {
    let found: ts.Expression | undefined;
    const visit = (node: ts.Node) => {
      if (ts.isVariableDeclaration(node) && node.name.getText(tree) === name) found = node.initializer;
      ts.forEachChild(node, visit);
    };
    visit(tree);
    assert.ok(found, `actual ${name} declaration`);
    if (ts.isCallExpression(found) && found.expression.getText(tree) === "useCallback") return found.arguments[0].getText(tree);
    return found.getText(tree);
  };
  const compile = (expression: string, bindings: Record<string, unknown>) =>
    new Function(...Object.keys(bindings), ts.transpile(`return (${expression});`, { target: ts.ScriptTarget.ES2022 }))(...Object.values(bindings));
  let importedYaml: string | null = null;
  let selectedId: string | null = "saved-strategy";
  let runStarts = 0;
  let valid = true;
  const noop = () => {};
  const state = () => ({ selectedId, importedYaml, activeYaml: importedYaml, selectedStocks: ["005930"], broker: "kis_bankis", startDate: "2026-10-01", endDate: "2026-10-02", initialCapital: 100000, canSubmitBacktest, isValidInitialCapital });
  const bindings = {
    setImportedYaml: (value: string | null) => { importedYaml = value; },
    setSelectedId: (value: string | null) => { selectedId = value; },
    setHandoffName: noop,
    setParamOverrides: noop,
    setEditorExternalOpen: noop,
    setRunPopover: noop,
    switchWorkbenchTab: noop,
    applyStrategyTimeframe: noop,
    workbenchStore: { getState: () => ({ editorDirty: false }) },
  };
  const handleFile = compile(initializer(dropAst, "handleFile"), {
    onFileSelect: compile(initializer(ast, "handleImport"), bindings),
    onImportReset: compile(initializer(ast, "handleImportReset"), bindings),
    onValidationResult: noop,
    validationSequence: { current: 0 },
    setSelectedFile: noop, setIsValidating: noop, setError: noop, userMessage,
    validateFile: async () => ({ success: valid, data: { valid, errors: valid ? [] : ["잘못된 YAML"] } }),
  });
  await handleFile({ name: "valid.yaml", text: async () => "strategy: valid" });
  assert.equal(importedYaml, "strategy: valid");
  assert.equal(selectedId, null);
  assert.ok(compile(initializer(ast, "canRun"), state()));

  valid = false;
  await handleFile({ name: "invalid.yaml", text: async () => "strategy: [invalid" });
  assert.equal(importedYaml, null, "previous uploaded strategy is released");
  assert.equal(selectedId, null, "no saved strategy fallback remains");
  assert.ok(!compile(initializer(ast, "canRun"), state()), "run button is disabled");
  const handleRun = compile(initializer(ast, "handleRun"), {
    ...state(),
    setIsRunning: () => { runStarts++; },
    setError: noop,
  });
  await handleRun();
  assert.equal(runStarts, 0, "run handler also refuses the cleared input");
});

test("common benchmark selection preserves recorded KR curves and omits absent sources", () => {
  const curve = { "2026-10-01": 10 };
  const equity_curve = { "2026-10-01": 100500 };
  for (const assumptions of [undefined, { market: "kr" as const }]) {
    const result = { initial_capital: 100000, assumptions, equity_curve, benchmark_curve: curve };
    const selected = benchmarkSeriesForResult(result as unknown as import("@/types/backtest").BacktestResult);
    assert.equal(selected?.source, "index/krx/1d/kospi");
    assert.equal(selected?.label, "KOSPI");
    assert.equal(selected?.curve, curve);
    assert.equal(helpers.buildBacktestChartData(result, 100000)[0].benchmark, 100000 * (1 + 10 / 100));
  }
  assert.equal(benchmarkSeriesForResult({ benchmark_curve: {} } as import("@/types/backtest").BacktestResult), null);
  assert.equal(benchmarkSeriesForResult(null), null);
});

test("verified US benchmark reaches chart in USD; mismatched identities remain hidden", () => {
  const benchmark = { market: "us", id: "spx", label: "S&P 500", source: "candle-store/index/us/D/SPI@SPX.csv", currency: "USD", session: "regular" };
  const result = { initial_capital: 10000, assumptions: { market: "us" },
    equity_curve: { "2026-10-01": 10000 }, benchmark_curve: { "2026-10-01": 5 }, benchmark };
  const selected = benchmarkSeriesForResult(result as unknown as import("@/types/backtest").BacktestResult);
  assert.equal(selected?.label, "S&P 500");
  assert.equal(helpers.buildBacktestChartData(result, 10000)[0].benchmark, 10500);
  for (const patch of [{ market: "kr" }, { id: "kospi" }, { source: "unknown" }, { currency: "KRW" }, { session: "after" }]) {
    assert.equal(benchmarkSeriesForResult({ ...result, benchmark: { ...benchmark, ...patch } } as unknown as import("@/types/backtest").BacktestResult), null);
  }
});

test("N5 US DST fall-back keys sort by epoch and stay distinct in chart data", () => {
  const keys = ["2026-11-01T01:30:00-05:00", "2026-11-01T01:05:00-05:00", "2026-11-01T01:30:00-04:00", "2026-11-01T01:05:00-04:00"];
  const equity_curve = Object.fromEntries(keys.map((key, index) => [key, 100000 + index]));
  const result = { initial_capital: 100000, interval: "5m", assumptions: { market: "us" }, equity_curve };
  assert.deepEqual(helpers.buildBacktestChartData(result, 100000).map((point: { date: string }) => point.date),
    ["2026-11-01T01:05:00-04:00", "2026-11-01T01:30:00-04:00", "2026-11-01T01:05:00-05:00", "2026-11-01T01:30:00-05:00"]);
});

test("N4 drawdown recovery renders null as 미복구, zero as 0, positive as bars", () => {
  let value: ts.Expression | undefined;
  const visit = (node: ts.Node) => {
    if (ts.isObjectLiteralExpression(node) && node.properties.some(property => ts.isPropertyAssignment(property) &&
      property.name.getText(ast) === "label" && property.initializer.getText(ast) === '"낙폭 회복"')) {
      value = node.properties.flatMap(property => ts.isPropertyAssignment(property) && property.name.getText(ast) === "value" ? [property.initializer] : [])[0];
    }
    ts.forEachChild(node, visit);
  };
  visit(ast);
  assert.ok(value, "actual drawdown recovery metric");
  const render = new Function("result", "fixed", "isDailyBacktestInterval", `return ${ts.transpile(`(${value.getText(ast)})`, { target: ts.ScriptTarget.ES2022 })}`);
  const fixed = (n: number, digits: number) => n.toFixed(digits);
  const daily = (interval?: string) => !interval || interval === "1d";
  const show = (drawdown_recovery: number | null, interval: string) => render({ interval, metrics: { other: { drawdown_recovery } } }, fixed, daily);
  assert.equal(show(null, "1d"), "미복구");
  assert.equal(show(0, "1d"), "0일");
  assert.equal(show(0, "5m"), "0봉");
  assert.equal(show(3, "1d"), "3일");
  assert.equal(show(3, "5m"), "3봉");
});

test("minute results show '-' with the 분봉 벤치마크 없음 reason, not a daily-index stand-in", () => {
  assert.match(source, /intradayNoBenchmark \? "분봉 벤치마크 없음"/);
  const metric = source.match(/const benchmarkMetric = [\s\S]*?: "-";/)?.[0];
  assert.ok(metric, "actual benchmarkMetric helper");
  const render = new Function("hasBenchmark", "fixed", `${ts.transpile(metric)}; return benchmarkMetric;`);
  const fixed = (value: number, digits: number) => value.toFixed(digits);
  assert.equal(render(false, fixed)(0.5, 4), "-");
  assert.equal(render(true, fixed)(null, 4), "-");
  assert.equal(render(true, fixed)(undefined, 4), "-");
  assert.equal(render(true, fixed)(0.5, 4), "0.5000");
});

test("KOSDAQ benchmark identity selects the KOSDAQ curve; mismatches stay hidden", () => {
  const benchmark = { market: "kr", id: "kosdaq", label: "KOSDAQ", source: "candle-store/index/krx/D/301.csv", currency: "KRW", session: "J" };
  const result = { initial_capital: 100000, assumptions: { market: "kr" }, equity_curve: { "2026-10-01": 100000 }, benchmark_curve: { "2026-10-01": 3 }, benchmark };
  assert.equal(benchmarkSeriesForResult(result as unknown as import("@/types/backtest").BacktestResult)?.label, "KOSDAQ");
  assert.equal(benchmarkSeriesForResult({ ...result, benchmark: { ...benchmark, source: "candle-store/index/krx/D/001.csv" } } as unknown as import("@/types/backtest").BacktestResult), null);
});

test("split/merge price-jump data_warnings are listed on the result screen and mark it low-confidence", () => {
  const warnings = ["005930 2026-10-01: 직전 캔들 대비 종가가 0.20배로 변했습니다. 이 구간을 포함한 수익률은 신뢰할 수 없습니다.", "000660 2026-10-02: 직전 캔들 대비 종가가 5.00배로 변했습니다."];
  let confidence: ts.Expression | undefined;
  let list: ts.JsxElement | undefined;
  const visit = (node: ts.Node) => {
    if (ts.isVariableDeclaration(node) && node.name.getText(ast) === "isLowConfidence") confidence = node.initializer;
    if (ts.isJsxElement(node) && node.openingElement.attributes.properties.some(attribute =>
      ts.isJsxAttribute(attribute) && attribute.name.getText(ast) === "className" &&
      attribute.initializer?.getText(ast) === '"ds-backtest-list ds-data-md"') &&
      node.getText(ast).includes("data_warnings.map")) list = node;
    ts.forEachChild(node, visit);
  };
  visit(ast);
  assert.ok(confidence && list, "actual low-confidence flag and warning list");
  const result = { data_warnings: warnings, membership_evidence: [] };
  assert.equal(new Function("result", `return ${ts.transpile(`(${confidence.getText(ast)})`, { target: ts.ScriptTarget.ES2022 })}`)(result), true);
  assert.equal(new Function("result", `return ${ts.transpile(`(${confidence.getText(ast)})`, { target: ts.ScriptTarget.ES2022 })}`)({ data_warnings: [], membership_evidence: [] }), false);
  const html = renderToStaticMarkup(new Function("React", "result", ts.transpile(`const out = (${list.getText(ast)}); return out;`, { target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.React }))(React, result));
  for (const warning of warnings) assert.ok(html.includes(warning.replace(/&/g, "&amp;")), `rendered: ${warning}`);
  assert.ok(html.includes("직전 캔들 대비 종가가 0.20배로 변했습니다"));
});
