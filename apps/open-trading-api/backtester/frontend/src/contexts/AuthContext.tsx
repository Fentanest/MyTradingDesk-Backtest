"use client";

/**
 * 인증 상태는 API 응답이 소유하고 trade-mode localStorage는 보조 힌트다.
 * N13은 Storage 차단이 미인증 복귀를 다시 throw시키는 경로만 닫으며, 저장
 * 실패를 인증 성공으로 바꾸는 안은 기각했다.
 */

import {
  createContext,
  useContext,
  useState,
  useCallback,
  useEffect,
  type ReactNode,
} from "react";
import {
  login as apiLogin,
  getAuthStatus,
  switchMode as apiSwitchMode,
  logout as apiLogout,
} from "@/lib/api";
import { TRADE_MODE_STORAGE_KEY } from "@/lib/api/client";
import type { AuthStatus, AuthMode } from "@/types/auth";

interface AuthContextValue {
  status: AuthStatus;
  isLoading: boolean;
  error: string | null;
  login: (mode: AuthMode) => Promise<boolean>;
  logout: () => Promise<void>;
  switchMode: (mode: AuthMode) => Promise<boolean>;
  checkStatus: () => Promise<void>;
}

const DEFAULT_STATUS: AuthStatus = {
  authenticated: false,
  // 모의를 쓰지 않는다 — 기본값이 "vps" 면 미인증 상태가 모의로 표시된다.
  mode: "prod",
  can_switch_mode: true,
  cooldown_remaining: 0,
};

function persistTradeMode(mode: AuthMode | null) {
  if (typeof window === "undefined") return;
  try {
    if (mode) {
      window.localStorage.setItem(TRADE_MODE_STORAGE_KEY, mode);
      return;
    }
    window.localStorage.removeItem(TRADE_MODE_STORAGE_KEY);
  } catch {
    // 보조 저장 실패는 기존 DEFAULT_STATUS/오류 전이를 방해하지 않는다.
  }
}

const AuthContext = createContext<AuthContextValue | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<AuthStatus>(DEFAULT_STATUS);
  const [isLoading, setIsLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const checkStatus = useCallback(async () => {
    try {
      const response = await getAuthStatus();
      if (response.data) {
        persistTradeMode(response.data.mode);
        setStatus(response.data);
      }
    } catch {
      persistTradeMode(null);
      setStatus(DEFAULT_STATUS);
    }
  }, []);

  const login = useCallback(async (mode: AuthMode): Promise<boolean> => {
    setIsLoading(true);
    setError(null);

    try {
      const response = await apiLogin(mode);

      if (response.status === "success" && response.authenticated) {
        persistTradeMode(response.mode);
        setStatus({
          authenticated: true,
          mode: response.mode,
          mode_display: response.mode_display,
          can_switch_mode: response.can_switch_mode,
          cooldown_remaining: response.cooldown_remaining,
        });
        return true;
      } else {
        setError("인증 실패");
        return false;
      }
    } catch (err) {
      const message = err instanceof Error ? err.message : "인증 오류";
      setError(message);
      return false;
    } finally {
      setIsLoading(false);
    }
  }, []);

  const logout = useCallback(async () => {
    try {
      await apiLogout();
    } catch {
      // 로그아웃 에러 무시
    }
    persistTradeMode(null);
    setStatus(DEFAULT_STATUS);
    setError(null);
  }, []);

  const switchMode = useCallback(
    async (mode: AuthMode): Promise<boolean> => {
      setIsLoading(true);
      setError(null);

      try {
        const response = await apiSwitchMode(mode);

        if (response.status === "success") {
          persistTradeMode(response.mode);
          setStatus({
            authenticated: response.authenticated,
            mode: response.mode,
            mode_display: response.mode_display,
            can_switch_mode: response.can_switch_mode,
            cooldown_remaining: response.cooldown_remaining,
          });
          return true;
        } else {
          setError(response.message || "모드 전환 실패");
          return false;
        }
      } catch (err) {
        const message = err instanceof Error ? err.message : "모드 전환 오류";
        setError(message);
        return false;
      } finally {
        setIsLoading(false);
      }
    },
    []
  );

  // 마운트 시 상태 확인, 이후 30초마다 폴링 (탭 숨김 시 스킵)
  useEffect(() => {
    checkStatus();
    const interval = setInterval(() => {
      if (document.visibilityState === "visible") {
        checkStatus();
      }
    }, 30_000);
    return () => clearInterval(interval);
  }, [checkStatus]);

  return (
    <AuthContext.Provider
      value={{ status, isLoading, error, login, logout, switchMode, checkStatus }}
    >
      {children}
    </AuthContext.Provider>
  );
}

export function useAuthContext(): AuthContextValue {
  const context = useContext(AuthContext);
  if (!context) {
    throw new Error("useAuthContext must be used within AuthProvider");
  }
  return context;
}

export default AuthContext;
