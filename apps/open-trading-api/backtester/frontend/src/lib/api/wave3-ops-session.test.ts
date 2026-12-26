import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import { ApiError } from "./client";
import {
  ensureOpsSession,
  opsAuthHeaders,
  registerOpsPasswordPrompt,
  requestOpsPasswordUnlock,
  resetOpsSessionForTests,
  submitOpsPassword,
  withOpsSession,
} from "./ops-session";
import { issueOperatorChallenge } from "./system-status";
import { changeTargets } from "./collection-targets";
import { getCollectors } from "./candle-reimport";
import { changeBadRows } from "./provider-bad-rows";
import { collectSymbolMaster } from "./symbols";

const future = () => new Date(Date.now() + 3_600_000).toISOString();
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
type FetchCall = { url: URL; init?: RequestInit };

function mockFetch(handler: (call: FetchCall) => Response | Promise<Response>) {
  const original = globalThis.fetch;
  const calls: FetchCall[] = [];
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const call = { url: new URL(String(input), "http://127.0.0.1:3097"), init };
    calls.push(call);
    return handler(call);
  }) as typeof fetch;
  return { calls, restore: () => { globalThis.fetch = original; } };
}

test("ensureOpsSession auto-issues a local_auto cookie via single POST and deduplicates concurrent GETs", async (t) => {
  resetOpsSessionForTests();
  let getCount = 0;
  let postCount = 0;
  const mock = mockFetch(call => {
    if (call.url.pathname === "/api/system/ops-session" && (call.init?.method ?? "GET") === "GET") {
      getCount += 1;
      return json({ authenticated: false, mode: "local_auto" });
    }
    if (call.url.pathname === "/api/system/ops-session" && call.init?.method === "POST") {
      postCount += 1;
      return json({ authenticated: true, mode: "local_auto", expires_at: future() });
    }
    throw new Error(`unexpected request ${call.url.pathname}`);
  });
  t.after(() => { mock.restore(); resetOpsSessionForTests(); });

  const states = await Promise.all([ensureOpsSession(), ensureOpsSession(), ensureOpsSession()]);
  assert.ok(states.every(state => state.authenticated && state.mode === "local_auto"));
  assert.equal(getCount, 1);
  assert.equal(postCount, 1);
  assert.equal(mock.calls.length, 2);
  const post = mock.calls[1];
  assert.equal(post.init?.method, "POST");
  assert.equal(post.init?.credentials, "same-origin");
  assert.equal(new Headers(post.init?.headers).get("X-MTD-CSRF"), "1");
  assert.equal(post.init?.body, undefined);

  await ensureOpsSession();
  assert.equal(mock.calls.length, 2, "valid cached session is reused");
});

test("withOpsSession refreshes once on 401 and retries exactly once", async (t) => {
  resetOpsSessionForTests();
  let sessionGets = 0;
  const mock = mockFetch(call => {
    if (call.url.pathname === "/api/system/ops-session") {
      sessionGets += 1;
      return json({ authenticated: true, mode: "local_auto", expires_at: future() });
    }
    throw new Error(`unexpected request ${call.url.pathname}`);
  });
  t.after(() => { mock.restore(); resetOpsSessionForTests(); });

  let runs = 0;
  const value = await withOpsSession(async () => {
    runs += 1;
    if (runs === 1) throw new ApiError(401, "expired");
    return "ok";
  });
  assert.equal(value, "ok");
  assert.equal(runs, 2);
  assert.equal(sessionGets, 2);

  resetOpsSessionForTests();
  sessionGets = 0;
  runs = 0;
  await assert.rejects(
    withOpsSession(async () => {
      runs += 1;
      throw new ApiError(401, "still unauthorized");
    }),
    (error: unknown) => error instanceof ApiError && error.statusCode === 401,
  );
  assert.equal(runs, 2, "no infinite retry loop after the single refresh");
  assert.equal(sessionGets, 2);
});

