/**
 * API 클라이언트 공통 설정
 */

import {
  ApiError,
  extractErrorMessage,
  fetchWithTimeout,
  inferApiBase,
  mergeJsonHeaders,
  parseJsonResponse,
  type SharedApiRequestOptions,
} from "@/generated/frontend-shared/api/client-core";

// P2: Frontend 3001 → API Gateway(3097 호스트 게시, 컨테이너 내부 2997)
const API_BASE = process.env.NEXT_PUBLIC_API_URL || "";
const DEFAULT_API_PORT = 3097;
export const USER_ID_STORAGE_KEY = "kis-auth-user-id";

export interface ApiResponse<T> {
  status: "success" | "error";
  data?: T;
  message?: string;
}

export type ApiRequestOptions = SharedApiRequestOptions;

export { ApiError };

async function handleResponse<T>(response: Response): Promise<T> {
  return parseJsonResponse<T>(response, {
    fallbackMessage: `API Error: ${response.status}`,
    useApiHttpError: true,
  });
}

function mergeHeaders(
  includeJsonContentType: boolean,
  options?: ApiRequestOptions,
): HeadersInit {
  const merged = mergeJsonHeaders(options?.headers, {
    userIdStorageKey: USER_ID_STORAGE_KEY,
    includeJsonContentType,
  }) as Record<string, string>;
  return { ...merged, "X-Trade-Mode": "prod" };
}

export async function apiGet<T>(
  path: string,
  options?: ApiRequestOptions,
): Promise<T> {
  const res = await fetch(`${inferApiBase(API_BASE, DEFAULT_API_PORT)}${path}`, {
    headers: mergeHeaders(false, options),
    credentials: "same-origin",
    signal: options?.signal,
  });
  return handleResponse<T>(res);
}

export async function apiPost<T>(
  path: string,
  body?: unknown,
  options?: ApiRequestOptions,
): Promise<T> {
  const res = await fetch(`${inferApiBase(API_BASE, DEFAULT_API_PORT)}${path}`, {
    method: "POST",
    headers: mergeHeaders(Boolean(body), options),
    credentials: "same-origin",
    signal: options?.signal,
    body: body ? JSON.stringify(body) : undefined,
  });
  return handleResponse<T>(res);
}

const MUTATE_TIMEOUT_MS = 20_000;

export type ApiMutateOptions = ApiRequestOptions & { timeoutMs?: number };

/** Operator endpoints also accept JSON on PUT and DELETE. */
export async function apiMutate<T>(path: string, method: "POST" | "PUT" | "DELETE", body: unknown, options?: ApiMutateOptions): Promise<T> {
  const timeoutMs = options?.timeoutMs ?? MUTATE_TIMEOUT_MS;
  const res = await fetchWithTimeout(
    `${inferApiBase(API_BASE, DEFAULT_API_PORT)}${path}`,
    {
      method,
      headers: mergeHeaders(true, options),
      credentials: "same-origin",
      body: JSON.stringify(body),
    },
    {
      timeoutMs,
      signal: options?.signal,
      timeoutMessage: "서버 응답이 지연되고 있습니다. 잠시 후 다시 확인해 주세요.",
    },
  );
  return handleResponse<T>(res);
}

export async function apiDelete<T>(
  path: string,
  options?: ApiRequestOptions,
): Promise<T> {
  const res = await fetch(`${inferApiBase(API_BASE, DEFAULT_API_PORT)}${path}`, {
    method: "DELETE",
    headers: mergeHeaders(false, options),
    credentials: "same-origin",
    signal: options?.signal,
  });
  return handleResponse<T>(res);
}

export async function apiPostForm<T>(path: string, formData: FormData, signal?: AbortSignal): Promise<T> {
  const res = await fetch(`${inferApiBase(API_BASE, DEFAULT_API_PORT)}${path}`, {
    method: "POST",
    headers: mergeHeaders(false),
    credentials: "same-origin",
    body: formData,
    signal,
  });
  return handleResponse<T>(res);
}

export async function apiGetBlob(path: string): Promise<Blob> {
  const res = await fetch(`${inferApiBase(API_BASE, DEFAULT_API_PORT)}${path}`, {
    headers: mergeHeaders(false),
    credentials: "same-origin",
  });
  if (!res.ok) {
    throw new Error(await extractErrorMessage(res, `Download Error: ${res.status}`));
  }
  return res.blob();
}

export { API_BASE };
