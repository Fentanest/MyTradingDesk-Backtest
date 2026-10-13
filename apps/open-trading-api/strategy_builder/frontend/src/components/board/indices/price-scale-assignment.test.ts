/**
 * 지수 다중축 회귀 계약.
 *
 * 결론: primary 양방향 전환과 3번째 이후 계열의 독립 autoscale을 값 크기와
 * 무관하게 검증한다. comparison SMA는 생성하지 않는 현행 범위를 유지한다.
 */
import assert from "node:assert/strict";
import test from "node:test";

import { assignPriceScales } from "./price-scale-assignment";

test("KOSPI와 KOSDAQ primary를 양방향 전환해도 primary는 right다", () => {
  const keys = ["major:kospi", "major:kosdaq"];

  assert.deepEqual(
    Object.fromEntries(assignPriceScales(keys, "major:kospi", false)),
    { "major:kospi": "right", "major:kosdaq": "left" },
  );
  assert.deepEqual(
    Object.fromEntries(assignPriceScales(keys, "major:kosdaq", false)),
    { "major:kosdaq": "right", "major:kospi": "left" },
  );
});

test("3번째 이후 절대값 계열은 서로 다른 overlay scale을 쓴다", () => {
  const scales = assignPriceScales(
    ["major:kospi", "major:kosdaq", "major:sp500", "major:nasdaq"],
    "major:kospi",
    false,
  );

  assert.equal(scales.get("major:kospi"), "right");
  assert.equal(scales.get("major:kosdaq"), "left");
  assert.equal(scales.get("major:sp500"), "overlay:major:sp500");
  assert.equal(scales.get("major:nasdaq"), "overlay:major:nasdaq");
  assert.notEqual(scales.get("major:sp500"), scales.get("major:nasdaq"));
});

test("정규화 비교 모드는 모든 계열이 right를 공유한다", () => {
  const scales = assignPriceScales(
    ["major:kospi", "major:kosdaq", "major:sp500"],
    "major:kosdaq",
    true,
  );

  assert.deepEqual(new Set(scales.values()), new Set(["right"]));
});
