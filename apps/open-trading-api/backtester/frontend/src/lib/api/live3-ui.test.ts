import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import ts from "typescript";
import { ApiError } from "./client";
import { userMessage } from "./user-message";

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
  const end = source.indexOf("\n    },\n    [],", start) + "\n    }".length;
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
      getBacktestJobStatus: async () => ({ success: true, data: { state: item.state, progress: 50, error: "실패" } }),
      getBacktestJobResult: async () => ({ success: true, data: result }),
      waitForBacktestJobResult: async () => ({ success: true, data: result }),
      getJobStatusMessage: () => "상태",
      setIsRunning: noop, setJobProgress: noop, setJobStatusMessage: noop, setError: noop,
      setResult: (value: unknown) => { shown = value; },
      clearActiveBacktestJob: () => { cleared = true; },
    };
    const resolve = new Function(...Object.keys(bindings), js)(...Object.values(bindings));
    await resolve("bt-fixture", { restoring: item.restoring });
    assert.equal(cleared, item.cleared, item.name);
    assert.equal(shown, item.cleared ? null : result, item.name);
  }
});
