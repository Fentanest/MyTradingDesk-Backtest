import assert from "node:assert/strict";
import { test } from "node:test";
import { createAutoChecker } from "./auto-check";
import { createStrategyValidationSession } from "../api/files";
import { wtsCompatibilityView } from "./wts-compat";
import type { StrategyCheckResult } from "../../types/file";

function harness() {
  const timers: { fire: () => void; ms: number; live: boolean }[] = [];
  const runs: { yaml: string; signal: AbortSignal; finish: (r: StrategyCheckResult | null) => void }[] = [];
  const results: string[] = [];
  let settled = 0;
  const checker = createAutoChecker({
    run: (yaml, signal) => new Promise(resolve => { runs.push({ yaml, signal, finish: resolve }); }),
    onResult: yaml => { results.push(yaml); },
    onSettled: () => { settled += 1; },
    setTimer: (fire, ms) => { const t = { fire, ms, live: true }; timers.push(t); return t; },
    clearTimer: handle => { (handle as { live: boolean }).live = false; },
  });
  return { checker, timers, runs, results, settledCount: () => settled };
}
const result = (status: "compatible" | "incompatible" = "compatible"): StrategyCheckResult => ({
  source_hash: "s", context_hash: "c", document: { valid: true }, execution: null,
  wts_compatibility: { status, signal_timeframe: "1d", blockers: status === "incompatible" ? [{ code: "MINUTE_REPRODUCIBILITY", path: "strategy", message: "x" }] : [], warnings: [] },
});
const tick = () => new Promise(resolve => setImmediate(resolve));

test("input waits 500ms and only the last input in a burst is checked", () => {
  const h = harness();
  h.checker.schedule("a"); h.checker.schedule("ab"); h.checker.schedule("abc");
  assert.deepEqual(h.timers.map(t => [t.ms, t.live]), [[500, false], [500, false], [500, true]]);
  assert.equal(h.runs.length, 0);
  h.timers[2].fire();
  assert.deepEqual(h.runs.map(r => r.yaml), ["abc"]);
});

test("a newer input aborts the in-flight request and drops its late response", async () => {
  const h = harness();
  h.checker.schedule("old"); h.timers[0].fire();
  h.checker.schedule("new");
  assert.equal(h.runs[0].signal.aborted, true);
  h.runs[0].finish(result());
  await tick();
  assert.deepEqual(h.results, []);
  assert.equal(h.settledCount(), 0, "a superseded check must not clear the pending state");
  h.timers[1].fire(); h.runs[1].finish(result("incompatible"));
  await tick();
  assert.deepEqual(h.results, ["new"]);
});

test("cancel aborts and an unusable latest result settles the pending state", async () => {
  const h = harness();
  h.checker.schedule("x"); h.timers[0].fire();
  h.runs[0].finish(null); await tick();
  assert.equal(h.settledCount(), 1);
  h.checker.schedule("y"); h.timers[1].fire();
  h.checker.cancel();
  assert.equal(h.runs[1].signal.aborted, true);
});

test("the abort signal reaches the request and an aborted request is not reported as unavailable", async () => {
  let seen: AbortSignal | undefined;
  const session = createStrategyValidationSession(async (_y, _m, _t, _c, signal) => { seen = signal; throw new Error("aborted"); });
  const controller = new AbortController(); controller.abort();
  assert.equal(await session.check("y", "document", "rust", {}, controller.signal), null);
  assert.equal(seen, controller.signal);
});

test("WTS compatibility view: compatible, warning, incompatible and unreachable are distinct", () => {
  assert.equal(wtsCompatibilityView(result(), false).tone, "compatible");
  const warn = result(); warn.wts_compatibility = { status: "warning", signal_timeframe: "1d", blockers: [], warnings: [{ code: "WTS_SIGNAL_TIMEFRAME_UNSPECIFIED", path: "watch_bot.signal_timeframe", message: "m" }] };
  const warnView = wtsCompatibilityView(warn, false);
  assert.equal(warnView.tone, "warning"); assert.equal(warnView.warnings.length, 1);
  const blocked = wtsCompatibilityView(result("incompatible"), false);
  assert.equal(blocked.tone, "incompatible"); assert.equal(blocked.blockers[0].code, "MINUTE_REPRODUCIBILITY");
  const offline = wtsCompatibilityView({ source_hash: "s", context_hash: "c", document: null, execution: { target: "rust", status: "unavailable" } }, false);
  assert.equal(offline.tone, "unavailable");
  const missing = result(); delete missing.wts_compatibility;
  assert.equal(wtsCompatibilityView(missing, false).tone, "unavailable", "a server without the verdict is never shown as compatible");
  const invalid = result(); invalid.document = { valid: false };
  assert.equal(wtsCompatibilityView(invalid, false).tone, "unknown");
  assert.equal(wtsCompatibilityView(null, true).badge, "확인 중");
});
