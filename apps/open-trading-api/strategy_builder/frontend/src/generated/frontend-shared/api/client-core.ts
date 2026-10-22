export const DEFAULT_API_BASE = "http://127.0.0.1:3097";
export const TRADE_MODE_STORAGE_KEY = "kis-auth-mode";
export const USER_ID_STORAGE_KEY = "kis-auth-user-id";

export interface SharedApiRequestOptions {
  headers?: Record<string, string>;
  signal?: AbortSignal;
}

export interface ApiErrorPayload {
  code?: string;
  status?: string;
  message?: string;
  details?: unknown;
  detail?: unknown;
  error?: unknown;
  error_code?: string;
  broker_code?: string;
  retryable?: boolean;
  hint?: string;
  trace_id?: string;
  upstream_status?: string;
  [key: string]: unknown;
}

function asErrorRecord(value: unknown): Record<string, unknown> | undefined {
  if (!value || typeof value !== "object" || Array.isArray(value)) return undefined;
  return value as Record<string, unknown>;
}

function firstErrorString(...values: unknown[]): string | undefined {
  for (const value of values) {
    if (typeof value === "string" && value.trim()) return value.trim();
  }
  return undefined;
}

/**
 * Track 12 compatibility boundary. Standard envelope fields stay authoritative,
 * while legacy detail/error objects and broker codes are lifted for callers
 * during the one-stage migration.
 */
export function normalizeApiErrorPayload(value: unknown): ApiErrorPayload | undefined {
  const payload = asErrorRecord(value);
  if (!payload) return undefined;
  const details = asErrorRecord(payload.details);
  const legacyDetail = asErrorRecord(payload.detail);
  const merged = {
    ...(details ?? {}),
    ...(legacyDetail ?? {}),
    ...payload,
  } as ApiErrorPayload;
  merged.message = firstErrorString(
    payload.message,
    payload.detail,
    payload.error,
    details?.message,
    details?.detail,
    details?.error,
    legacyDetail?.message,
    legacyDetail?.detail,
    legacyDetail?.error,
  );
  merged.error_code = firstErrorString(
    payload.error_code,
    details?.error_code,
    legacyDetail?.error_code,
  );
  merged.broker_code = firstErrorString(
    merged.error_code,
    payload.rsp_cd,
    payload.msg_cd,
    payload.rt_cd,
    details?.rsp_cd,
    details?.msg_cd,
    details?.rt_cd,
    legacyDetail?.rsp_cd,
    legacyDetail?.msg_cd,
    legacyDetail?.rt_cd,
  );
  return merged;
}

export function apiErrorMessage(
  payload: ApiErrorPayload | undefined,
  raw: string,
  fallback: string,
): string {
  return payload?.message || raw || fallback;
}

export class ApiHttpError extends Error {
  constructor(
    public statusCode: number,
    message: string,
    public payload?: ApiErrorPayload,
  ) {
    super(message);
    this.name = "ApiHttpError";
  }
}

function normalizeApiBase(apiBase: string): string {
  return apiBase.replace(/\/+$/, "");
}

function inferBrowserApiBase(): string {
  // 브라우저에서는 origin 상대경로다. 게이트웨이가 `/api/` 를 API Gateway 로
  // 넘기므로 앱의 basePath 와 무관하게 한 곳으로 모인다 — basePath 를
  // 붙이면 오히려 `/builder/api/...` 로 어긋난다.
  return "";
}

export function inferApiBase(apiBase: string): string {
  if (apiBase) return normalizeApiBase(apiBase);
  if (typeof window === "undefined") return DEFAULT_API_BASE;
  return inferBrowserApiBase();
}

export function resolveApiUrl(apiBase: string, path: string): string {
  if (apiBase) {
    return `${normalizeApiBase(apiBase)}${path}`;
  }
  if (typeof window === "undefined") {
    return path;
  }
  return `${inferBrowserApiBase()}${path}`;
}

export function inferWsBase(apiBase: string): string {
  if (apiBase) return normalizeApiBase(apiBase).replace(/^http/, "ws");
  if (typeof window === "undefined") return "ws://127.0.0.1:3097";

  const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
  // 단일 포트 게이트웨이 뒤에서는 3097(127.0.0.1 에만 게시)을 브라우저가 직접 쓰지 않는다. 같은
  // origin(`/api/realtime`)으로 붙어야 하고, nginx 가 업그레이드를 넘긴다.
  // 게이트웨이를 안 거치는 개발 실행은 종전대로 3097(호스트 게시 포트) 직결이다.
  if (process.env.NEXT_PUBLIC_SAME_ORIGIN_WS === "1") {
    return `${protocol}//${window.location.host}`;
  }
  return `${protocol}//${window.location.hostname}:3097`;
}

export function getStoredValue(key: string): string | null {
  if (typeof window === "undefined") return null;
  return window.localStorage.getItem(key);
}

export function withTradeModeHeaders(
  headers: Record<string, string> = {},
  { userIdStorageKey = USER_ID_STORAGE_KEY }: { userIdStorageKey?: string } = {},
): HeadersInit {
  const tradeMode = getStoredValue(TRADE_MODE_STORAGE_KEY);
  const userId = getStoredValue(userIdStorageKey);
  const nextHeaders: Record<string, string> = { ...headers };
  if (tradeMode) {
    nextHeaders["X-Trade-Mode"] = tradeMode;
  }
  if (userId) {
    nextHeaders["X-User-Id"] = userId;
  }
  return nextHeaders;
}

export function mergeJsonHeaders(
  headers?: Record<string, string>,
  {
    userIdStorageKey = USER_ID_STORAGE_KEY,
    includeJsonContentType = true,
  }: {
    userIdStorageKey?: string;
    includeJsonContentType?: boolean;
  } = {},
): HeadersInit {
  return withTradeModeHeaders(
    {
      ...(includeJsonContentType ? { "Content-Type": "application/json" } : {}),
      ...(headers || {}),
    },
    { userIdStorageKey },
  );
}

export async function extractErrorMessage(
  response: Response,
  fallbackPrefix = "API Error",
): Promise<string> {
  const raw = await response.text().catch(() => "");
  if (!raw) return `${fallbackPrefix}: ${response.status}`;

  try {
    const parsed = normalizeApiErrorPayload(JSON.parse(raw));
    return apiErrorMessage(parsed, raw, `${fallbackPrefix}: ${response.status}`);
  } catch {
    return raw;
  }
}

export async function parseJsonResponse<T>(
  response: Response,
  {
    fallbackPrefix = "API Error",
    useApiHttpError = false,
  }: {
    fallbackPrefix?: string;
    useApiHttpError?: boolean;
  } = {},
): Promise<T> {
  if (!response.ok) {
    const raw = await response.text().catch(() => "");
    let parsed: ApiErrorPayload | undefined;
    if (raw) {
      try {
        parsed = normalizeApiErrorPayload(JSON.parse(raw));
      } catch {
        parsed = undefined;
      }
    }
    const message = apiErrorMessage(
      parsed,
      raw,
      `${fallbackPrefix}: ${response.status}`,
    );
    if (useApiHttpError) {
      throw new ApiHttpError(response.status, message, parsed);
    }
    throw new Error(message);
  }
  return response.json();
}
