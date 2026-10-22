/**
 * API Client for P1 Strategy Builder
 */

import {
  ApiHttpError,
  type ApiErrorPayload,
  getStoredValue,
  inferApiBase,
  inferWsBase,
  mergeJsonHeaders,
  normalizeApiErrorPayload,
  parseJsonResponse,
  resolveApiUrl,
  withTradeModeHeaders,
  type SharedApiRequestOptions,
} from "@/generated/frontend-shared/api/client-core";
import type {
  ExecutionAccountProfile,
  ExecutionBrokerProvider,
} from "@/types/execution";
import {
  normalizeExecutionBrokerProvider,
} from "@/types/execution";

// P1: Frontend 3000 → API Gateway(3097 호스트 게시, 컨테이너 내부 2997)
const API_BASE = process.env.NEXT_PUBLIC_API_URL || "";
export const TRADE_MODE_STORAGE_KEY = "kis-auth-mode";
export const USER_ID_STORAGE_KEY = "kis-auth-user-id";
export const REALTIME_USER_ID_STORAGE_KEY = "kis-realtime-user-id";
export const EXECUTION_BROKER_STORAGE_KEY = "execution-broker-provider";
export const EXECUTION_PROFILE_STORAGE_KEY = "execution-account-profile";

export function buildApiUrl(path: string): string {
  return resolveApiUrl(API_BASE, path);
}

export interface ApiResponse<T> {
  status: "success" | "error";
  data?: T;
  message?: string;
  logs?: LogEntry[];
}

export interface LogEntry {
  type: "info" | "success" | "error" | "warning";
  message: string;
  timestamp: string;
}

export type ApiRequestOptions = SharedApiRequestOptions;

class ApiError extends Error {
  public statusCode: number;
  public payload?: ApiErrorPayload;

  constructor(statusCode: number, message: string, payload?: ApiErrorPayload) {
    super(message);
    this.name = "ApiError";
    this.statusCode = statusCode;
    this.payload = payload;
  }
}

export function getStoredTradeMode(): string | null {
  return "prod";
}

export function getStoredUserId(): string | null {
  return getStoredValue(USER_ID_STORAGE_KEY);
}

export function getStoredRealtimeUserId(): string | null {
  return getStoredValue(REALTIME_USER_ID_STORAGE_KEY);
}

export function getStoredExecutionBroker(): ExecutionBrokerProvider {
  const stored = getStoredValue(EXECUTION_BROKER_STORAGE_KEY);
  // 저장값이 아예 없는 첫 방문만 승인된 UI 기본값 KIS를 적용한다. 손상·미지 문자열은
  // normalize 단계에서 예외로 닫혀 요청 헤더가 몰래 KIS가 되지 않는다.
  if (stored == null || stored.trim() === "") return "kis";
  return normalizeExecutionBrokerProvider(stored);
}

export function getStoredExecutionProfile(): ExecutionAccountProfile {
  return "prod";
}

function withTradeMode(headers: Record<string, string> = {}): Record<string, string> {
  return {
    ...(withTradeModeHeaders(headers, {
      userIdStorageKey: USER_ID_STORAGE_KEY,
    }) as Record<string, string>),
    "X-Trade-Mode": "prod",
  };
}

function withExecutionHeaders(
  headers: Record<string, string> = {},
): Record<string, string> {
  if (headers["X-Execution-Profile"] && headers["X-Execution-Profile"] !== "prod") throw new Error("실행 프로필은 prod만 지원합니다");
  return {
    ...headers,
    "X-Execution-Broker": headers["X-Execution-Broker"] ? normalizeExecutionBrokerProvider(headers["X-Execution-Broker"]) : getStoredExecutionBroker(),
    "X-Execution-Profile": headers["X-Execution-Profile"] || getStoredExecutionProfile(),
  };
}

function mergeHeaders(options?: ApiRequestOptions): HeadersInit {
  const merged = mergeJsonHeaders(options?.headers, {
    userIdStorageKey: USER_ID_STORAGE_KEY,
  }) as Record<string, string>;
  return withExecutionHeaders({
    ...merged,
    "X-Trade-Mode": "prod",
  });
}

async function handleResponse<T>(response: Response): Promise<T> {
  try {
    return await parseJsonResponse<T>(response, { useApiHttpError: true });
  } catch (error) {
    if (error instanceof ApiHttpError) {
      throw new ApiError(error.statusCode, error.message, error.payload);
    }
    throw error;
  }
}