test("password_required never auto-POSTs and unlocks through the registered password prompt", async (t) => {
  resetOpsSessionForTests();
  const postBodies: string[] = [];
  const mock = mockFetch(call => {
    if (call.url.pathname === "/api/system/ops-session" && (call.init?.method ?? "GET") === "GET") {
      return json({ authenticated: false, mode: "password_required" });
    }
    if (call.url.pathname === "/api/system/ops-session" && call.init?.method === "POST") {
      postBodies.push(String(call.init?.body ?? ""));
      return json({ authenticated: true, mode: "password_required", expires_at: future() });
    }
    throw new Error(`unexpected request ${call.url.pathname}`);
  });
  t.after(() => { mock.restore(); resetOpsSessionForTests(); });

  assert.deepEqual(await ensureOpsSession(), { authenticated: false, mode: "password_required" });
  assert.equal(mock.calls.length, 1, "password_required must not auto-issue a session");
  assert.equal(await requestOpsPasswordUnlock(), false, "no registered prompt returns false");

  let promptCalls = 0;
  const unregister = registerOpsPasswordPrompt(async () => {
    promptCalls += 1;
    await submitOpsPassword("synthetic-password");
    return true;
  });
  t.after(() => unregister());

  const value = await withOpsSession(async () => "unlocked");
  assert.equal(value, "unlocked");
  assert.equal(promptCalls, 1);
  assert.equal(postBodies.length, 1);
  assert.deepEqual(JSON.parse(postBodies[0]), { password: "synthetic-password" });
  const post = mock.calls.at(-1)!;
  assert.equal(post.init?.credentials, "same-origin");
  assert.equal(new Headers(post.init?.headers).get("X-MTD-CSRF"), "1");
  assert.match(new Headers(post.init?.headers).get("content-type") ?? "", /application\/json/);

  resetOpsSessionForTests();
  registerOpsPasswordPrompt(async () => false);
  let ran = false;
  await assert.rejects(
    withOpsSession(async () => { ran = true; return "nope"; }),
    (error: unknown) => error instanceof ApiError && error.statusCode === 401 && error.message.includes("관리 비밀번호"),
  );
  assert.equal(ran, false);
});

test("concurrent password_required calls share one password prompt and both settle", async (t) => {
  resetOpsSessionForTests();
  let sessionGets = 0;
  let sessionPosts = 0;
  const mock = mockFetch(call => {
    if (call.url.pathname === "/api/system/ops-session" && (call.init?.method ?? "GET") === "GET") {
      sessionGets += 1;
      return json({ authenticated: false, mode: "password_required" });
    }
    if (call.url.pathname === "/api/system/ops-session" && call.init?.method === "POST") {
      sessionPosts += 1;
      return json({ authenticated: true, mode: "password_required", expires_at: future() });
    }
    throw new Error(`unexpected request ${call.url.pathname}`);
  });
  t.after(() => { mock.restore(); resetOpsSessionForTests(); });

  // Success: two concurrent requests share one prompt; both complete.
  let promptCalls = 0;
  let releasePrompt!: (ok: boolean) => void;
  let markOpened!: () => void;
  const opened = new Promise<void>(resolve => { markOpened = resolve; });
  const unregister = registerOpsPasswordPrompt(async () => {
    promptCalls += 1;
    markOpened();
    const ok = await new Promise<boolean>(resolve => { releasePrompt = resolve; });
    if (ok) await submitOpsPassword("synthetic-password");
    return ok;
  });
  const first = withOpsSession(async () => "first");
  const second = withOpsSession(async () => "second");
  await opened;
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.equal(promptCalls, 1, "one prompt for concurrent callers");
  releasePrompt(true);
  assert.deepEqual(await Promise.all([first, second]), ["first", "second"]);
  assert.equal(promptCalls, 1);
  assert.equal(sessionGets, 1);
  assert.equal(sessionPosts, 1);
  unregister();
  resetOpsSessionForTests();

  // Cancel: both concurrent requests reject with 401 after one prompt.
  let cancelPromptCalls = 0;
  let releaseCancel!: (ok: boolean) => void;
  let markCancelOpened!: () => void;
  const cancelOpened = new Promise<void>(resolve => { markCancelOpened = resolve; });
  const unregisterCancel = registerOpsPasswordPrompt(async () => {
    cancelPromptCalls += 1;
    markCancelOpened();
    return await new Promise<boolean>(resolve => { releaseCancel = resolve; });
  });
  t.after(() => unregisterCancel());
  let ran = 0;
  const cancelled = Promise.allSettled([
    withOpsSession(async () => { ran += 1; return "a"; }),
    withOpsSession(async () => { ran += 1; return "b"; }),
  ]);
  await cancelOpened;
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.equal(cancelPromptCalls, 1, "one prompt for concurrent cancelled callers");
  releaseCancel(false);
  const outcomes = await cancelled;
  assert.equal(cancelPromptCalls, 1);
  assert.equal(ran, 0);
  for (const outcome of outcomes) {
    assert.equal(outcome.status, "rejected");
    if (outcome.status === "rejected") {
      assert.ok(outcome.reason instanceof ApiError);
      assert.equal(outcome.reason.statusCode, 401);
      assert.match(outcome.reason.message, /관리 비밀번호/);
    }
  }
});

