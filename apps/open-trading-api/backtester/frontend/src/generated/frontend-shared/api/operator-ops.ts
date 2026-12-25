/**
 * Pure operator-control DTOs and error extraction shared by WTS and BT.
 *
 * Credential/header assembly intentionally stays in each app: WTS relies on
 * its HttpOnly login session while BT owns its operator-session client.
 */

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

export type OperatorErrorDTO = {
  code?: string;
  category?: string;
  message?: string;
  resumable?: boolean;
};

function record(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

/** Extract the diagnostic operator error DTO without leaking arbitrary fields. */
export function operatorErrorDTO(value: unknown): OperatorErrorDTO | null {
  const source = record(value);
  if (!source) return null;
  return {
    code: typeof source.code === "string" ? source.code : undefined,
    category: typeof source.category === "string" ? source.category : undefined,
    message: typeof source.message === "string" ? source.message : undefined,
    resumable: typeof source.resumable === "boolean" ? source.resumable : undefined,
  };
}

/** Nested `payload.error` wins over the flattened payload at the same level. */
export function extractOperatorErrorDTO(payload: unknown): OperatorErrorDTO | null {
  const source = record(payload);
  if (!source) return null;
  return operatorErrorDTO(source.error) ?? operatorErrorDTO(source);
}
