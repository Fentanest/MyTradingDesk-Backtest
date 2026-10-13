/**
 * Phase-3 system status and operator-control client.
 *
 * Operator bearer values are accepted only as call arguments. Keeping them in
 * module state, localStorage, sessionStorage, URLs, or error messages was
 * rejected; the page owns an in-memory React state for the current mount only.
 */

import { ApiError, apiPost, type ApiRequestOptions } from "./client";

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

/** Render only the reviewed E-CTL error DTO fields; never echo a raw response. */
export function formatOperatorError(cause: unknown): string {
  if (!(cause instanceof ApiError)) {
    return cause instanceof Error ? cause.message : "요청을 완료하지 못했습니다.";
  }
  const nested = operatorErrorDTO(cause.payload?.error);
  const flattened = operatorErrorDTO(cause.payload);
  const dto = nested ?? flattened;
  if (!dto || (!dto.code && !dto.category && !dto.message)) {
    return cause.payload?.message || `운영 요청 실패 (HTTP ${cause.statusCode})`;
  }
  const coordinates = [dto.code, dto.category].filter(Boolean).join(" / ");
  return [
    coordinates ? `[${coordinates}]` : "",
    dto.message || "E-CTL 요청을 완료하지 못했습니다.",
    dto.resumable === undefined ? "" : dto.resumable ? "· 재개 가능" : "· 재개 불가",
  ].filter(Boolean).join(" ");
}

function operatorOptions(token: string): ApiRequestOptions {
  return { headers: { Authorization: `Bearer ${token}` } };
}


export function issueOperatorChallenge(
  token: string,
  binding: OperatorBinding,
): Promise<OperatorChallenge> {
  return apiPost<OperatorChallenge>(
    "/api/system/ops/challenges",
    binding,
    operatorOptions(token),
  );
}
