import assert from "node:assert/strict";
import test from "node:test";

import { abortError, abortableSleep, onAbort } from "./abort-signal";

test("abortError preserves AbortError name and message", () => {
  const error = abortError("custom");
  assert.equal(error.name, "AbortError");
  assert.equal(error.message, "custom");
  assert.equal(abortError().message, "요청이 취소되었습니다");
});

test("onAbort fires once, immediately for aborted signals, and detaches", () => {
  const controller = new AbortController();
  let calls = 0;
  const detach = onAbort(controller.signal, () => { calls += 1; });
  controller.abort();
  controller.abort();
  assert.equal(calls, 1);
  detach();

  const already = new AbortController();
  already.abort();
  let immediate = 0;
  onAbort(already.signal, () => { immediate += 1; });
  assert.equal(immediate, 1);
});

test("abortableSleep resolves after the delay without aborting", async () => {
  const controller = new AbortController();
  await abortableSleep(1, controller.signal);
  controller.abort();
});

test("abortableSleep rejects on abort and cancels the pending timer", async () => {
  const controller = new AbortController();
  const started = Date.now();
  const pending = abortableSleep(60_000, controller.signal, "stop");
  controller.abort();
  await assert.rejects(pending, (error: Error) => error.name === "AbortError" && error.message === "stop");
  assert.ok(Date.now() - started < 1_000);
});

test("abortableSleep rejects immediately for an already-aborted signal", async () => {
  const controller = new AbortController();
  controller.abort();
  await assert.rejects(abortableSleep(60_000, controller.signal), { name: "AbortError" });
});
