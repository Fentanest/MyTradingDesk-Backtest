import assert from "node:assert/strict";
import { test } from "node:test";
import { userMessage } from "./user-message";

test("server Korean reasons, including codes and punctuation, survive; missing messages use the caller fallback", () => {
  const message = "미국 주식 60분봉: AAPL은 지원하지 않습니다.";
  assert.equal(userMessage({ payload: { message, error_code: "SERIES_TARGET_UNSUPPORTED" } }, "실패"), message);
  assert.equal(userMessage({ error_code: "DAILY_MA_PERIOD_EXCEEDED" }, "실패"), "실패");
  assert.equal(userMessage(new Error('전략 YAML: risk.stop_loss 값을 확인하세요.'), "실패"), '전략 YAML: risk.stop_loss 값을 확인하세요.');
  assert.equal(userMessage(new Error("005930: 국내 주식 일봉을 불러오지 못했습니다. 캔들 관리에서 종목과 기간을 확인한 뒤 수집을 실행해 주세요."), "실패"), "005930: 국내 주식 일봉을 불러오지 못했습니다. 캔들 관리에서 종목과 기간을 확인한 뒤 수집을 실행해 주세요.");
  assert.equal(userMessage({ payload: { message: "AAPL: 미국 주식 일봉을 불러오지 못했습니다. 캔들 관리에서 종목과 기간을 확인한 뒤 수집을 실행해 주세요." } }, "실패"), "AAPL: 미국 주식 일봉을 불러오지 못했습니다. 캔들 관리에서 종목과 기간을 확인한 뒤 수집을 실행해 주세요.");
  assert.equal(userMessage({ message: "internal: 한국어 /private/path", error_code: "DAILY_MA_PERIOD_EXCEEDED" }, "실패"), "실패");
  assert.equal(userMessage({ message: "internal: /private/path", error_code: "NEW_UNKNOWN" }, "실패"), "실패");
});
