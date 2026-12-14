import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import ts from "typescript";
import { isValidInitialCapital } from "./bt99-guards";
import { resolveBacktestSession, resolveBacktestVenue } from "./backtest-run-check";
import { buildParameterGrid, buildWalkForward, countCandidates, MAX_GRID_CANDIDATES } from "./backtest-optimization";
import { strategyCheckErrorSummary } from "../../components/backtest/StrategyCheckDetails";
import { fillModelForRequest } from "./backtest-fill-model";

// Execute the real callback with the existing page-helper test approach.
const source = fs.readFileSync(new URL("../../app/backtest/page.tsx", import.meta.url), "utf8");
const tree = ts.createSourceFile("page.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
let callback = "";
function visit(node: ts.Node) {
  if (ts.isVariableDeclaration(node) && node.name.getText(tree) === "handleRun" && node.initializer && ts.isCallExpression(node.initializer)) callback = node.initializer.arguments[0].getText(tree);
  ts.forEachChild(node, visit);
}
visit(tree);
assert.ok(callback);
const compiled = ts.transpile(`return (${callback});`, { target: ts.ScriptTarget.ES2022 });

for (const scenario of ["network", "unavailable", "invalid-document", "hash-change", "unsupported", "unsupported-coded", "supported"] as const) {
  test(`run check ${scenario}: preflight errors stay visible and only supported results submit`, async () => {
    const submissions: unknown[][] = [];
    const errors: unknown[] = [];
    const noop = () => {};
    const latestCheckKey = { current: "settings" };
    const bindings = {
      isValidInitialCapital, jobAbortRef: { current: null }, jobSeqRef: { current: 0 },
      selectedId: null, importedYaml: "fixture yaml", selectedStocks: ["005930"],
      broker: "kiwoom", startDate: "2026-01-01", endDate: "2026-01-02", market: "kr", venue: "krx",
      interval: "1d", initialCapital: 100000, commissionRate: "0.1", taxRate: "0.1", slippage: "0",
      parameterGridText: "", optimizationObjective: "sharpe", walkForwardDraft: { mode: "off", folds: 3, oosRatioPct: 20 },
      buildParameterGrid, buildWalkForward, countCandidates, MAX_GRID_CANDIDATES, checkKey: "{}", settingsKey: "settings", activeYaml: "fixture yaml",
      latestCheckKey, sourceHash: async (v: string): Promise<string> => {
        if (scenario === "hash-change") latestCheckKey.current = "changed";
        return v === "{}" ? "context" : "source";
      },
      costRateInput: () => 0.1, paramOverrides: {}, oosFractionPct: 20, bootstrapSamples: 10,
      validationSeed: 1, volumeParticipationPct: 10, membershipMode: "warn", fillModel: "candle_close", fillModelForRequest, portfolioAllocation: "equal",
      rebalanceEveryBars: 1, usSession: "regular", benchmarkOption: {},
      resolveBacktestVenue, resolveBacktestSession, strategyCheckErrorSummary,
      setIsRunning: noop, setJobProgress: noop, setActiveJobId: noop, setJobStatusMessage: noop, setError: (e: unknown) => errors.push(e),
      setResult: noop, setComparison: noop, setComparisonError: noop, setSupport: noop, clearActiveBacktestJob: noop,
      checkBacktest: async () => {
        if (scenario === "network") throw new Error("사전 확인 서버에 연결하지 못했습니다.");
        return { context_hash: "context", source_hash: "source",
          document: scenario === "invalid-document" ? { valid: false, first_error: { code: "INPUT", path: "period", message: "기간은 1 이상이어야 합니다." } } : { valid: true },
          execution: { status: scenario === "supported" ? "supported" : scenario === "unsupported" || scenario === "unsupported-coded" ? "unsupported" : "unavailable", first_error: scenario === "unsupported-coded"
            ? { code: "HISTORICAL_EVENT_UNSUPPORTED", path: "strategy.graph.entrypoints", message: "HISTORICAL_EVENT_UNSUPPORTED: trigger quote_tick cannot be replayed" }
            : { message: "실행 조건 검사 실패 사유" } } };
      },
      runCustomBacktest: async (...args: unknown[]) => { submissions.push(args); return { success: false, error: "실행 서버의 실제 오류" }; },
      userMessage: (e: { error?: string; message?: string }, fallback: string) => e.error ?? e.message ?? fallback,
    };
    const run = new Function(...Object.keys(bindings), compiled)(...Object.values(bindings));
    await run();
    // D3 retires the old advisory bypass: only an affirmative, unchanged
    // preflight may submit. Network/unavailable are failures, not permission.
    assert.equal(submissions.length, scenario === "supported" ? 1 : 0);
    const expected = {
      network: "사전 확인 서버에 연결하지 못했습니다.", unavailable: "실행 조건 검사 실패 사유",
      "invalid-document": "기간은 1 이상이어야 합니다.", "hash-change": "실행 설정이 바뀌었습니다. 다시 확인해 주세요.",
      unsupported: "실행 조건 검사 실패 사유", "unsupported-coded": strategyCheckErrorSummary({ code: "HISTORICAL_EVENT_UNSUPPORTED", path: "strategy.graph.entrypoints", message: "" }, false), supported: "실행 서버의 실제 오류",
    };
    assert.equal(errors.at(-1), expected[scenario]);
    if (scenario === "unsupported-coded") assert.match(String(errors.at(-1)), /과거/);
    if (submissions.length) {
      assert.deepEqual(submissions[0].slice(0, 4), ["fixture yaml", ["005930"], "2026-01-01", "2026-01-02"]);
      assert.ok(submissions[0].includes("krx") && submissions[0].includes("J"), "real venue/session resolvers reach the submission");
    }
  });
}
