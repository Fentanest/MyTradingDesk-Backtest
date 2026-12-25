/**
 * Wave 3: same-origin HttpOnly operator session client.
 *
 * The browser never stores operator secrets. `mtd_ops_session` is an HttpOnly
 * cookie owned by the API gateway and every operating mutation carries the
 * `X-MTD-CSRF: 1` header. Only callers that still pass an explicit bearer
 * (legacy unit tests / CLI-like callers) get an Authorization header.
 */
import { ApiError, apiGet, apiPost, type ApiRequestOptions } from "./client";

export const OPS_CSRF_HEADER = "X-MTD-CSRF";
export const OPS_CSRF_VALUE = "1";

export type OpsSessionMode = "local_auto" | "password_required";
export type OpsSessionState = {
  authenticated: boolean;
  mode: OpsSessionMode;
  expires_at?: string;
};

const OPS_SESSION_PATH = "/api/system/ops-session";

let cachedSession: OpsSessionState | null = null;
let inFlight: Promise<OpsSessionState> | null = null;
let inFlightPrompt: Promise<boolean> | null = null;
let passwordPrompt: (() => Promise<boolean>) | null = null;

function sessionIsUsable(session: OpsSessionState | null): session is OpsSessionState {
  if (!session || !session.authenticated) return false;
  if (!session.expires_at) return true;
  const expiresAt = Date.parse(session.expires_at);
  return Number.isFinite(expiresAt) && expiresAt > Date.now();
}

/** Always carries the same-origin CSRF marker; bearer only when explicitly supplied. */
export function opsAuthHeaders(token?: string): Record<string, string> {
  const headers: Record<string, string> = { [OPS_CSRF_HEADER]: OPS_CSRF_VALUE };
  const trimmed = token?.trim();
  if (trimmed) headers.Authorization = `Bearer ${trimmed}`;
  return headers;
}

/** Shared operator request options: CSRF headers (and legacy bearer) plus an optional abort signal. */
export function opsRequestOptions(token?: string, signal?: AbortSignal): ApiRequestOptions {
  return signal ? { headers: opsAuthHeaders(token), signal } : { headers: opsAuthHeaders(token) };
}

/**
 * Ensures an operator session exists. In local_auto deployments the gateway
 * issues the HttpOnly cookie automatically, so no password UI is involved.
 * password_required sessions stay unauthenticated until submitOpsPassword.
 */
export async function ensureOpsSession(forceRefresh = false): Promise<OpsSessionState> {
  if (!forceRefresh && sessionIsUsable(cachedSession)) return cachedSession;
  if (forceRefresh) cachedSession = null;
  if (inFlight) return inFlight;

  const request = (async () => {
    try {
      const current = await apiGet<OpsSessionState>(OPS_SESSION_PATH, {
        headers: opsAuthHeaders(),
      });
      if (current.authenticated) {
        cachedSession = current;
        return current;
      }
      if (current.mode === "local_auto") {
        const issued = await apiPost<OpsSessionState>(OPS_SESSION_PATH, undefined, {
          headers: opsAuthHeaders(),
        });
        if (issued.authenticated) {
          cachedSession = issued;
          return issued;
        }
        cachedSession = null;
        return issued;
      }
      cachedSession = null;
      return { authenticated: false, mode: current.mode };
    } finally {
      inFlight = null;
    }
  })();
  inFlight = request;
  return request;
}

/** Exchanges the optional admin password for an HttpOnly session cookie. */
export async function submitOpsPassword(password: string): Promise<OpsSessionState> {
  const state = await apiPost<OpsSessionState>(
    OPS_SESSION_PATH,
    { password },
    { headers: { ...opsAuthHeaders(), "Content-Type": "application/json" } },
  );
  if (state.authenticated) cachedSession = state;
  return state;
}

/** Registers the one-shot password modal handler owned by BacktesterShell. */
export function registerOpsPasswordPrompt(handler: (() => Promise<boolean>) | null): () => void {
  passwordPrompt = handler;
  return () => {
    if (passwordPrompt === handler) passwordPrompt = null;
  };
}

/** Opens the registered modal once for concurrent callers. Returns false when no UI handler exists. */
export async function requestOpsPasswordUnlock(): Promise<boolean> {
  if (!passwordPrompt) return false;
  if (inFlightPrompt) return inFlightPrompt;
  const prompt = passwordPrompt;
  const request = (async () => {
    try {
      return await prompt();
    } catch {
      return false;
    }
  })();
  inFlightPrompt = request;
  try {
    return await request;
  } finally {
    if (inFlightPrompt === request) inFlightPrompt = null;
  }
}

const PASSWORD_NEEDED_MESSAGE = "관리 비밀번호 확인이 필요합니다.";

async function unlockOrThrow(session: OpsSessionState): Promise<void> {
  if (session.authenticated) return;
  if (session.mode === "password_required") {
    const unlocked = await requestOpsPasswordUnlock();
    if (unlocked) return;
  }
  throw new ApiError(401, PASSWORD_NEEDED_MESSAGE);
}

/**
 * Runs an operating request inside an authenticated session.
 * Without an explicit token: ensure session, retry exactly once on 401.
 * With an explicit token: run immediately (legacy test/CLI compatibility).
 */
export async function withOpsSession<T>(
  run: () => Promise<T>,
  explicitToken?: string,
): Promise<T> {
  if (explicitToken?.trim()) return run();

  const session = await ensureOpsSession();
  await unlockOrThrow(session);

  try {
    return await run();
  } catch (error) {
    if (!(error instanceof ApiError) || error.statusCode !== 401) throw error;
    const refreshed = await ensureOpsSession(true);
    await unlockOrThrow(refreshed);
    return run();
  }
}

/** Test isolation: clears the in-memory cache, singleflight and prompt handler. */
export function resetOpsSessionForTests(): void {
  cachedSession = null;
  inFlight = null;
  inFlightPrompt = null;
  passwordPrompt = null;
}
