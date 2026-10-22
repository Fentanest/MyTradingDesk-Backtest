/**
 * API 클라이언트 공통 설정
 */

import {
  ApiHttpError,
  type ApiErrorPayload,
  extractErrorMessage,
  getStoredValue,
  inferApiBase,
  inferWsBase,
  mergeJsonHeaders,
  parseJsonResponse,
  resolveApiUrl,
  type SharedApiRequestOptions,
} from "@/generated/frontend-shared/api/client-core";

// P2: Frontend 3001 → API Gateway(3097 호스트 게시, 컨테이너 내부 2997)
const API_BASE = process.env.NEXT_PUBLIC_API_URL || "";
export const TRADE_MODE_STORAGE_KEY = "kis-auth-mode";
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
    return await parseJsonResponse<T>(response, { useApiHttpError: true });
  } catch (error) {
    if (error instanceof ApiHttpError) {
      throw new ApiError(error.statusCode, error.message, error.payload);
    }
    throw error;
  }
}

export function buildApiUrl(path: string): string {
  return resolveApiUrl(API_BASE, path);
}

export function getStoredTradeMode(): string | null {
  return getStoredValue(TRADE_MODE_STORAGE_KEY);
}

export function getStoredUserId(): string | null {
  return getStoredValue(USER_ID_STORAGE_KEY);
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
  const res = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    headers: mergeHeaders(false, options),
    signal: options?.signal,
  });
  return handleResponse<T>(res);
}

export async function apiPost<T>(
  path: string,
  body?: unknown,
  options?: ApiRequestOptions,
): Promise<T> {
  const res = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    method: "POST",
    headers: mergeHeaders(Boolean(body), options),
    signal: options?.signal,
    body: body ? JSON.stringify(body) : undefined,
  });
  return handleResponse<T>(res);
}

export async function apiDelete<T>(
  path: string,
  options?: ApiRequestOptions,
): Promise<T> {
  const res = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    method: "DELETE",
    headers: mergeHeaders(false, options),
    signal: options?.signal,
  });
  return handleResponse<T>(res);
}

export async function apiPostForm<T>(path: string, formData: FormData): Promise<T> {
  const res = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    method: "POST",
    headers: mergeHeaders(false),
    body: formData,
  });
  return handleResponse<T>(res);
}

export async function apiGetBlob(path: string): Promise<Blob> {
  const res = await fetch(`${inferApiBase(API_BASE)}${path}`, {
    headers: mergeHeaders(false),
  });
  if (!res.ok) {
    throw new Error(await extractErrorMessage(res, "Download Error"));
  }
  return res.blob();
}

export function getWsBase(): string {
  return inferWsBase(API_BASE);
}

export { API_BASE };
