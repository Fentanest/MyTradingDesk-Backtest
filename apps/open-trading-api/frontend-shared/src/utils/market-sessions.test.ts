import assert from "node:assert/strict";
import test from "node:test";

import {
  MARKET_SESSION_AXIS_LABELS,
  MARKET_SESSION_FORMAL_LABELS,
  SECONDARY_SESSION_LABELS,
  US_SESSION_LABELS,
  formatSessionLabel,
  isUsSessionWindow,
  secondarySessionLabel,
  sessionAxisLabel,
  usSessionLabel,
} from "./market-sessions";

test("compact and formal axis label maps preserve UI copy", () => {
  assert.deepEqual(MARKET_SESSION_AXIS_LABELS, {
    J: "KRX 정규장",
    NX: "NXT",
    UN: "통합(KRX+NXT)",
    daytime: "주간거래",
    premarket: "프리마켓",
    regular: "정규장",
    after: "애프터마켓",
  });
  assert.deepEqual(MARKET_SESSION_FORMAL_LABELS, {
    J: "한국거래소",
    NX: "넥스트레이드",
    UN: "통합",
    daytime: "주간거래",
    premarket: "프리마켓",
    regular: "정규장",
    after: "애프터마켓",
  });
  assert.deepEqual(US_SESSION_LABELS, {
    daytime: "주간거래",
    premarket: "프리마켓",
    regular: "정규장",
    after: "애프터마켓",
  });
  assert.deepEqual(SECONDARY_SESSION_LABELS, {
    after: "애프터 마지막",
    premarket: "프리마켓 마지막",
    daytime: "주간 마지막",
    regular: "정규장 마지막",
  });
});

test("label helpers resolve variants, fallbacks, and unknown sessions", () => {
  assert.equal(sessionAxisLabel("J"), "KRX 정규장");
  assert.equal(sessionAxisLabel("J", "formal"), "한국거래소");
  assert.equal(sessionAxisLabel("unknown"), undefined);
  assert.equal(sessionAxisLabel(null), undefined);
  assert.equal(formatSessionLabel("J", { variant: "formal" }), "한국거래소");
  assert.equal(
    formatSessionLabel("unknown", { variant: "formal", fallback: "거래 시간대 미확인" }),
    "거래 시간대 미확인",
  );
  assert.equal(formatSessionLabel("unknown"), "unknown");
  assert.equal(usSessionLabel("after"), "애프터마켓");
  assert.equal(usSessionLabel("J"), undefined);
  assert.equal(secondarySessionLabel("premarket"), "프리마켓 마지막");
  assert.equal(secondarySessionLabel("J"), undefined);
});

test("isUsSessionWindow narrows the four US session codes", () => {
  for (const value of ["daytime", "premarket", "regular", "after"]) {
    assert.equal(isUsSessionWindow(value), true);
  }
  for (const value of ["closed", "J", "NX", "", null, undefined]) {
    assert.equal(isUsSessionWindow(value), false);
  }
});
