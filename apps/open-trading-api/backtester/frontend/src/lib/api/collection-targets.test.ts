import { strict as assert } from "node:assert";
import { createHash } from "node:crypto";
import test from "node:test";
import { summarizeCapacityProjection, formatDurationHours, changeTargets, coordinateLabels, displayTargetSymbol, getStoredData, normalizeTargetCode, targetBinding, type StoredSymbol, type TrashItem } from "./collection-targets";
import { ApiError } from "./client";

test("operator scope binds values; 207 stays a partial result and DELETE carries auth/body", async () => {
  const binding = await targetBinding("us", { kind: "trash", codes: ["AAPL", "MSFT"] }, "key-1");
  assert.deepEqual(binding.scope, { request_id: `targets1:${createHash("sha256").update("candle_trash_delete|us|AAPL,MSFT").digest("hex")}` });
  const original = globalThis.fetch;
  const calls: { path: string; init?: RequestInit }[] = [];
  const partial = { status: "partial", partial: true, items: [{ symbol: "AAPL" }], failed: { symbol: "MSFT", reason: "busy", http_status: 503, outcome: "unknown" }, pending: ["AMD"] };
  globalThis.fetch = async (path, init) => {
    calls.push({ path: String(path), init });
    return Response.json(String(path).endsWith("challenges") ? { challenge_id: "challenge" } : partial, { status: String(path).endsWith("challenges") ? 200 : 207 });
  };
  try {
    assert.deepEqual(await changeTargets("us", "synthetic-token", { kind: "trash", codes: ["aapl", " MSFT "] }, "key-1"), partial);
    assert.equal(calls.length, 2);
    assert.equal((calls[1].init?.headers as Record<string, string>).Authorization, "Bearer synthetic-token");
    assert.equal(JSON.parse(String(calls[1].init?.body)).scope.request_id, binding.scope.request_id);
    await changeTargets("us", "synthetic-token", { kind: "remove", codes: ["aapl"] }, "key-2");
    assert.equal(calls[3].init?.method, "DELETE");
    assert.equal(JSON.parse(String(calls[3].init?.body)).scope.symbol, "US:AAPL");
  } finally { globalThis.fetch = original; }
});

test("by-id US rows label the projected ticker and bind every action to the preserved key", async () => {
  const key = "cik-0001500435__sym-GPRO__g-001";
  const stored: StoredSymbol = { market: "us", symbol: key, display_symbol: "GPRO", security_key: key, coordinates: [], collection_target: true, delete_allowed: true, delete_reason: null };
  const trashItem: TrashItem = { id: "trash-1", symbol: key, display_symbol: "GPRO", security_key: key, coordinates: [], status: "trashed", state: "trashed", remaining_seconds: 60, expires_at: "2026-12-09T00:00:00Z" };
  assert.equal(displayTargetSymbol(stored), "GPRO");
  assert.equal(displayTargetSymbol(trashItem), "GPRO");
  assert.equal(displayTargetSymbol({ symbol: key, display_symbol: null }), key);
  assert.equal(displayTargetSymbol({ ...stored, display_symbol: undefined }), key);
  assert.equal(normalizeTargetCode(` ${key} `), key);
  assert.equal(displayTargetSymbol({ symbol: "aapl", display_symbol: "AAPL" }), "AAPL");

  const requestId = (operation: string, value: string) =>
    `targets1:${createHash("sha256").update(`${operation}|us|${value}`).digest("hex")}`;
  const code = normalizeTargetCode(key);
  assert.deepEqual((await targetBinding("us", { kind: "trash", codes: [code] }, "key")).scope, { request_id: requestId("candle_trash_delete", code) });
  assert.deepEqual((await targetBinding("us", { kind: "restore", codes: [code] }, "key")).scope, { request_id: requestId("candle_trash_restore", code) });
  assert.deepEqual((await targetBinding("us", { kind: "add", codes: [code] }, "key")).scope, { request_id: requestId("collection_targets_add", code) });
  assert.deepEqual((await targetBinding("us", { kind: "minute-policy", action: "bulk_selected", enabled: false, codes: [code] }, "key")).scope, {
    request_id: requestId("collection_targets_minute_policy", `bulk_selected|false|${code}||`),
  });
  assert.deepEqual((await targetBinding("us", { kind: "remove", codes: [code] }, "key")).scope, { symbol: `US:${key}` });
});

test("cold data scan shares pending read; failed scans release lock and preserve error envelope", async () => {
  const original = globalThis.fetch;
  let release!: (value: Response) => void;
  let count = 0;
  globalThis.fetch = async () => { count++; return new Promise(resolve => { release = resolve; }); };
  try {
    const first = getStoredData("kr", 0);
    assert.equal(getStoredData("kr", 0), first);
    assert.equal(count, 1);
    release(Response.json({ code: "unavailable", message: "scan failed", details: { status: "unavailable", reason: "io", partial: false } }, { status: 503 }));
    await assert.rejects(first, (error: ApiError) => error.statusCode === 503 && (error.payload?.details as { reason?: string })?.reason === "io");
    const second = getStoredData("kr", 0);
    assert.equal(count, 2);
    release(Response.json({ total: 0, items: [], data_observed_at: "2026-10-24T00:00:00Z" }));
    assert.equal((await second).total, 0);
  } finally { globalThis.fetch = original; }
});

