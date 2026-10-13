import assert from "node:assert/strict";
import test from "node:test";

import { decodeLastKnownPrices, type LastKnownPriceQuote } from "./market";
import { toLastKnownQuoteSnapshot } from "@/components/markets/shared/desk/live/stream";

function raw(overrides: Partial<LastKnownPriceQuote> = {}): LastKnownPriceQuote {
  return {
    kind: "snapshot",
    market: "kr",
    symbol: "005930",
    quote_axis: "krx",
    price: 71_000,
    source: "feed_snapshot",
    price_date: "2026-09-18",
    quoted_at: "2026-09-18T06:29:59Z",
    observed_at: "2026-09-20T01:00:00Z",
    stale_reason: "trading_day_elapsed",
    durable_at: "2026-09-18T06:30:00Z",
    ...overrides,
  };
}

test("11필드 응답을 보존하고 unavailable과 손상 응답을 구분한다", () => {
  const decoded = decodeLastKnownPrices({
    source: "ls-last-known",
    market: "kr",
    quote_axis: "krx",
    quotes: [raw(), raw({ symbol: "000660", price: null, source: "unavailable", price_date: "", quoted_at: null, observed_at: null, stale_reason: "last_known_absent", durable_at: null })],
  });
  assert.deepEqual(decoded.quotes[0], raw());
  assert.equal(toLastKnownQuoteSnapshot(decoded.quotes[1], "kr"), null);
  assert.throws(
    () => decodeLastKnownPrices({ ...decoded, quotes: [{ ...raw(), durable_at: 17 }] }),
    /11필드 계약/,
  );
});
