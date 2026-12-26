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
    payload.broker_code,
    details?.broker_code,
    legacyDetail?.broker_code,
    payload.rsp_cd,
    payload.msg_cd,
    payload.rt_cd,
    details?.rsp_cd,
    details?.msg_cd,
    details?.rt_cd,
    legacyDetail?.rsp_cd,
    legacyDetail?.msg_cd,
    legacyDetail?.rt_cd,
    merged.error_code,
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

/**
 * Canonical HTTP API error. `ApiHttpError` is kept as an alias so existing
 * importers and `instanceof ApiHttpError` checks continue to work.
 */
export class ApiError extends Error {
  constructor(
    public statusCode: number,
    message: string,
    public payload?: ApiErrorPayload,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

export { ApiError as ApiHttpError };

/** 최상위 `error` 객체 안의 사람용 message 만 꺼낸다. */
export function extractNestedErrorMessage(
  payload: ApiErrorPayload | undefined,
): string | undefined {
  const nested = payload?.error;
  const inner = nested && typeof nested === "object" && !Array.isArray(nested)
    ? (nested as Record<string, unknown>).message
    : undefined;
  return typeof inner === "string" && inner.trim() ? inner.trim() : undefined;
}

/** 비어 있지 않은 token 이 있을 때만 헤더에 자격 증명을 붙인다. */
export function withOperatorHeader(
  headers: Record<string, string> | undefined,
  token?: string | null,
  headerName = "Authorization",
  scheme = "Bearer ",
): Record<string, string> {
  const next: Record<string, string> = { ...(headers ?? {}) };
  const trimmed = token?.trim();
  if (trimmed) next[headerName] = `${scheme}${trimmed}`;
  return next;
}

export interface FetchWithTimeoutOptions {
  timeoutMs?: number;
  signal?: AbortSignal | null;
  timeoutMessage?: string;
}

/**
 * `fetch` with a timeout composed with an optional external `AbortSignal`.
 * The timer and external abort listener are always cleaned up.
 */
export async function fetchWithTimeout(
  input: RequestInfo | URL,
  init: RequestInit = {},
  options: FetchWithTimeoutOptions = {},
): Promise<Response> {
  const { timeoutMs = 0, signal: external = null, timeoutMessage = "요청 시간이 초과되었습니다." } = options;
  const controller = new AbortController();
  let timedOut = false;
  const forwardExternalAbort = () => controller.abort();
  if (external) {
    if (external.aborted) controller.abort();
    else external.addEventListener("abort", forwardExternalAbort, { once: true });
  }
  const timer = timeoutMs > 0
    ? setTimeout(() => {
        timedOut = true;
        controller.abort();
      }, timeoutMs)
    : undefined;
  try {
    return await fetch(input, { ...init, signal: controller.signal });
  } catch (cause) {
    if (timedOut && !external?.aborted) {
      throw new Error(timeoutMessage);
    }
    throw cause;
  } finally {
    if (timer !== undefined) clearTimeout(timer);
    external?.removeEventListener("abort", forwardExternalAbort);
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

export function inferApiBase(apiBase: string, defaultPort: number): string {
  if (apiBase) return normalizeApiBase(apiBase);
  if (typeof window === "undefined") return `http://127.0.0.1:${defaultPort}`;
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

export function inferWsBase(apiBase: string, defaultPort: number): string {
  if (apiBase) return normalizeApiBase(apiBase).replace(/^http/, "ws");
  if (typeof window === "undefined") return `ws://127.0.0.1:${defaultPort}`;

  const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
  // 단일 포트 게이트웨이는 같은 origin의 `/api/realtime` 업그레이드를 넘긴다.
  if (process.env.NEXT_PUBLIC_SAME_ORIGIN_WS === "1") {
    return `${protocol}//${window.location.host}`;
  }
  return `${protocol}//${window.location.hostname}:${defaultPort}`;
}

export function getStoredValue(key: string): string | null {
  if (typeof window === "undefined") return null;
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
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
  fallbackMessage: string,
): Promise<string> {
  const raw = await response.text().catch(() => "");
  if (!raw) return fallbackMessage;

  try {
    const parsed = normalizeApiErrorPayload(JSON.parse(raw));
    return apiErrorMessage(parsed, raw, fallbackMessage);
  } catch {
    return raw;
  }
}

export async function parseJsonResponse<T>(
  response: Response,
  {
    fallbackMessage = response.statusText || String(response.status),
    useApiHttpError = false,
  }: {
    fallbackMessage?: string;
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
      fallbackMessage,
    );
    if (useApiHttpError) {
      throw new ApiError(response.status, message, parsed);
    }
    throw new Error(message);
  }
  return response.json();
}