test("minute policy binds and forwards the action, values and revision with the same key", async () => {
  const original = globalThis.fetch;
  const calls: { path: string; init?: RequestInit }[] = [];
  globalThis.fetch = async (path, init) => {
    calls.push({ path: String(path), init });
    return Response.json(String(path).endsWith("/challenges") ? { challenge_id: "policy-challenge" } : { status: "success" });
  };
  try {
    const key = "minute-policy-01";
    await changeTargets("kr", "synthetic-token", {
      kind: "minute-policy", action: "bulk_selected", enabled: false, codes: [" 0009k0", "a1234567890b "], expected_version: 200,
    }, key);
    const operation_class = "collection_targets_minute_policy";
    const scope = { request_id: `targets1:${createHash("sha256").update(`${operation_class}|kr|bulk_selected|false|0009K0,A1234567890B||200`).digest("hex")}` };
    const binding = { scope, operation_class, idempotency_key: key };
    assert.equal(new URL(calls[0].path, "http://localhost").pathname, "/api/system/ops/challenges");
    assert.deepEqual(JSON.parse(String(calls[0].init?.body)), binding);
    assert.equal(new URL(calls[1].path, "http://localhost").pathname, "/api/collection-targets/kr/minute-policy");
    assert.equal(calls[1].init?.method, "POST");
    assert.equal(new Headers(calls[1].init?.headers).get("Idempotency-Key"), key);
    assert.equal(new Headers(calls[1].init?.headers).get("Authorization"), "Bearer synthetic-token");
    assert.deepEqual(JSON.parse(String(calls[1].init?.body)), {
      ...binding, challenge_id: "policy-challenge", action: "bulk_selected", enabled: false,
      codes: ["0009K0", "A1234567890B"], expected_version: 200,
    });
    const periods = await targetBinding("us", { kind: "minute-policy", action: "set_periods", periods: ["1m", "240m"] }, key);
    assert.equal(periods.scope.request_id, `targets1:${createHash("sha256").update(`${operation_class}|us|set_periods|||1m,240m|`).digest("hex")}`);
  } finally { globalThis.fetch = original; }
});

test("candle coordinates prefer the explicit timeframe and read both path forms", () => {
  const coordinate = "candle-store/us/by-id/120m/cik-0000320193__AAPL.csv";
  assert.deepEqual(coordinateLabels(coordinate), { coordinate, venue: "us", timeframe: "120m" });
  assert.equal(coordinateLabels({ coordinate, timeframe: "240m" }).timeframe, "240m");
  assert.equal(coordinateLabels("candle-store/krx/D/0009K0.csv").timeframe, "D");
});

test("UsSecurityKey keeps its case while legacy tickers uppercase, and by-id labels derive the period", async () => {
  const key = "cik-0001500435__sym-GPRO__g-001";
  assert.equal(normalizeTargetCode(` ${key} `), key);
  assert.equal(normalizeTargetCode(" aapl "), "AAPL");
  const coordinate = `candle-store/us/by-id/D/${key}.csv`;
  assert.deepEqual(coordinateLabels(coordinate), { coordinate, venue: "us", timeframe: "D" });
  assert.equal(coordinateLabels({ coordinate, timeframe: null }).timeframe, "D");
  // The signed binding forwards the preserved, trimmed key byte-for-byte.
  const original = globalThis.fetch;
  const calls: { path: string; init?: RequestInit }[] = [];
  globalThis.fetch = async (path, init) => {
    calls.push({ path: String(path), init });
    return Response.json(String(path).endsWith("challenges") ? { challenge_id: "challenge" } : { status: "ok" });
  };
  try {
    await changeTargets("us", "synthetic-token", { kind: "trash", codes: [` ${key} `] }, "key-sec");
    assert.deepEqual(JSON.parse(String(calls[1].init?.body)).codes, [key]);
  } finally { globalThis.fetch = original; }
});

const cap = (daily: boolean, minOk: boolean, maxOk: boolean, cons: number | null, legacy = false) => {
  const d = { estimated_seconds: 1, pct_of_window: 1, fits_budget: daily, max_symbols_in_budget: 9000 };
  const m = { min_seconds: 1, max_seconds: 2, min_pct_of_window: 1, max_pct_of_window: 2, fits_budget_min: minOk, fits_budget_max: maxOk, max_symbols_in_budget_conservative: cons, max_symbols_in_budget_optimistic: cons };
  return { effective_daily_symbols: 1, effective_minute_symbols: 1, active_minute_periods: ["1m"],
    by_key_count: [1, 2].map(keys => legacy ? { keys, daily_g3204: d, minute_g3203: m } : { keys, daily: d, minute: m }) };
};
test("summarizeCapacityProjection covers KR, minute-off, over budget, US and legacy shapes", () => {
  assert.equal(summarizeCapacityProjection(null), null);
  assert.equal(summarizeCapacityProjection(cap(true, true, true, 5000))?.severity, "ok");
  assert.equal(summarizeCapacityProjection(cap(true, true, true, null))?.overBudget, false);
  const over = summarizeCapacityProjection(cap(true, false, false, 2845));
  assert.equal(over?.severity, "over");
  assert.match(over!.advice, /2,845종목/);
  assert.match(over!.advice, /지정 목록/);
  assert.equal(summarizeCapacityProjection(cap(true, false, false, 2845, true))?.severity, "over");
  const warn = cap(true, true, true, 100);
  warn.by_key_count[0] = { keys: 1, daily: warn.by_key_count[0].daily!, minute: { ...warn.by_key_count[0].minute!, fits_budget_max: false } };
  assert.equal(summarizeCapacityProjection(warn)?.severity, "warn");
  assert.equal(formatDurationHours(7200), "2.0시간");
  assert.equal(formatDurationHours(600), "10분");
});
