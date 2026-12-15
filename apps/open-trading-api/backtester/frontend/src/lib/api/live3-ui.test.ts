import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import ts from "typescript";
import { ApiError } from "./client";
import { userMessage } from "./user-message";
import { isValidInitialCapital } from "./bt99-guards";
import { resolveBacktestSession, resolveBacktestVenue } from "./backtest-run-check";
import { buildParameterGrid, buildWalkForward, countCandidates, MAX_GRID_CANDIDATES } from "./backtest-optimization";
import { strategyCheckErrorSummary } from "../../components/backtest/StrategyCheckDetails";
import { fillModelForRequest } from "./backtest-fill-model";

// Run the real page code (same extraction approach as qa-b-fix-a.test.ts).
const source = fs.readFileSync(new URL("../../app/backtest/page.tsx", import.meta.url), "utf8");
const ast = ts.createSourceFile("page.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);

test("LIVE3 N02 daily boundary label follows the engine's UTC-date-label meaning", () => {
  const statement = ast.statements.find(node => ts.isVariableStatement(node) &&
    node.declarationList.declarations.some(declaration => declaration.name.getText(ast) === "boundaryTimezoneLabel"));
  assert.ok(statement, "actual boundaryTimezoneLabel declaration");
  const label = new Function(ts.transpile(`${statement.getText(ast)}\nreturn boundaryTimezoneLabel;`, { target: ts.ScriptTarget.ES2022 }))();
  assert.equal(label("UTC-date-label"), "캔들 날짜 기준");
  assert.equal(label("America/New_York"), "미국 동부시간");
  assert.equal(label("Asia/Seoul"), "한국시간");
  assert.equal(label("Etc/Unknown"), "시간대 미확인");
});

// N03: a completed job stays reopenable after leaving the page; jobs whose
// result cannot be shown are still forgotten.
test("LIVE3 N03 completed result keeps the stored job, a failed job clears it", async () => {
  const start = source.indexOf("    async (jobId: string, options?: { restoring?: boolean }) => {");
  const end = source.indexOf("\n    },\n    [restoreResult],", start) + "\n    }".length;
  assert.ok(start > 0 && end > start);
  const js = ts.transpile(`return (${source.slice(start, end)});`, { target: ts.ScriptTarget.ES2022 });
  const result = { run_id: "bt-fixture" };
  const cases = [
    { name: "restored completed", restoring: true, state: "completed", cleared: false },
    { name: "fresh run finishing while polled", restoring: false, state: "running", cleared: false },
    { name: "failed", restoring: true, state: "failed", cleared: true },
  ];
  for (const item of cases) {
    let cleared = false;
    let shown: unknown = null;
    const noop = () => {};
    const bindings = {
      userMessage, ApiError,
      jobAbortRef: { current: null }, jobSeqRef: { current: 0 },
      getBacktestJobStatus: async () => ({ success: true, data: { state: item.state, progress: 50, error: "실패" } }),
      getBacktestJobResult: async () => ({ success: true, data: result }),
      waitForBacktestJobResult: async () => ({ success: true, data: result }),
      getJobStatusMessage: () => "상태",
      setIsRunning: noop, setJobProgress: noop, setActiveJobId: noop, setJobStatusMessage: noop, setError: noop,
      restoreResult: (value: unknown) => { shown = value; },
      clearActiveBacktestJob: () => { cleared = true; },
    };
    const resolve = new Function(...Object.keys(bindings), js)(...Object.values(bindings));
    await resolve("bt-fixture", { restoring: item.restoring });
    assert.equal(cleared, item.cleared, item.name);
    assert.equal(shown, item.cleared ? null : result, item.name);
  }
});

// F1 R1: once a new run is submitted, a reload while its request is still
// pending must not reopen the previous completed result.
test("LIVE3 F1 a pending new submission no longer points at the previous completed job", async () => {
  let handleRun: ts.Expression | undefined;
  const visit = (node: ts.Node) => {
    if (ts.isVariableDeclaration(node) && node.name.getText(ast) === "handleRun") handleRun = node.initializer;
    ts.forEachChild(node, visit);
  };
  visit(ast);
  assert.ok(handleRun && ts.isCallExpression(handleRun), "actual handleRun declaration");
  const storage = new Map<string, string>();
  const window = { location: { href: "http://localhost/backtest/backtest" }, history: { replaceState: (_state: unknown, _unused: string, url: URL) => { window.location.href = String(url); } }, sessionStorage: { getItem: (key: string) => storage.get(key) ?? null, setItem: (key: string, value: string) => { storage.set(key, value); }, removeItem: (key: string) => { storage.delete(key); } } };
  const helperStart = source.indexOf("const ACTIVE_BACKTEST_JOB_STORAGE_KEY");
  const helperEnd = source.indexOf("\n}", source.indexOf("function clearActiveBacktestJob")) + 2;
  const store = new Function("window", ts.transpile(`${source.slice(helperStart, helperEnd)}\nreturn { readActiveBacktestJob, writeActiveBacktestJob, clearActiveBacktestJob };`, { target: ts.ScriptTarget.ES2022 }))(window);
  store.writeActiveBacktestJob("bt-old-completed");
  let release: (value: unknown) => void = () => {};
  let submitted: () => void = () => {};
  const submissionStarted = new Promise<void>(resolve => { submitted = resolve; });
  const resolved: string[] = [];
  const noop = () => {};
  const bindings: Record<string, unknown> = {
    ...store, userMessage, resolveBacktestVenue, resolveBacktestSession, strategyCheckErrorSummary,
    selectedId: "sma", importedYaml: null, selectedStocks: ["AAPL"], startDate: "2026-09-01", endDate: "2026-09-03",
    broker: "kis_bankis", commissionRate: "", taxRate: "", slippage: "", market: "us", usSession: "regular", benchmarkOption: {}, venue: "krx",
    interval: "1d", initialCapital: 100000, oosFractionPct: 30, bootstrapSamples: 1000, validationSeed: 42,
    volumeParticipationPct: 10, membershipMode: "warn", fillModel: "candle_close", fillModelForRequest, parameterGridText: "", optimizationObjective: "sharpe",
    walkForwardDraft: { mode: "off", folds: 3, oosRatioPct: 20 }, buildParameterGrid, buildWalkForward, countCandidates, MAX_GRID_CANDIDATES, portfolioAllocation: "equal_static",
    rebalanceEveryBars: 20, paramOverrides: {}, costRateInput: () => undefined,
    savedYaml: "strategy: fixture", activeYaml: "strategy: fixture",
    checkKey: "{}", settingsKey: "fixture-settings", latestCheckKey: { current: "fixture-settings" },
    sourceHash: async (value: string) => `hash:${value}`,
    checkBacktest: async () => ({ context_hash: "hash:{}", source_hash: "hash:strategy: fixture", document: { valid: true }, execution: { status: "supported" } }),
    setSupport: noop,
    runBacktest: () => new Promise(resolve => { release = resolve; submitted(); }),
    runCustomBacktest: () => { throw new Error("not used"); },
    isValidInitialCapital, jobAbortRef: { current: null }, jobSeqRef: { current: 0 },
    resolveBacktestJob: async (jobId: string) => { resolved.push(jobId); },
    setIsRunning: noop, setJobProgress: noop, setActiveJobId: noop, setJobStatusMessage: noop, setError: noop, setResult: noop,
    setComparison: noop, setComparisonError: noop,
  };
  const run = new Function(...Object.keys(bindings), ts.transpile(`return (${handleRun.arguments[0].getText(ast)});`, { target: ts.ScriptTarget.ES2022 }))(...Object.values(bindings));
  const inFlight = run();
  await submissionStarted;
  // A reload now mounts the page against the same tab session store.
  assert.equal(store.readActiveBacktestJob(), null, "the previous completed job is not reopened while the new request is pending");
  release({ success: true, job_id: "bt-new" });
  await inFlight;
  assert.equal(store.readActiveBacktestJob()?.jobId, "bt-new", "the new job keeps the existing reconnect key");
  assert.deepEqual(resolved, ["bt-new"]);
});
