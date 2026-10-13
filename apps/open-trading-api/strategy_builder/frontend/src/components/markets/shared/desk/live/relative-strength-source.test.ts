import assert from "node:assert/strict";
import test from "node:test";

import { fetchRelativeStrengthIndex } from "./relative-strength-source";

test("같은 지수·주기 반복 조회는 5분 공용 promise 캐시가 1콜로 합친다", async () => {
  const originalFetch = globalThis.fetch;
  let calls = 0;
  globalThis.fetch = (async (input: RequestInfo | URL) => {
    calls += 1;
    assert.match(String(input), /inquire-daily-indexchartprice/);
    return new Response(JSON.stringify({
      status: "success",
      data: {
        output2: [
          {
            stck_bsop_date: "20260811",
            bstp_nmix_oprc: "3200",
            bstp_nmix_hgpr: "3220",
            bstp_nmix_lwpr: "3190",
            bstp_nmix_prpr: "3210",
            acml_vol: "100",
          },
        ],
      },
    }), { status: 200, headers: { "content-type": "application/json" } });
  }) as typeof fetch;

  try {
    const [first, concurrent] = await Promise.all([
      fetchRelativeStrengthIndex("kospi", "D"),
      fetchRelativeStrengthIndex("kospi", "D", "prod"),
    ]);
    const repeated = await fetchRelativeStrengthIndex("kospi", "D");
    assert.equal(calls, 1);
    assert.deepEqual(first, concurrent);
    assert.deepEqual(first, repeated);
    assert.equal(first.points[0]?.close, 3210);
  } finally {
    globalThis.fetch = originalFetch;
  }
});
