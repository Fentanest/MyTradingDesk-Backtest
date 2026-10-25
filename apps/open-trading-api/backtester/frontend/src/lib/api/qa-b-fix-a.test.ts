import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import ts from "typescript";
import { ApiError } from "./client";
import { userMessage } from "./user-message";
import { formatKstYmd } from "../markets/shared/desk-format";

// Exercise the actual page helpers without mounting Next's router.
const source = fs.readFileSync(new URL("../../app/backtest/page.tsx", import.meta.url), "utf8");
const ast = ts.createSourceFile("page.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
const names = new Set(["dateInput", "fixed", "buildBacktestChartData", "compareBacktestChartKeys", "parseBacktestDateKey", "buildSymbolCurveDataKey"]);
const code = ast.statements.filter(node => ts.isFunctionDeclaration(node) ? names.has(node.name?.text ?? "") : ts.isVariableStatement(node) && node.declarationList.declarations.some(declaration => names.has(declaration.name.getText(ast)))).map(node => node.getText(ast)).join("\n");
const helpers = new Function("formatKstYmd", ts.transpile(`${code}\nreturn { dateInput, fixed, buildBacktestChartData };`, { target: ts.ScriptTarget.ES2022 }))(formatKstYmd);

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
  const end = source.indexOf("\n    },\n    [],", start) + "\n    }".length;
  assert.ok(start > 0 && end > start);
  const js = ts.transpile(`return (${source.slice(start, end)});`, { target: ts.ScriptTarget.ES2022 });
  for (const status of [404, 503]) {
    let cleared = false;
    const noop = () => {};
    const resolve = new Function("userMessage", "ApiError", "getBacktestJobStatus", "setIsRunning", "setJobProgress", "setJobStatusMessage", "setError", "clearActiveBacktestJob", js)(userMessage, ApiError,
      async () => { throw new ApiError(status, "synthetic failure"); }, noop, noop, noop, noop, () => { cleared = true; });
    await resolve("bt-missing", { restoring: true });
    assert.equal(cleared, status === 404);
  }
});

test("QA-B domestic trade price keeps the full won amount", () => {
  const expression = source.match(/\{(resultIsUs \? formatCurrency\(trade.price\) : `[^`]+`)\}/)?.[1];
  assert.ok(expression, "actual trade table expression");
  const render = new Function("resultIsUs", "trade", "formatCurrency", `return (${expression});`);
  assert.equal(render(false, { price: 100000000 }, () => { throw Error("must not compact a trade price"); }), "100,000,000원");
});
