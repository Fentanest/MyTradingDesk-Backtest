/**
 * API 클라이언트 공통 설정
 */

import {
  ApiHttpError,
  type ApiErrorPayload,
  extractErrorMessage,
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

export class ApiError extends Error {
  public statusCode: number;
  public payload?: ApiErrorPayload;

  constructor(statusCode: number, message: string, payload?: ApiErrorPayload) {
    super(message);
    this.name = "ApiError";
    this.statusCode = statusCode;
    this.payload = payload;
  }
}

async function handleResponse<T>(response: Response): Promise<T> {
  try {
    return await parseJsonResponse<T>(response, {
      fallbackMessage: `API Error: ${response.status}`,
      useApiHttpError: true,
    });
  } catch (error) {
    if (error instanceof ApiHttpError) {
      throw new ApiError(error.statusCode, error.message, error.payload);
    }
    throw error;
  }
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

/** Operator endpoints also accept JSON on PUT and DELETE. */
export async function apiMutate<T>(path: string, method: "POST" | "PUT" | "DELETE", body: unknown, options?: ApiRequestOptions): Promise<T> {
  const res = await fetch(`${inferApiBase(API_BASE, DEFAULT_API_PORT)}${path}`, {
    method, headers: mergeHeaders(true, options), credentials: "same-origin", signal: options?.signal,
    body: JSON.stringify(body),
  });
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
