"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import {
  EXECUTION_BROKER_STORAGE_KEY,
  EXECUTION_PROFILE_STORAGE_KEY,
  getStoredExecutionBroker,
} from "@/lib/api/client";
import type {
  ExecutionAccountProfile,
  ExecutionBrokerProvider,
} from "@/types/execution";
import {
  normalizeExecutionAccountProfile,
  normalizeExecutionBrokerProvider,
} from "@/types/execution";

interface ExecutionBrokerContextValue {
  hydrated: boolean;
  selectionRevision: number;
  provider: ExecutionBrokerProvider;
  profile: ExecutionAccountProfile;
  setProvider: (next: ExecutionBrokerProvider) => void;
  setProfile: (next: ExecutionAccountProfile) => void;
  setSelection: (
    provider: ExecutionBrokerProvider,
    profile?: ExecutionAccountProfile,
  ) => void;
}

import { resetOrderConfirmation } from "@/lib/order-confirmation";

const DEFAULT_PROVIDER: ExecutionBrokerProvider = "kis";
const DEFAULT_PROFILE: ExecutionAccountProfile = "prod";

const ExecutionBrokerContext = createContext<ExecutionBrokerContextValue | null>(
  null,
);

function persistSelection(
  provider: ExecutionBrokerProvider,
  profile: ExecutionAccountProfile,
) {
  if (typeof window === "undefined") {
    return;
  }
  window.localStorage.setItem(EXECUTION_BROKER_STORAGE_KEY, provider);
  window.localStorage.setItem(EXECUTION_PROFILE_STORAGE_KEY, profile);
}

export function ExecutionBrokerProvider({
  children,
}: {
  children: ReactNode;
}) {
  const [hydrated, setHydrated] = useState(false);
  const [selectionRevision, setSelectionRevision] = useState(0);
  const [provider, setProviderState] =
    useState<ExecutionBrokerProvider>(DEFAULT_PROVIDER);
  const [profile, setProfileState] =
    useState<ExecutionAccountProfile>(DEFAULT_PROFILE);

  useEffect(() => {
    // localStorage는 hydration 이후에만 읽는다. 다음 task로 넘겨 effect 본문에서
    // 동기 setState를 피하면서도 첫 paint의 서버/클라이언트 마크업은 동일하게 둔다.
    const timer = window.setTimeout(() => {
      let nextProvider: ExecutionBrokerProvider;
      try {
        nextProvider = getStoredExecutionBroker();
      } catch (error) {
        // 손상된 저장값을 KIS로 고쳐 쓰지 않는다. API client도 같은 값에서 예외를
        // 내므로 주문·계좌 호출은 fail-closed다. 사용자가 selector를 명시 선택하면
        // 그때 유효값으로 교체된다.
        console.error("실행 증권사 저장값이 손상되어 자동 선택을 중단했습니다", error);
        return;
      }
      const nextProfile = DEFAULT_PROFILE;
      setProviderState(nextProvider);
      setProfileState(nextProfile);
      try { persistSelection(nextProvider, nextProfile); } catch { resetOrderConfirmation(); }
      setHydrated(true);
    }, 0);
    return () => window.clearTimeout(timer);
  }, []);

  useEffect(() => {
    const changed = (event: StorageEvent) => {
      if (event.key !== EXECUTION_BROKER_STORAGE_KEY && event.key !== EXECUTION_PROFILE_STORAGE_KEY && event.key !== null) return;
      resetOrderConfirmation();
      setSelectionRevision((value) => value + 1);
      try { setProviderState(getStoredExecutionBroker()); setHydrated(true); } catch { setHydrated(false); }
    };
    window.addEventListener("storage", changed);
    return () => window.removeEventListener("storage", changed);
  }, []);

  const setProvider = useCallback((next: ExecutionBrokerProvider) => {
    resetOrderConfirmation();
    setSelectionRevision((value) => value + 1);
    setHydrated(true);
    const normalizedProvider = normalizeExecutionBrokerProvider(next);
    setProviderState(normalizedProvider);
    setProfileState(DEFAULT_PROFILE);
    persistSelection(normalizedProvider, DEFAULT_PROFILE);
  }, []);

  const setProfile = useCallback((next: ExecutionAccountProfile) => {
    const normalizedProfile = normalizeExecutionAccountProfile(next);
    const fixedProfile =
      normalizedProfile === "paper" ? DEFAULT_PROFILE : normalizedProfile;
    setProfileState(fixedProfile);
    persistSelection(provider, fixedProfile);
  }, [provider]);

  const setSelection = useCallback((
    nextProvider: ExecutionBrokerProvider,
    nextProfile: ExecutionAccountProfile = DEFAULT_PROFILE,
  ) => {
    resetOrderConfirmation();
    setSelectionRevision((value) => value + 1);
    setHydrated(true);
    const normalizedProvider = normalizeExecutionBrokerProvider(nextProvider);
    const normalizedProfile =
      normalizeExecutionAccountProfile(nextProfile) === "paper"
        ? DEFAULT_PROFILE
        : normalizeExecutionAccountProfile(nextProfile);
    setProviderState(normalizedProvider);
    setProfileState(normalizedProfile);
    persistSelection(normalizedProvider, normalizedProfile);
  }, []);

  const value = useMemo<ExecutionBrokerContextValue>(() => ({
    hydrated,
    selectionRevision,
    provider,
    profile,
    setProvider,
    setProfile,
    setSelection,
  }), [hydrated, selectionRevision, profile, provider, setProfile, setProvider, setSelection]);

  return (
    <ExecutionBrokerContext.Provider value={value}>
      {children}
    </ExecutionBrokerContext.Provider>
  );
}

export function useExecutionBrokerContext(): ExecutionBrokerContextValue {
  const context = useContext(ExecutionBrokerContext);
  if (!context) {
    throw new Error(
      "useExecutionBrokerContext must be used within ExecutionBrokerProvider",
    );
  }
  return context;
}
