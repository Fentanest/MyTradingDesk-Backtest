import { strict as assert } from "node:assert";
import test from "node:test";
import { filtersFromSearch, keepSelection, refreshList, resolveOpen, symbolQueryFor } from "./provider-bad-rows-view";
import type { ListPage, PublicItem } from "./provider-bad-rows";

const h = (c: string) => c.repeat(64);
const item = (market: "kr" | "us", id = "a", over: Partial<PublicItem> = {}) => ({
  id: h(id), revision: 1, observation_revision: 1, market, venue: market === "us" ? "us" : "krx", session: market === "us" ? "regular" : "J", symbol: market === "us" ? "AAPL" : "005930", period: "D", provider: "p", tr_id: "x", price_basis: "raw",
  date: "2026-08-04", timestamp: 1, bucket: "b", status: "detected_unhandled", violation_kinds: ["ohlc_outside_range"], problem_fields: ["high"],
  parsed_ohlcv: { open: 10, high: 1, low: 1, close: 10, volume: 10 }, raw_row_sha256: h("b"), current_raw_row_sha256s: [h("b")], conflict_count: 0,
  first_detected_at: "t", last_seen_at: "t", last_checked_at: null, next_check_at: null, canonical_present: false, refetch: null, refetch_is_current: false, correction: null, resolution: null, ...over,
}) as PublicItem;
const page = (items: PublicItem[]): ListPage => ({ schema_version: 2, revision: 1, approval_revision: 1, total: items.length, page: 1, page_size: 50, items });

test("U3-B1: opened detail leaving the list resolves to null (no TypeError); present item resolves", () => {
  const it = item("kr");
  assert.equal(resolveOpen(page([it]), it.id), it);
  assert.equal(resolveOpen(page([]), it.id), null);
  assert.equal(resolveOpen(null, it.id), null);
});

test("U3-B1: a KR response arriving after cancel never reaches the US list", async () => {
  const original = globalThis.fetch;
  let release!: (r: Response) => void;
  globalThis.fetch = () => new Promise<Response>(resolve => { release = resolve; });
  try {
    const ctl = new AbortController(); const applied: ListPage[] = [];
    const pending = refreshList({ market: "kr" }, ctl.signal, p => applied.push(p));
    ctl.abort(); // market switched to US
    release(Response.json(page([item("kr")])));
    await pending.catch(() => undefined);
    assert.equal(applied.length, 0);
    globalThis.fetch = async () => Response.json(page([item("us")]));
    await refreshList({ market: "us" }, new AbortController().signal, p => applied.push(p));
    assert.equal(applied[0].items[0].market, "us");
  } finally { globalThis.fetch = original; }
});

test("U3-B1: selection with changed revision/status is dropped, unchanged is kept", () => {
  const a = item("kr", "a"), b = item("kr", "b");
  const { kept, dropped } = keepSelection({ [a.id]: a, [b.id]: b }, [a, { ...b, revision: 2 }]);
  assert.deepEqual(Object.keys(kept), [a.id]); assert.equal(dropped, true);
  assert.equal(keepSelection({ [a.id]: a }, [a]).dropped, false);
});

test("U3-B2: URL symbol/session seed filters and the search box (not widened to all symbols)", () => {
  const f = filtersFromSearch("?market=us&symbol=AAPL&session=regular");
  assert.deepEqual([f.market, f.symbol, f.session, f.status], ["us", "AAPL", "regular", "detected_unhandled"]);
  assert.equal(symbolQueryFor(f), "AAPL");
  assert.equal(symbolQueryFor(filtersFromSearch("")), "");
});
