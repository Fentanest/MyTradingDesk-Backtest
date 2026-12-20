/**
 * Phase-3 system status and operator-control client.
 *
 * Operator bearer values are accepted only as call arguments. Keeping them in
 * module state, localStorage, sessionStorage, URLs, or error messages was
 * rejected; the page owns an in-memory React state for the current mount only.
 */

import { ApiError, apiPost, type ApiRequestOptions } from "./client";
import { opsAuthHeaders, withOpsSession } from "./ops-session";

export type OperatorScope = {
  all?: boolean;
  asset?: string;
  symbol?: string;
  request_id?: string;
  coordinate_ref?: string;
};


export type OperatorBinding = {
  operation_class: string;
  scope: OperatorScope;
  idempotency_key: string;
};

export type OperatorChallenge = {
  challenge_id: string;
  expires_at: string;
  ttl_seconds: number;
};


type OperatorErrorDTO = {
  code?: string;
  category?: string;
  message?: string;
  resumable?: boolean;
};

function operatorErrorDTO(value: unknown): OperatorErrorDTO | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  return {
    code: typeof record.code === "string" ? record.code : undefined,
    category: typeof record.category === "string" ? record.category : undefined,
    message: typeof record.message === "string" ? record.message : undefined,
    resumable: typeof record.resumable === "boolean" ? record.resumable : undefined,
  };
}

/** Keep diagnostic codes in the DTO; render only user-facing guidance. */
export function formatOperatorError(cause: unknown): string {
  if (!(cause instanceof ApiError)) {
    return "요청을 완료하지 못했습니다. 입력값과 연결 상태를 확인한 뒤 다시 시도해 주세요.";
  }
  const nested = operatorErrorDTO(cause.payload?.error);
  const flattened = operatorErrorDTO(cause.payload);
  const dto = nested ?? flattened;
  const messages: Record<number, string> = {
    400: "요청 내용이 올바르지 않습니다. 입력값을 확인해 주세요.",
    401: "관리 세션 인증에 실패했습니다. 잠시 후 다시 시도하거나 관리 비밀번호를 확인해 주세요.",
    403: "요청 권한이 없습니다. 운영자 권한을 확인해 주세요.",
    404: "요청한 항목을 찾을 수 없습니다. 목록을 새로고침해 주세요.",
    409: "항목의 상태가 바뀌어 처리하지 못했습니다. 목록을 새로고침해 주세요.",
    410: "조회 기한이 지났습니다. 목록을 새로고침해 주세요.",
    422: "요청 내용이 올바르지 않습니다. 입력값을 확인해 주세요.",
    429: "요청이 많아 처리하지 못했습니다. 잠시 후 다시 시도해 주세요.",
  };
  return [
    (cause.statusCode === 503 && dto?.message?.startsWith("운영자 인증이 설정되지 않았습니다.") ? dto.message : messages[cause.statusCode]) ?? "요청을 완료하지 못했습니다. 운영자 런북에 따라 서비스 연결 상태와 최근 오류를 점검해 주세요.",
    dto?.resumable === true ? "다시 시도할 수 있습니다." : "",
  ].filter(Boolean).join(" ");
}

function operatorOptions(token: string): ApiRequestOptions {
  return { headers: opsAuthHeaders(token) };
}


export function issueOperatorChallenge(
  token: string = "",
  binding: OperatorBinding,
): Promise<OperatorChallenge> {
  return withOpsSession(
    () => apiPost<OperatorChallenge>("/api/system/ops/challenges", binding, operatorOptions(token)),
    token,
  );
}
