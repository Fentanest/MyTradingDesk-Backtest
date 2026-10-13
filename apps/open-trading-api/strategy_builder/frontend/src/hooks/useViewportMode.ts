"use client";

import { useSyncExternalStore } from "react";

export type ViewportMode = "desktop" | "mobile";

export const MOBILE_VIEWPORT_QUERY = "(max-width: 900px)";

function subscribe(onStoreChange: () => void): () => void {
  const media = window.matchMedia(MOBILE_VIEWPORT_QUERY);
  if (typeof media.addEventListener === "function") {
    media.addEventListener("change", onStoreChange);
    return () => media.removeEventListener("change", onStoreChange);
  }
  // 구형 Safari 호환. 최신 타입에도 deprecated API가 남아 있다.
  media.addListener(onStoreChange);
  return () => media.removeListener(onStoreChange);
}

export function getViewportSnapshot(): ViewportMode {
  return window.matchMedia(MOBILE_VIEWPORT_QUERY).matches ? "mobile" : "desktop";
}

export function getViewportServerSnapshot(): ViewportMode {
  // 서버 HTML과 hydration 첫 스냅샷은 데스크톱으로 일치시킨다. 모바일은
  // hydration 직후 외부 스토어 갱신으로 표현 셸만 한 번 교체된다.
  return "desktop";
}

export function useViewportMode(): ViewportMode {
  return useSyncExternalStore(subscribe, getViewportSnapshot, getViewportServerSnapshot);
}
