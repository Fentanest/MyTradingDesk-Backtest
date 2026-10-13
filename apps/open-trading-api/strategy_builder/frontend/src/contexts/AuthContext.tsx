"use client";

/**
 * 인증 결과가 권위이며 localStorage는 보조 힌트다. N13은 Storage 차단이 catch
 * 안에서 다시 throw해 미인증 복귀를 막는 경로만 닫는다. 저장 실패를 인증 성공
 * 또는 다른 broker 선택으로 해석하는 안은 기각했다.
 */

import { createContext, useContext, useState, useCallback, useEffect, useRef, type ReactNode } from "react";
import { login as apiLogin, getAuthStatus, switchMode as apiSwitchMode, logout as apiLogout } from "@/lib/api";
import { REALTIME_USER_ID_STORAGE_KEY, TRADE_MODE_STORAGE_KEY, USER_ID_STORAGE_KEY } from "@/lib/api/client";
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
  mode: "prod",
  mode_display: "실전투자",
  can_switch_mode: false,
  cooldown_remaining: 0,
};

function persistTradeMode(mode: AuthMode | null) {
  if (typeof window === "undefined") return;
  try {
    if (mode) {
      window.localStorage.setItem(TRADE_MODE_STORAGE_KEY, "prod");
      return;
    }
    window.localStorage.removeItem(TRADE_MODE_STORAGE_KEY);
  } catch {
    // 브라우저 저장 차단은 인증 응답의 성공/실패 판정을 바꾸지 않는다.
  }
}

function persistRealtimeUserId(userId: string | null | undefined) {
  if (typeof window === "undefined") return;
  try {
    if (userId) {
      window.localStorage.setItem(REALTIME_USER_ID_STORAGE_KEY, userId);
      return;
    }
    window.localStorage.removeItem(REALTIME_USER_ID_STORAGE_KEY);
  } catch {
    // 보조 식별자 저장 실패는 DEFAULT_STATUS 복귀를 방해하지 않는다.
  }
}

function clearLogicalUserId() {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.removeItem(USER_ID_STORAGE_KEY);
  } catch {
    // 논리 사용자 힌트 삭제 실패도 인증 상태 전이를 막지 않는다.
  }
}

function coerceProdStatus(status: Partial<AuthStatus> & { authenticated: boolean }): AuthStatus {
  return {
    authenticated: status.authenticated,
    mode: "prod",
    mode_display: "실전투자",
    hts_id: status.hts_id,
    can_switch_mode: false,
    cooldown_remaining: status.cooldown_remaining ?? 0,
  };
}

const AuthContext = createContext<AuthContextValue | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<AuthStatus>(DEFAULT_STATUS);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const initializedRef = useRef(false);

  const checkStatus = useCallback(async () => {
    if (!initializedRef.current) {
      setIsLoading(true);
    }
    try {
      const response = await getAuthStatus();
      if (response.data) {
        persistTradeMode("prod");
        persistRealtimeUserId(response.data.hts_id);
        clearLogicalUserId();
        setStatus(coerceProdStatus(response.data));
      }
    } catch {
      persistTradeMode(null);
      persistRealtimeUserId(null);
      clearLogicalUserId();
      setStatus(DEFAULT_STATUS);
    } finally {
      initializedRef.current = true;
      setIsLoading(false);
    }
  }, []);

  const login = useCallback(async (mode: AuthMode): Promise<boolean> => {
    setIsLoading(true);
    setError(null);

    try {
      const response = await apiLogin(mode);
      
      if (response.status === "success" && response.authenticated) {
        persistTradeMode("prod");
        persistRealtimeUserId(response.hts_id);
        clearLogicalUserId();
        setStatus(coerceProdStatus({
          authenticated: true,
          hts_id: response.hts_id,
          cooldown_remaining: response.cooldown_remaining,
        }));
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
      // Ignore logout errors
    }
    persistTradeMode(null);
    persistRealtimeUserId(null);
    clearLogicalUserId();
    setStatus(DEFAULT_STATUS);
    setError(null);
  }, []);

  const switchMode = useCallback(async (mode: AuthMode): Promise<boolean> => {
    setIsLoading(true);
    setError(null);

    try {
      const response = await apiSwitchMode(mode);
      
      if (response.status === "success") {
        persistTradeMode("prod");
        persistRealtimeUserId(response.hts_id);
        clearLogicalUserId();
        setStatus(coerceProdStatus({
          authenticated: response.authenticated,
          hts_id: response.hts_id,
          cooldown_remaining: response.cooldown_remaining,
        }));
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
  }, []);

  // Check status on mount, then poll every 30s (skip when tab is hidden)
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
      value={{
        status,
        isLoading,
        error,
        login,
        logout,
        switchMode,
        checkStatus,
      }}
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