/** N16 consumes raw response bytes before its evidence decoder. This helper
 * reuses normal GET headers, cancellation and HTTP errors; apiGet stays intact. */
export async function apiGetResponse(path: string, options?: ApiRequestOptions): Promise<Response> {
  const response = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    method: "GET", headers: mergeHeaders(options), signal: options?.signal,
  });
  if (!response.ok) await handleResponse<never>(response);
  return response;
}

export async function apiGet<T>(
  path: string,
  options?: ApiRequestOptions,
): Promise<T> {
  const response = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    method: "GET",
    headers: mergeHeaders(options),
    signal: options?.signal,
  });
  return handleResponse<T>(response);
}

type SharedExecutionRead = {
  expiresAt: number;
  promise: Promise<unknown>;
};

const sharedExecutionReads = new Map<string, SharedExecutionRead>();

function executionReadKey(path: string): string {
  return [
    getStoredUserId() ?? "",
    getStoredTradeMode() ?? "",
    getStoredExecutionBroker(),
    getStoredExecutionProfile(),
    path,
  ].join("|");
}

/**
 * Shared account/order cache and singleflight boundary for simultaneously
 * mounted KR/US desk consumers. Failures are evicted immediately; broker,
 * profile and user are part of the key so account data cannot cross scopes.
 */
export function apiGetSharedExecution<T>(
  path: string,
  ttlMs: number,
): Promise<T> {
  const key = executionReadKey(path);
  const now = Date.now();
  const hit = sharedExecutionReads.get(key);
  if (hit && now < hit.expiresAt) {
    return hit.promise as Promise<T>;
  }
  const promise = apiGet<T>(path).catch((error) => {
    if (sharedExecutionReads.get(key)?.promise === promise) {
      sharedExecutionReads.delete(key);
    }
    throw error;
  });
  sharedExecutionReads.set(key, {
    expiresAt: now + Math.max(0, ttlMs),
    promise,
  });
  return promise;
}

export function clearSharedExecutionReads(): void {
  sharedExecutionReads.clear();
}

export async function apiPost<T>(
  path: string,
  body?: unknown,
  options?: ApiRequestOptions,
): Promise<T> {
  const response = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    method: "POST",
    headers: mergeHeaders(options),
    body: body ? JSON.stringify(body) : undefined,
    signal: options?.signal,
  });
  const result = await handleResponse<T>(response);
  if (path.includes("/order/") || path.endsWith("/account/clear-cache")) {
    clearSharedExecutionReads();
  }
  return result;
}

export async function apiPut<T>(
  path: string,
  body?: unknown,
  options?: ApiRequestOptions,
): Promise<T> {
  const response = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    method: "PUT",
    headers: mergeHeaders(options),
    body: body ? JSON.stringify(body) : undefined,
    signal: options?.signal,
  });
  return handleResponse<T>(response);
}

export async function apiPatch<T>(
  path: string,
  body?: unknown,
  options?: ApiRequestOptions,
): Promise<T> {
  const response = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    method: "PATCH",
    headers: mergeHeaders(options),
    body: body ? JSON.stringify(body) : undefined,
    signal: options?.signal,
  });
  return handleResponse<T>(response);
}

export async function apiDeleteWithBody<T>(
  path: string,
  body: unknown,
  options?: ApiRequestOptions,
): Promise<T> {
  const response = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    method: "DELETE",
    headers: mergeHeaders(options),
    body: JSON.stringify(body),
    signal: options?.signal,
  });
  return handleResponse<T>(response);
}

export async function apiDelete<T>(
  path: string,
  options?: ApiRequestOptions,
): Promise<T> {
  const response = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    method: "DELETE",
    headers: mergeHeaders(options),
    signal: options?.signal,
  });
  return handleResponse<T>(response);
}

/**
 * WebSocket base URL 반환.
 * - NEXT_PUBLIC_API_URL 설정 시: http→ws 변환 (dev/prod 자동 대응)
 * - 미설정 시: 현재 접속한 host의 3097 포트(호스트 게시 포트)를 API Gateway 로 간주
 *
 * ⚠️ 로컬 개발 시 .env.local에 설정 가능:
 *    NEXT_PUBLIC_API_URL=http://localhost:3097
 */
export function getWsBase(): string {
  return inferWsBase(API_BASE);
}

export { ApiError };
export { normalizeApiErrorPayload };
export type { ApiErrorPayload };
