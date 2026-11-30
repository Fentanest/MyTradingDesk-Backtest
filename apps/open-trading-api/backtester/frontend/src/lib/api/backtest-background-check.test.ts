import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import ts from "typescript";

const text = readFileSync(new URL("../../app/backtest/page.tsx", import.meta.url), "utf8");
const tree = ts.createSourceFile("page.tsx", text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
let callback = "";
function visit(node: ts.Node) {
  if (ts.isCallExpression(node) && node.expression.getText(tree) === "useEffect" &&
      node.arguments[0]?.getText(tree).includes("++checkSequence.current")) {
    callback = node.arguments[0].getText(tree);
  }
  ts.forEachChild(node, visit);
}
visit(tree);
assert.ok(callback);
const compiled = ts.transpile(`return (${callback});`, { target: ts.ScriptTarget.ES2022 });
const support = { source_hash: "hash:yaml", context_hash: "hash:{}", document: { valid: true } };

test("background check preserves the current error and ignores superseded success and failure", async () => {
  const latestCheckKey = { current: "same" };
  const checkSequence = { current: 0 };
  const published: (typeof support | null)[] = [];
  const start = (checkBacktest: (request: unknown, signal: AbortSignal) => Promise<typeof support>) => {
    let fire!: () => Promise<void>;
    const bindings = {
      checkSequence, latestCheckKey, settingsKey: latestCheckKey.current, checkKey: "{}", activeYaml: "yaml",
      selectedStocks: ["005930"], startDate: "2025-07-01", endDate: "2025-08-01",
      setSupport: (value: typeof support | null) => published.push(value),
      sourceHash: async (s: string) => `hash:${s}`, checkBacktest,
      setTimeout: (callback: () => Promise<void>) => { fire = callback; return 1; },
      clearTimeout: () => {}, ApiError: class ApiError extends Error {}, userMessage: () => "",
    };
    const effect = new Function(...Object.keys(bindings), compiled)(...Object.values(bindings));
    const cleanup = effect();
    return { cleanup, pending: fire() };
  };

  let lateSuccess!: (value: typeof support) => void;
  let lateFailure!: (error: Error) => void;
  let cancelled!: AbortSignal;
  const obsolete = start((_request, signal) => new Promise(resolve => {
    lateSuccess = resolve;
    cancelled = signal;
  }));
  obsolete.cleanup();
  assert.equal(cancelled.aborted, true);
  const older = start(() => new Promise((_resolve, reject) => { lateFailure = reject; }));
  const current = start(async () => { throw new Error("Failed to fetch"); });
  await current.pending;
  const expected = published.at(-1);
  assert.equal((expected as unknown as { execution: { first_error: { message: string } } })
    .execution.first_error.message, "Failed to fetch");

  lateSuccess(support);
  lateFailure(new Error("Old HTTP error"));
  await Promise.all([obsolete.pending, older.pending]);
  assert.equal(published.at(-1), expected);
  assert.equal(published.filter(value => value !== null).length, 1);
});

test("check API forwards cancellation and identifies a malformed response", async (t) => {
  const { checkBacktest } = await import("./backtest");
  const controller = new AbortController();
  const request = {
    symbols: ["005930"], start_date: "2025-07-01", end_date: "2025-08-01",
    interval: "1d", initial_capital: 100000, yaml_content: "yaml",
  };
  t.mock.method(globalThis, "fetch", async (_url: string, options: RequestInit) => {
    assert.equal(options.signal, controller.signal);
    return new Response(JSON.stringify({ data: {
      source_hash: "source", context_hash: "context", document: { valid: true },
      execution: { target: "rust", status: "unavailable", first_error: { message: "missing path and code" } },
    } }), { status: 200, headers: { "Content-Type": "application/json" } });
  });
  await assert.rejects(checkBacktest(request, controller.signal), /응답 형식이 올바르지 않습니다/);
});
