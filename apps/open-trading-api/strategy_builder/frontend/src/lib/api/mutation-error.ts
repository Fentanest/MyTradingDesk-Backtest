import { ApiError, normalizeApiErrorPayload } from "./client";

export interface MutationErrorLike {
  status?: string;
  code?: string;
  message?: string;
  error_code?: string;
  broker_code?: string;
  details?: unknown;
  retryable?: boolean;
  hint?: string;
  trace_id?: string;
  upstream_status?: string;
  success?: boolean;
}

function asMutationErrorLike(value: unknown): MutationErrorLike | null {
  if (!value) {
    return null;
  }
  if (value instanceof ApiError) {
    return {
      ...(value.payload ?? {}),
      message: value.payload?.message || value.message,
    };
  }
  if (typeof value === "object") {
    return normalizeApiErrorPayload(value) as MutationErrorLike;
  }
  return null;
}

const TOSS_SOR_ERROR_CODE = "investor-exchange-not-integrated";
const TOSS_SOR_ERROR_MESSAGE =
  "토스 계좌의 투자자지시 거래소를 통합(SOR)으로 설정해야 주문할 수 있습니다.";

function mutationBaseMessage(
  payload: MutationErrorLike,
  fallback: string,
): string {
  const errorCode =
    payload.error_code?.trim() ||
    payload.broker_code?.trim() ||
    payload.code?.trim() ||
    "";
  const rawMessage = payload.message?.trim() || "";
  // 토스 공식 주문·정정 422 계약. 게이트웨이가 원 broker code를 message에
  // 포함하거나 error_code로 보존하는 두 형태 모두 사용자 문구로 번역한다.
  if (
    errorCode === TOSS_SOR_ERROR_CODE ||
    rawMessage.includes(TOSS_SOR_ERROR_CODE)
  ) {
    return TOSS_SOR_ERROR_MESSAGE;
  }
  return rawMessage || fallback;
}

export function formatMutationErrorMessage(
  value: unknown,
  fallback: string,
): string {
  const payload = asMutationErrorLike(value);
  if (!payload) {
    if (value instanceof Error && value.message.trim()) {
      return value.message.trim();
    }
    return fallback;
  }

  const baseMessage = mutationBaseMessage(payload, fallback);
  const lines = [baseMessage];

  if (
    payload.hint &&
    payload.hint.trim() &&
    payload.hint.trim() !== baseMessage
  ) {
    lines.push(`안내: ${payload.hint.trim()}`);
  }
  if (typeof payload.retryable === "boolean") {
    lines.push(`재시도 가능: ${payload.retryable ? "예" : "아니오"}`);
  }
  const displayCode =
    payload.error_code?.trim() ||
    payload.broker_code?.trim() ||
    payload.code?.trim();
  if (displayCode) {
    lines.push(`오류 코드: ${displayCode}`);
  }
  if (payload.upstream_status && payload.upstream_status.trim()) {
    lines.push(`Upstream HTTP: ${payload.upstream_status.trim()}`);
  }
  if (payload.trace_id && payload.trace_id.trim()) {
    lines.push(`추적 ID: ${payload.trace_id.trim()}`);
  }

  return lines.join("\n");
}
