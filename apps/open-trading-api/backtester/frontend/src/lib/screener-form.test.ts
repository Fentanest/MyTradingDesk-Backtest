import assert from "node:assert/strict";
import test from "node:test";
import { buildScreenerRequest, parseScreenerNumber } from "../components/symbols/useScreenerForm";

const base = {
  mode: "pit" as const,
  market: "kr" as const,
  asOf: "2025-01-02",
  preset: true,
  minPrice: "",
  maxPrice: "",
  advDays: "20",
  minAdv: "",
  returnDays: "20",
  minReturn: "",
  maxVol: "",
  rankBy: "" as const,
  limit: "50",
  industry: "",
};

test("parseScreenerNumber 는 빈 값과 비숫자를 undefined 로 처리한다", () => {
  assert.equal(parseScreenerNumber(""), undefined);
  assert.equal(parseScreenerNumber("   "), undefined);
  assert.equal(parseScreenerNumber("abc"), undefined);
  assert.equal(parseScreenerNumber(" 12.5 "), 12.5);
  assert.equal(parseScreenerNumber("0"), 0);
});

test("buildScreenerRequest 는 PIT 요청에서 undefined 필드를 제거하고 민감한 필터만 포함한다", () => {
  const request = buildScreenerRequest(base);
  assert.deepEqual(request, {
    mode: "pit",
    market: "kr",
    as_of: "2025-01-02",
    preset: "collection-targets",
    rank_order: "desc",
    limit: 50,
  });
  assert.equal("min_adv" in request, false);
  assert.equal("industry_code" in request, false);
});

test("buildScreenerRequest 는 정렬 기준에 맞는 기간과 현재 스냅샷 업종 코드를 포함한다", () => {
  const adv = buildScreenerRequest({ ...base, preset: false, rankBy: "adv", minAdv: "100" });
  assert.equal(adv.adv_days, 20);
  assert.equal(adv.min_adv, 100);
  assert.equal("preset" in adv, false);

  const returns = buildScreenerRequest({ ...base, rankBy: "return_pct", minReturn: "5" });
  assert.equal(returns.return_days, 20);
  assert.equal(returns.min_return_pct, 5);

  const volatility = buildScreenerRequest({ ...base, rankBy: "volatility_pct", maxVol: "3" });
  assert.equal(volatility.volatility_days, 20);
  assert.equal(volatility.max_volatility_pct, 3);

  const snapshot = buildScreenerRequest({
    ...base,
    mode: "current_snapshot",
    market: "us",
    industry: "  45  ",
  });
  assert.equal(snapshot.industry_code, "45");
  assert.equal("as_of" in snapshot, false);

  const pitWithIndustry = buildScreenerRequest({ ...base, industry: "45" });
  assert.equal("industry_code" in pitWithIndustry, false);
});
