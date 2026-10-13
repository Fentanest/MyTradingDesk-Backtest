/**
 * Authentication API
 * 
 * Data Mode Policy:
 * - POST /login: 한국투자증권 인증
 * - GET /status: 인증 상태 조회
 * - POST /switch-mode: 하위 호환용 prod 재인증만 허용
 * - POST /logout: 로그아웃
 */

import { apiGet, apiPost, type ApiResponse } from "./client";
import type { AuthStatus, AuthMode, LoginRequest, LoginResponse, SwitchModeResponse } from "@/types/auth";

/**
 * 로그인 (KIS API 인증)
 */
export async function login(mode: AuthMode = "prod"): Promise<LoginResponse> {
  const request: LoginRequest = { mode };
  return apiPost<LoginResponse>("/api/auth/login", request);
}

/**
 * 인증 상태 조회
 */
export async function getAuthStatus(): Promise<ApiResponse<AuthStatus>> {
  const response = await apiGet<AuthStatus>("/api/auth/status");
  return {
    status: response.authenticated ? "success" : "error",
    data: {
      authenticated: response.authenticated,
      mode: "prod",
      mode_display: "실전투자",
      hts_id: response.hts_id,
      can_switch_mode: false,
      cooldown_remaining: response.cooldown_remaining,
    },
  };
}

/**
 * prod 재인증. 비실전 입력은 타입과 Gateway 양쪽에서 거부한다.
 */
export async function switchMode(mode: AuthMode): Promise<SwitchModeResponse> {
  return apiPost<SwitchModeResponse>("/api/auth/switch-mode", { mode });
}

/**
 * 로그아웃
 */
export async function logout(): Promise<{ status: string; message: string }> {
  return apiPost<{ status: string; message: string }>("/api/auth/logout");
}
