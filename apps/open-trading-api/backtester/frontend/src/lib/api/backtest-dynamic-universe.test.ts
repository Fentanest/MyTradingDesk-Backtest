import assert from "node:assert/strict";
import test from "node:test";
import {
  DEFAULT_DYNAMIC_UNIVERSE_DRAFT, MAX_DYNAMIC_CANDIDATES, MAX_DYNAMIC_TOP_N,
  buildDynamicUniverse, dynamicUniverseDraftFrom, dynamicUniverseProblem,
} from "./backtest-dynamic-universe";

test("the default draft builds the wire request for both markets and never carries a non-PIT filter", () => {
  for (const market of ["kr", "us"] as const) {
    const request = buildDynamicUniverse(DEFAULT_DYNAMIC_UNIVERSE_DRAFT, market);
    assert.deepEqual(request, {
      rebalance_schedule: "monthly", top_n: 10, market, filters: { return_days: 20 }, rank_by: "return_pct", rank_order: "desc",
    });
    assert.ok(!("industry_code" in request.filters));
  }
});

test("every_n_bars carries its period, filters are only sent when filled, and a saved request restores the draft", () => {
  const draft = { ...DEFAULT_DYNAMIC_UNIVERSE_DRAFT, schedule: "every_n_bars" as const, everyNBars: "5", topN: "3", rankBy: "adv" as const, advDays: "10", minAdv: "1000000", minPrice: "500" };
  const request = buildDynamicUniverse(draft, "kr");
  assert.equal(request.every_n_bars, 5);
  assert.deepEqual(request.filters, { min_price: 500, adv_days: 10, min_adv: 1000000, return_days: 20 });
  assert.deepEqual(dynamicUniverseDraftFrom(request), { ...draft });
  assert.deepEqual(dynamicUniverseDraftFrom(undefined), DEFAULT_DYNAMIC_UNIVERSE_DRAFT);
});

test("input problems match the engine limits", () => {
  const ok = DEFAULT_DYNAMIC_UNIVERSE_DRAFT;
  assert.equal(dynamicUniverseProblem(ok, 10), null);
  assert.match(String(dynamicUniverseProblem({ ...ok, topN: String(MAX_DYNAMIC_TOP_N + 1) }, 10)), /편입 종목 수/);
  assert.match(String(dynamicUniverseProblem(ok, MAX_DYNAMIC_CANDIDATES + 1)), /후보 종목/);
  assert.match(String(dynamicUniverseProblem({ ...ok, schedule: "every_n_bars", everyNBars: "" }, 10)), /봉 간격/);
  assert.match(String(dynamicUniverseProblem({ ...ok, returnDays: "" }, 10)), /계산 기간/);
  assert.match(String(dynamicUniverseProblem({ ...ok, minPrice: "9", maxPrice: "1" }, 10)), /최소값/);
  assert.match(String(dynamicUniverseProblem({ ...ok, rankBy: "volatility_pct", volatilityDays: "" }, 10)), /변동성|계산 기간/);
  assert.match(String(dynamicUniverseProblem({ ...ok, rankBy: "volatility_pct", volatilityDays: "1" }, 10)), /2 이상의 정수/);
  assert.match(String(dynamicUniverseProblem({ ...ok, volatilityDays: "20", minVolatilityPct: "5", maxVolatilityPct: "2" }, 10)), /최소값/);
});

test("volatility rank and bounds round-trip cleanly for both markets", () => {
  const draft = { ...DEFAULT_DYNAMIC_UNIVERSE_DRAFT, rankBy: "volatility_pct" as const, rankOrder: "asc" as const, volatilityDays: "20", minVolatilityPct: "0.5", maxVolatilityPct: "4.5" };
  assert.equal(dynamicUniverseProblem(draft, 10), null);
  for (const market of ["kr", "us"] as const) {
    const request = buildDynamicUniverse(draft, market);
    assert.equal(request.rank_by, "volatility_pct");
    assert.equal(request.rank_order, "asc");
    assert.equal(request.filters.volatility_days, 20);
    assert.equal(request.filters.min_volatility_pct, 0.5);
    assert.equal(request.filters.max_volatility_pct, 4.5);
    assert.deepEqual(dynamicUniverseDraftFrom(request), draft);
  }
});
