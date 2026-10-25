import assert from "node:assert/strict";
import { test } from "node:test";
import { userMessage } from "./user-message";

test("server Korean reasons, including codes and punctuation, survive; code-only errors are translated", () => {
  const message = "미국 주식 60분봉: AAPL은 지원하지 않습니다.";
  assert.equal(userMessage({ payload: { message, error_code: "SERIES_TARGET_UNSUPPORTED" } }, "실패"), message);
  assert.equal(userMessage({ error_code: "DAILY_MA_PERIOD_EXCEEDED" }, "실패"), "일봉 이동평균 기간은 240 이하여야 합니다.");
  assert.equal(userMessage(new Error('전략 YAML: risk.stop_loss 값을 확인하세요.'), "실패"), '전략 YAML: risk.stop_loss 값을 확인하세요.');
  assert.equal(userMessage({ message: "internal: /private/path", error_code: "NEW_UNKNOWN" }, "실패"), "실패");
});
