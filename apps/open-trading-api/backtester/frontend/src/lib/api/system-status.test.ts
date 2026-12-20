import assert from "node:assert/strict";
import test from "node:test";
import { ApiError } from "./client";
import { formatOperatorError } from "./system-status";

test("운영 오류는 내부 코드·영어·주소 대신 조치를 안내하고 원문 DTO를 보존한다", () => {
  const payload = { code: "unreviewed_code", message: "failed at http://private/seed", category: "snapshot", resumable: false };
  const cause = new ApiError(503, payload.message, payload);
  assert.equal(formatOperatorError(cause), "요청을 완료하지 못했습니다. 운영자 런북에 따라 서비스 연결 상태와 최근 오류를 점검해 주세요.");
  assert.equal(cause.payload, payload);
  assert.equal(payload.code, "unreviewed_code");
});

test("운영 인증 실패와 만료는 각각 인증 확인·새로고침을 안내한다", () => {
  assert.equal(formatOperatorError(new ApiError(401, "Unauthorized")), "관리 세션 인증에 실패했습니다. 잠시 후 다시 시도하거나 관리 비밀번호를 확인해 주세요.");
  assert.equal(formatOperatorError(new ApiError(410, "Gone")), "조회 기한이 지났습니다. 목록을 새로고침해 주세요.");
});

test("중첩 오류의 재개 가능 여부와 연결 실패를 구분한다", () => {
  const cause = new ApiError(409, "conflict", { error: { code: "revision_changed", message: "revision=2", resumable: true } });
  assert.match(formatOperatorError(cause), /상태가 바뀌어.*다시 시도할 수 있습니다/);
  assert.equal(formatOperatorError(new Error("Failed to fetch http://private")), "요청을 완료하지 못했습니다. 입력값과 연결 상태를 확인한 뒤 다시 시도해 주세요.");
});


test("검증 오류는 재개 불가 안내를 붙이지 않고 운영자 설정 문제는 서버 조치를 전달한다", () => {
  assert.equal(formatOperatorError(new ApiError(400, "invalid", { resumable: false })), "요청 내용이 올바르지 않습니다. 입력값을 확인해 주세요.");
  const message = "운영자 인증이 설정되지 않았습니다. 설명서의 「운영자 토큰」 절을 확인해 주세요.";
  assert.equal(formatOperatorError(new ApiError(503, message, { message })), message);
});
