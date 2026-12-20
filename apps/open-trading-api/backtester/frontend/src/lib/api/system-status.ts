/**
 * Phase-3 system status and operator-control client.
 *
 * Operator bearer values are accepted only as call arguments. Keeping them in
 * module state, browser storage, URLs, or error messages was rejected; the
 * page owns an in-memory React state for the current mount only.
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

const AUTH_SETUP_MESSAGE = "서버 관리 인증 설정이 아직 완료되지 않았어요. 현재 데이터는 그대로 유지됩니다. 관리 설정을 확인한 뒤 다시 시도해 주세요.";

/** Keep diagnostic codes in the DTO; render only user-facing guidance. */
export function formatOperatorError(cause: unknown): string {
  if (!(cause instanceof ApiError)) {
    return "요청을 완료하지 못했어요. 현재 설정은 그대로 유지됩니다. 입력값과 연결 상태를 확인한 뒤 다시 시도해 주세요.";
  }
  const nested = operatorErrorDTO(cause.payload?.error);
  const flattened = operatorErrorDTO(cause.payload);
  const dto = nested ?? flattened;
  if (cause.statusCode === 503 && typeof dto?.message === "string" && /인증이 설정되지 않았습니다/.test(dto.message)) {
    return AUTH_SETUP_MESSAGE;
  }
  const messages: Record<number, string> = {
    400: "요청 내용을 확인할 수 없어요. 현재 설정은 그대로 유지됩니다. 입력값을 확인한 뒤 다시 시도해 주세요.",
    401: "관리 세션 인증에 실패했어요. 현재 설정은 그대로 유지됩니다. 관리 비밀번호를 확인하거나 잠시 후 다시 시도해 주세요.",
    403: "요청 권한이 부족해 작업을 진행하지 못했어요. 현재 설정은 그대로 유지됩니다. 관리 권한을 확인한 뒤 다시 시도해 주세요.",
    404: "요청한 항목을 찾지 못했어요. 현재 설정은 그대로 유지됩니다. 목록을 새로고침한 뒤 다시 시도해 주세요.",
    409: "항목의 상태가 바뀌어 처리하지 못했어요. 현재 설정은 그대로 유지됩니다. 목록을 새로고침한 뒤 다시 시도해 주세요.",
    410: "조회 기한이 지났어요. 현재 설정은 그대로 유지됩니다. 목록을 새로고침한 뒤 다시 시도해 주세요.",
    422: "요청 내용을 처리할 수 없어요. 현재 설정은 그대로 유지됩니다. 입력값을 확인한 뒤 다시 시도해 주세요.",
    429: "요청이 많아 잠시 처리하지 못했어요. 현재 설정은 그대로 유지됩니다. 잠시 후 다시 시도해 주세요.",
  };
  const base = messages[cause.statusCode] ?? "일시적으로 서버 응답을 받지 못했어요. 현재 설정은 그대로 유지됩니다. 잠시 후 다시 시도하거나 새로고침해 주세요.";
  return [base, dto?.resumable === true ? "다시 시도할 수 있습니다." : ""].filter(Boolean).join(" ");
}

/** Diagnostic line for a collapsed "자세히" block; never includes raw server prose. */
export function operatorErrorDetail(cause: unknown): string {
  if (!(cause instanceof ApiError)) return "연결 또는 응답 처리 오류";
  const nested = operatorErrorDTO(cause.payload?.error);
  const flattened = operatorErrorDTO(cause.payload);
  const dto = nested ?? flattened;
  return [`HTTP ${cause.statusCode}`, dto?.code, dto?.category].filter(Boolean).join(" · ");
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
