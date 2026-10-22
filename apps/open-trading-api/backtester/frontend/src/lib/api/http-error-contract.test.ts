import assert from "node:assert/strict";
import test from "node:test";

import {
  ApiHttpError,
  normalizeApiErrorPayload,
  parseJsonResponse,
} from "../../generated/frontend-shared/api/client-core";

test("표준 message와 legacy detail/error를 같은 공용 파서가 소비한다", () => {
  assert.equal(
    normalizeApiErrorPayload({
      code: "conflict",
      message: "표준 충돌",
      details: { detail: "legacy detail" },
    })?.message,
    "표준 충돌",
  );
  assert.equal(normalizeApiErrorPayload({ detail: "legacy detail" })?.message, "legacy detail");
  assert.equal(normalizeApiErrorPayload({ error: "legacy error" })?.message, "legacy error");
  assert.equal(
    normalizeApiErrorPayload({ detail: { message: "object detail" } })?.message,
    "object detail",
  );
});

test("표준 details 안의 기존 broker code 경로를 보존한다", () => {
  const toss = normalizeApiErrorPayload({
    code: "validation_error",
    message: "broker rejected",
    details: { error_code: "investor-exchange-not-integrated" },
  });
  assert.equal(toss?.error_code, "investor-exchange-not-integrated");
  assert.equal(toss?.broker_code, "investor-exchange-not-integrated");

  const kis = normalizeApiErrorPayload({
    code: "upstream_error",
    message: "KIS rejected",
    details: { msg_cd: "APBK0918", rt_cd: "1" },
  });
  assert.equal(kis?.broker_code, "APBK0918");
});

test("비-2xx 표준 envelope를 ApiHttpError로 전달한다", async () => {
  const response = new Response(
    JSON.stringify({
      code: "validation_error",
      message: "request validation failed",
      details: [{ loc: ["body", "ticker"], msg: "Field required" }],
    }),
    { status: 422, headers: { "Content-Type": "application/json" } },
  );
  await assert.rejects(
    () => parseJsonResponse(response, { useApiHttpError: true }),
    (error: unknown) =>
      error instanceof ApiHttpError &&
      error.statusCode === 422 &&
      error.message === "request validation failed" &&
      Array.isArray(error.payload?.details),
  );
});
