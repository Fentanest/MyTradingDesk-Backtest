import { strict as assert } from "node:assert";
import { createHash } from "node:crypto";
import test from "node:test";
import { ApiError } from "./client";
import { badRowBinding, badRowQuery, changeBadRows, getBadRows, getBadRowSummary, goJsonString, normalizeBatch, workerNotice } from "./provider-bad-rows";

const h = (c: string) => c.repeat(64);

test("challenge scope matches Go json digest: sorted, deduped, escaped, 21 rejected", async () => {
  assert.equal(goJsonString("a<b>& é"), "\"a\\u003cb\\u003e\\u0026\\u2028é\"");
  const items = [{ id: h("b"), revision: 2, raw_row_sha256: h("1") }, { id: h("a"), revision: 1, raw_row_sha256: h("2") }, { id: h("a"), revision: 1, raw_row_sha256: h("2") }];
  const { binding } = await badRowBinding("approve", items, "  <제외>  ", "k");
  const canonical = `{"action":"approve","items":[{"id":"${h("a")}","revision":1,"raw_row_sha256":"${h("2")}"},{"id":"${h("b")}","revision":2,"raw_row_sha256":"${h("1")}"}],"reason":"\\u003c제외\\u003e"}`;
  assert.equal(binding.scope.request_id, `badrow1:${createHash("sha256").update(canonical).digest("hex")}`);
  assert.equal(binding.operation_class, "provider_bad_row_approve");
  assert.throws(() => normalizeBatch(Array.from({ length: 21 }, (_, i) => ({ id: i.toString(16).padStart(64, "0"), revision: 1, raw_row_sha256: h("1") })), "x"));
  assert.throws(() => normalizeBatch([items[0], { ...items[0], revision: 3 }], "x"));
});

test("filters in query; old schema is an error not an empty list; 409/429/501 keep status", async () => {
  assert.equal(badRowQuery({ market: "us", status: "detected_unhandled", page: 1, symbol: "" }), "market=us&status=detected_unhandled");
  const original = globalThis.fetch;
  try {
    globalThis.fetch = async () => Response.json({ schema_version: 1, items: [], total: 0 });
    await assert.rejects(getBadRows({ market: "kr" }));
    for (const status of [409, 429, 501]) {
      globalThis.fetch = async path => String(path).endsWith("challenges") ? Response.json({ challenge_id: "c" }) : Response.json({ error: { code: "x" } }, { status });
      await assert.rejects(changeBadRows("refetch", "t", [{ id: h("a"), revision: 1, raw_row_sha256: h("1") }], "r", "k"), (e: unknown) => e instanceof ApiError && e.statusCode === status);
    }
  } finally { globalThis.fetch = original; }
});

const goodItem = () => ({
  id: h("a"), revision: 1, observation_revision: 1, market: "us", venue: "us", session: "regular", symbol: "AAPL", period: "1m", provider: "ls", tr_id: "x", price_basis: "raw",
  date: "2026-10-20", timestamp: 1760000000, bucket: "1760000000", status: "detected_unhandled", violation_kinds: ["ohlc_outside_range"], problem_fields: ["high"],
  parsed_ohlcv: { open: 1, high: 0, low: 1, close: 1, volume: 1 }, raw_row_sha256: h("e"), current_raw_row_sha256s: [h("e")], conflict_count: 0,
  first_detected_at: "2026-10-01T00:00:00Z", last_seen_at: "2026-10-20T00:00:00Z", last_checked_at: null, next_check_at: null, canonical_present: null,
  refetch: null, refetch_is_current: false, correction: null, resolution: null,
});
const goodRefetch = { connected: false, worker_active: false, worker_status: "not_connected", last_tick_at: null, last_attempt_at: null, last_completed_at: null, last_failure_at: null, last_failure: null, due_count: 0, queued_count: 0, running_count: 0, delayed_count: 0, failure_count: 0 };

test("required fields missing are an explicit error; a valid v2 sample (US minute, session, session-qualified) passes", async () => {
  const original = globalThis.fetch;
  const list = (items: unknown[], extra: object = {}) => ({ schema_version: 2, revision: 1, approval_revision: 1, total: items.length, page: 1, page_size: 50, items, ...extra });
  try {
    globalThis.fetch = async () => Response.json(list([goodItem()]));
    assert.equal((await getBadRows({ market: "us", session: "regular" })).items[0].session, "regular");
    for (const bad of [list([{ ...goodItem(), parsed_ohlcv: {} }]), list([goodItem()], { page_size: undefined }), list([{ ...goodItem(), canonical_present: undefined }]),
      list([{ ...goodItem(), refetch: { state: "weird" } }]), list([{ ...goodItem(), refetch: { observation_revision: 1, request_id: "r", state: "completed", queued_at: "t", started_at: null, last_attempt_at: null, completed_at: "t", next_retry_at: null, result: { outcome: "made_up", reason: null } } }])]) {
      globalThis.fetch = async () => Response.json(bad);
      await assert.rejects(getBadRows({ market: "us" }));
    }
    const summary = { schema_version: 2, revision: 1, approval_revision: 1, checked_at: "2026-10-20T00:00:00Z", unhandled_count: 0, approved_excluded_count: 0, resolved_count: 0, old_unhandled_count: 0, unhandled_gap_count: 0, approved_excluded_gap_count: 0, unknown_gap_count: 0, refetch: goodRefetch };
    globalThis.fetch = async () => Response.json(summary);
    assert.equal((await getBadRowSummary({ market: "kr" })).refetch.connected, false);
    globalThis.fetch = async () => Response.json({ ...summary, refetch: {} });
    await assert.rejects(getBadRowSummary({ market: "kr" }));
  } finally { globalThis.fetch = original; }
});

test("workerNotice: booting only within 180s of worker start with no tick; later or after a tick is an alert", () => {
  const base = { ...goodRefetch, connected: true, worker_status: "unknown", worker_started_at: "2026-10-20T00:00:00Z" } as Parameters<typeof workerNotice>[0];
  assert.equal(workerNotice(base, "2026-10-20T00:00:30Z"), "booting");
  assert.equal(workerNotice(base, "2026-10-20T00:03:01Z"), "stopped");
  assert.equal(workerNotice({ ...base, last_tick_at: "2026-10-20T00:00:10Z" }, "2026-10-20T00:00:30Z"), "stopped");
  assert.equal(workerNotice({ ...base, worker_active: true, worker_status: "idle" }, "2026-10-20T00:00:30Z"), "none");
  assert.equal(workerNotice({ ...base, connected: false }, "2026-10-20T00:00:30Z"), "none");
});
