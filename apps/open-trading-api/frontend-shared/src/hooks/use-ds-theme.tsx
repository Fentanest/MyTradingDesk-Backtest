"use client";

/**
 * 전역 디자인 테마의 단일 외부 스토어.
 *
 * 결론: builder와 backtester가 같은 origin의 `ds-theme` 값과 같은 문서 메모리
 * 상태를 공유한다. React state를 앱별로 두는 방식은 화면 이동 때 테마가
 * 풀리므로 기각했다. localStorage가 막혀도 메모리를 먼저 갱신하고, 성공한
 * 읽기의 낡은 값이 방금 한 토글을 되돌리지 않게 snapshot은 메모리를 읽는다.
 * 다른 탭의 localStorage event와 clear만 새 권위 값으로 받아들인다.
 */

import { useCallback, useEffect, useSyncExternalStore } from "react";
import type { ThemeName } from "../design/tokens";
import { createListenerHub } from "../utils/listener-hub";
import { applyThemeFromUrlQuery, readThemeFromUrlQuery } from "../utils/service-links";

export const DS_THEME_STORAGE_KEY = "ds-theme";

const listeners = createListenerHub();
let memoryTheme: ThemeName = "light";
let initialized = false;
let storageListenerAttached = false;

export function themeFromStoredValue(value: string | null): ThemeName {
  return value === "dark" ? "dark" : "light";
}

function syncThemeFromUrlQuery(): void {
  const fromUrl = applyThemeFromUrlQuery();
  if (fromUrl && fromUrl !== memoryTheme) {
    publishTheme(fromUrl);
  }
}

function initializeTheme(): ThemeName {
  if (initialized || typeof window === "undefined") return memoryTheme;
  initialized = true;
  const fromUrl = readThemeFromUrlQuery();
  if (fromUrl) {
    memoryTheme = fromUrl;
    return memoryTheme;
  }
  try {
    memoryTheme = themeFromStoredValue(window.localStorage.getItem(DS_THEME_STORAGE_KEY));
  } catch {
    // 저장소 전체가 차단돼도 이 문서의 메모리 테마는 계속 사용할 수 있다.
  }
  return memoryTheme;
}

function publishTheme(next: ThemeName): void {
  if (initialized && memoryTheme === next) return;
  initialized = true;
  memoryTheme = next;
  listeners.notify();
}

function isLocalStorageEvent(event: StorageEvent): boolean {
  if (event.storageArea == null) return true;
  try {
    return event.storageArea === window.localStorage;
  } catch {
    return false;
  }
}

function onStorage(event: StorageEvent): void {
  if (!isLocalStorageEvent(event)) return;
  if (event.key === DS_THEME_STORAGE_KEY) {
    publishTheme(themeFromStoredValue(event.newValue));
    return;
  }
  if (event.key === null) publishTheme("light");
}

function attachStorageListener(): void {
  if (storageListenerAttached || typeof window === "undefined") return;
  window.addEventListener("storage", onStorage);
  storageListenerAttached = true;
}

function detachStorageListener(): void {
  if (!storageListenerAttached || typeof window === "undefined") return;
  window.removeEventListener("storage", onStorage);
  storageListenerAttached = false;
}

export function subscribeDsTheme(onChange: () => void): () => void {
  const unsubscribe = listeners.subscribe(onChange);
  attachStorageListener();
  return () => {
    unsubscribe();
    if (listeners.size() === 0) detachStorageListener();
  };
}

export function getDsThemeSnapshot(): ThemeName {
  return initializeTheme();
}

export function getDsThemeServerSnapshot(): ThemeName {
  return "light";
}

export function setDsTheme(next: ThemeName): void {
  initializeTheme();
  const changed = memoryTheme !== next;
  initialized = true;
  memoryTheme = next;
  try {
    window.localStorage.setItem(DS_THEME_STORAGE_KEY, next);
  } catch {
    // 저장 실패 시 새 문서 영속성만 포기한다. 현재 문서의 토글은 유지한다.
  }
  if (changed) listeners.notify();
}

export function useDsTheme(): [ThemeName, () => void] {
  const theme = useSyncExternalStore(
    subscribeDsTheme,
    getDsThemeSnapshot,
    getDsThemeServerSnapshot,
  );

  useEffect(() => {
    syncThemeFromUrlQuery();
  }, []);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    document.documentElement.style.colorScheme = theme;
  }, [theme]);

  const toggle = useCallback(() => {
    setDsTheme(getDsThemeSnapshot() === "light" ? "dark" : "light");
  }, []);

  return [theme, toggle];
}
