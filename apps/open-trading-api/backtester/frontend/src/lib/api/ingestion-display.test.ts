import assert from "node:assert/strict";
import test from "node:test";
import { attemptsText, campaignLabel, formatTimeframeDisplay, nativeFailureReason, shortTime } from "./ingestion-display";
import { candlePeriodLabel } from "./ingestion-observability";

test("campaign id becomes a human label and unknown ids stay generic", () => {
  assert.equal(campaignLabel("kr-equity-2026-11-02-1793617800003"), "국장 11/02 수집");
  assert.equal(campaignLabel("us-equity-2026-10-30-1"), "미장 10/30 수집");
  assert.equal(campaignLabel("weird"), "수집 기록");
});
test("short time and attempts text", () => {
  assert.equal(shortTime("2026-11-02T13:04:09Z"), "11/02 22:04");
  assert.equal(shortTime(null), "기록 없음");
  assert.equal(attemptsText({ ls: 0, kis: 1 }), "LS 증권 0회 · 한국투자 1회");
  assert.equal(attemptsText({ ls: 2, kis: 0 }, "us_incremental"), "LS 증권 2회");
  assert.equal(attemptsText({ ls: 2, kis: 0 }, "us_period_incremental"), "LS 증권 2회");
  assert.equal(attemptsText({ ls: 2, kis: 1 }, "us_incremental"), "LS 증권 2회 · 한국투자 1회");
});

test("failure explanations do not render raw diagnostics", async () => {
  const { nativeFailureReason } = await import("./ingestion-display");
  assert.match(nativeFailureReason("basis_mismatch"),/가격 기준/);
  assert.match(nativeFailureReason(undefined),/확인하지 못/);
  assert.doesNotMatch(nativeFailureReason("https://private/?secret=example"),/private|secret/);
});

test("native candle failures explain empty data and invalid prices", () => {
  assert.equal(nativeFailureReason("provider_empty"), "증권사 응답에 수집할 봉이 없었습니다.");
  assert.equal(nativeFailureReason("nonpositive_price"), "공급된 봉에 0 이하 가격이 있어 저장하지 않았습니다.");
  assert.equal(nativeFailureReason("storage_pending"), "저장소가 점유 중이어서 받은 자료의 저장을 잠시 보류했습니다.");
});

test("formatTimeframeDisplay 와 candlePeriodLabel 은 같은 한국어 봉 주기 표기를 쓴다", () => {
  for (const [raw, label] of [
    ["D", "일봉"],
    ["w", "주봉"],
    ["M", "월봉"],
    ["Y", "연봉"],
    ["1m", "1분봉"],
    ["60m", "60분봉"],
    ["03m", "3분봉"],
    [" 120m ", "120분봉"],
    ["X", "주기 미확인"],
  ] as const) {
    assert.equal(formatTimeframeDisplay(raw), label, `formatTimeframeDisplay(${raw})`);
    assert.equal(candlePeriodLabel(raw), label, `candlePeriodLabel(${raw})`);
  }
});
