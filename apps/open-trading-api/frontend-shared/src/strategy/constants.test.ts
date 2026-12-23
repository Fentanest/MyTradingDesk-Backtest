import assert from "node:assert/strict";
import test from "node:test";

import {
  ALL_INDICATORS,
  CANDLESTICK_PATTERNS,
  INDICATORS,
  searchIndicators,
} from "./constants";

test("D575 P1-3: 178종 지표 전수는 각 nameKo 검색에서 자기 자신을 찾는다", () => {
  assert.equal(INDICATORS.length, 112);
  assert.equal(CANDLESTICK_PATTERNS.length, 66);
  assert.equal(ALL_INDICATORS.length, 178);

  for (const indicator of ALL_INDICATORS) {
    const results = searchIndicators(indicator.nameKo);
    assert.ok(
      results.some((result) => result.id === indicator.id),
      `${indicator.id} (${indicator.nameKo}) must be found by its nameKo`,
    );
  }
});

test("D575 P1-3: searchIndicators는 대소문자·앞뒤 공백·공백 토큰 검색을 처리한다", () => {
  assert.deepEqual(searchIndicators(""), ALL_INDICATORS);
  assert.deepEqual(searchIndicators("   "), ALL_INDICATORS);

  const rsi = searchIndicators("RSI 상대");
  assert.ok(rsi.some((result) => result.id === "rsi"));
  assert.ok(searchIndicators("  rsi 상대  ").some((result) => result.id === "rsi"));

  const emaGap = searchIndicators("ema 이격");
  assert.ok(emaGap.some((result) => result.id === "ema_distance_pct"));

  const atrTrailing = searchIndicators("atr 트레일링");
  assert.ok(atrTrailing.some((result) => result.id === "atr_trailing_stop"));
});

test("D575 P2-2: 캔들스틱 66종 모두 비어 있지 않고 nameKo와 다른 설명을 가진다", () => {
  assert.equal(CANDLESTICK_PATTERNS.length, 66);
  for (const pattern of CANDLESTICK_PATTERNS) {
    assert.ok(
      pattern.description.trim().length > 0,
      `${pattern.id} description must not be empty`,
    );
    assert.notEqual(
      pattern.description.trim(),
      pattern.nameKo.trim(),
      `${pattern.id} description must differ from nameKo`,
    );
  }
});