test("operator clients send X-MTD-CSRF + same-origin credentials without Authorization when token is empty", async (t) => {
  resetOpsSessionForTests();
  const mock = mockFetch(call => {
    const path = call.url.pathname;
    if (path === "/api/system/ops-session") return json({ authenticated: true, mode: "local_auto", expires_at: future() });
    if (path === "/api/system/ops/challenges") return json({ challenge_id: "c1", expires_at: "2026-12-20T00:00:00Z", ttl_seconds: 60 });
    if (path === "/api/collection-targets/us/trash") return json({ status: "ok", partial: false });
    if (path === "/api/system/ops/candle-ingestion/collectors/status") {
      return json({ paused: false, drained: false, maintenance: false, observed_at: "2026-12-20T00:00:00Z" });
    }
    if (path === "/api/system/ops/provider-bad-rows/approve") {
      return json({ status: "success", revision: 1, approval_revision: 1, items: [], request_id: "r1" });
    }
    if (path === "/api/symbols/collect" || path === "/api/us-symbols/collect") return json({ success: true, total_count: 1, errors: [] });
    throw new Error(`unexpected request ${path}`);
  });
  t.after(() => { mock.restore(); resetOpsSessionForTests(); });

  assert.deepEqual(opsAuthHeaders(), { "X-MTD-CSRF": "1" });
  assert.deepEqual(opsAuthHeaders("  legacy-token  "), { "X-MTD-CSRF": "1", Authorization: "Bearer legacy-token" });

  await issueOperatorChallenge("", { operation_class: "ingestion_collectors_resume", scope: { request_id: "collectors" }, idempotency_key: "key-12345678" });
  await changeTargets("us", "", { kind: "trash", codes: ["AAPL"] }, "key-target-1");
  await getCollectors("");
  await changeBadRows("approve", "", [{ id: "a".repeat(64), revision: 1, raw_row_sha256: "b".repeat(64) }], "테스트 사유", "key-bad-12345");
  await collectSymbolMaster("us", "", { scope: { asset: "equity_us" }, idempotency_key: "key-symbol-1", challenge_id: "c1" });

  assert.ok(mock.calls.some(call => call.url.pathname === "/api/system/ops/challenges"));
  assert.ok(mock.calls.some(call => call.url.pathname === "/api/collection-targets/us/trash"));
  assert.ok(mock.calls.some(call => call.url.pathname === "/api/system/ops/candle-ingestion/collectors/status"));
  assert.ok(mock.calls.some(call => call.url.pathname === "/api/system/ops/provider-bad-rows/approve"));
  assert.ok(mock.calls.some(call => call.url.pathname === "/api/us-symbols/collect"));
  for (const call of mock.calls) {
    const headers = new Headers(call.init?.headers);
    assert.equal(call.init?.credentials, "same-origin", `${call.url.pathname} credentials`);
    assert.equal(headers.get("X-MTD-CSRF"), "1", `${call.url.pathname} CSRF header`);
    assert.equal(headers.get("Authorization"), null, `${call.url.pathname} must not carry Authorization`);
  }
});

test("Wave 3 panels and shell CSS keep operator-token UI out and use only design tokens", () => {
  const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");
  const forbiddenStorage = ["localStorage.setItem", "sessionStorage.setItem", "localStorage.getItem", "sessionStorage.getItem"];
  for (const rel of [
    "../../components/markets/CandleIngestionPanel.tsx",
    "../../components/markets/CollectionTargetsPanel.tsx",
    "../../components/markets/CandleReimportPanel.tsx",
    "../../components/markets/ProviderBadRowsPanel.tsx",
  ]) {
    const source = read(rel);
    assert.ok(!source.includes('type="password"'), `${rel} must not render password inputs`);
    assert.ok(!source.includes("운영자 토큰"), `${rel} must not mention operator token`);
    for (const forbidden of forbiddenStorage) assert.ok(!source.includes(forbidden), `${rel}: ${forbidden}`);
  }

  const shell = read("../../components/layout/BacktesterShell.tsx");
  assert.equal(shell.split("MTD Backtest").length - 1, 2);
  assert.ok(shell.includes("ensureOpsSession"));
  assert.ok(shell.includes("registerOpsPasswordPrompt"));
  assert.ok(shell.includes('autoComplete="current-password"'));
  assert.ok(!shell.includes("ds-badge--warning"));

  const css = read("../../components/layout/shell-redesign.css");
  const tokens = read("../../generated/frontend-shared/design/tokens.css");
  const defined = new Set([...tokens.matchAll(/(--ds-[a-z0-9-]+)\s*:/g)].map(match => match[1]));
  const used = [...css.matchAll(/var\((--[a-z0-9-]+)/g)].map(match => match[1]);
  assert.ok(used.length > 0);
  for (const token of used) assert.ok(defined.has(token), `undefined CSS token ${token}`);
  assert.ok(!css.includes("ds-btn"));
  assert.ok(!/ds-badge--up|ds-badge--down/.test(css));
  assert.match(css, /grid-template-columns: repeat\(4, minmax\(0, 1fr\)\);/);
  assert.match(css, /white-space: nowrap/);
});
