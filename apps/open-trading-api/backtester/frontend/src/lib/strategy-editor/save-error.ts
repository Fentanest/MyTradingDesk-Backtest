import { ApiError } from "@/lib/api/client";
import { userMessage } from "@/lib/api/user-message";

export const STRATEGY_SAVE_CONFLICT_MESSAGE =
  "다른 곳에서 바뀌었거나 같은 이름의 전략이 있습니다. 새 저장 이름으로 저장하거나 다시 불러오세요.";
export const STRATEGY_SAVE_FALLBACK_MESSAGE =
  "저장하지 못했습니다. 연결을 확인한 뒤 다시 시도해 주세요.";

function detailText(value: unknown): string {
  if (typeof value === "string") return value.trim();
  if (value && typeof value === "object") {
    const record = value as Record<string, unknown>;
    for (const key of ["message", "detail", "error"]) {
      const nested = detailText(record[key]);
      if (nested) return nested;
    }
  }
  return "";
}

function koreanDetail(cause: ApiError): string {
  const payload = cause.payload as Record<string, unknown> | undefined;
  for (const candidate of [
    payload?.message,
    payload?.detail,
    payload?.error,
    cause.message,
    payload?.details,
  ]) {
    const text = detailText(candidate);
    if (text && /[가-힣]/.test(text)) return text;
  }
  return "";
}

/**
 * 전략 저장 실패 문구. 서버가 돌려준 한국어 사유(400/403/409/422/502 등)를 일반 연결 오류로
 * 덮지 않고, 실제 연결·네트워크 실패일 때만 연결 확인 안내를 쓴다.
 */
export function strategySaveErrorMessage(error: unknown, fallback: string = STRATEGY_SAVE_FALLBACK_MESSAGE): string {
  if (error instanceof ApiError) {
    const detail = koreanDetail(error);
    if (error.statusCode === 409) return detail || STRATEGY_SAVE_CONFLICT_MESSAGE;
    if (detail) return detail;
    return userMessage(error, fallback) || fallback;
  }
  return userMessage(error, fallback) || fallback;
}
