import assert from "node:assert/strict";
import test from "node:test";
import { ApiError } from "./client";
import { formatOperatorError, operatorErrorDetail } from "./system-status";

const FORBIDDEN = ["운영자", "런북", "SLA", "req/s", "후보 검사", "비 SLA"];

test("오류 안내는 무슨 일·영향·다음 행동 3요소로 안내하고 원문 DTO를 보존한다", () => {
  const payload = { code: "unreviewed_code", message: "failed at http://private/seed", category: "snapshot", resumable: false };
  const cause = new ApiError(503, payload.message, payload);
  const message = formatOperatorError(cause);
  assert.equal(message, "일시적으로 서버 응답을 받지 못했어요. 현재 설정은 그대로 유지됩니다. 잠시 후 다시 시도하거나 새로고침해 주세요.");
  assert.equal(message.split(".").filter(Boolean).length, 3);
  assert.equal(cause.payload, payload);
  assert.equal(payload.code, "unreviewed_code");
  assert.equal(operatorErrorDetail(cause), "HTTP 503 · unreviewed_code · snapshot");
});

test("인증·만료·권한 실패는 각각 인증 확인·새로고침·권한을 안내한다", () => {
  assert.equal(formatOperatorError(new ApiError(401, "Unauthorized")), "관리 세션 인증에 실패했어요. 현재 설정은 그대로 유지됩니다. 관리 비밀번호를 확인하거나 잠시 후 다시 시도해 주세요.");
  assert.equal(formatOperatorError(new ApiError(403, "Forbidden")), "요청 권한이 부족해 작업을 진행하지 못했어요. 현재 설정은 그대로 유지됩니다. 관리 권한을 확인한 뒤 다시 시도해 주세요.");
  assert.equal(formatOperatorError(new ApiError(410, "Gone")), "조회 기한이 지났어요. 현재 설정은 그대로 유지됩니다. 목록을 새로고침한 뒤 다시 시도해 주세요.");
});

test("중첩 오류의 재개 가능 여부와 연결 실패를 구분한다", () => {
  const cause = new ApiError(409, "conflict", { error: { code: "revision_changed", message: "revision=2", resumable: true } });
  assert.match(formatOperatorError(cause), /상태가 바뀌어.*다시 시도할 수 있습니다/);
  assert.equal(formatOperatorError(new Error("Failed to fetch http://private")), "요청을 완료하지 못했어요. 현재 설정은 그대로 유지됩니다. 입력값과 연결 상태를 확인한 뒤 다시 시도해 주세요.");
});

test("검증 오류는 재개 불가 안내를 붙이지 않고 503 인증 설정 문제는 서버 원문 대신 안전한 안내로 바꾼다", () => {
  assert.equal(formatOperatorError(new ApiError(400, "invalid", { resumable: false })), "요청 내용을 확인할 수 없어요. 현재 설정은 그대로 유지됩니다. 입력값을 확인한 뒤 다시 시도해 주세요.");
  const raw = "운영자 인증이 설정되지 않았습니다. 설명서의 「운영자 토큰」 절을 확인해 주세요.";
  const cause = new ApiError(503, raw, { message: raw });
  const message = formatOperatorError(cause);
  assert.equal(message, "서버 관리 인증 설정이 아직 완료되지 않았어요. 현재 데이터는 그대로 유지됩니다. 관리 설정을 확인한 뒤 다시 시도해 주세요.");
  assert.equal(cause.payload?.message, raw, "원본 DTO는 변형하지 않는다");
  for (const word of ["운영자", "런북"]) assert.ok(!message.includes(word));
});

test("formatOperatorError 출력에는 금지어가 없다", () => {
  for (const status of [0, 400, 401, 403, 404, 409, 410, 422, 429, 500, 502, 503, 504]) {
    const message = status === 0
      ? formatOperatorError(new Error("network"))
      : formatOperatorError(new ApiError(status, "x", { message: status === 503 ? "운영자 인증이 설정되지 않았습니다." : "x", resumable: true }));
    for (const word of FORBIDDEN) assert.ok(!message.includes(word), `${status}: ${word}`);
  }
});
