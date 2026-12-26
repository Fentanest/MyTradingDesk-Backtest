"use client";

import { useEffect, useRef, useSyncExternalStore } from "react";

const HIDDEN_VISIBILITY_STATE: DocumentVisibilityState = "hidden";

/** External-store subscription for `document.visibilityState`. */
export function subscribePageVisibility(onStoreChange: () => void): () => void {
  if (typeof document === "undefined") return () => {};
  document.addEventListener("visibilitychange", onStoreChange);
  return () => document.removeEventListener("visibilitychange", onStoreChange);
}

export function getPageVisibleSnapshot(): boolean {
  if (typeof document === "undefined") return true;
  return document.visibilityState !== HIDDEN_VISIBILITY_STATE;
}

export function getServerPageVisibleSnapshot(): boolean {
  return true;
}

/**
 * Subscribe to tab-visible transitions: the callback runs on `visibilitychange`
 * only when the document is no longer hidden.
 */
export function subscribePageVisible(listener: () => void): () => void {
  if (typeof document === "undefined") return () => {};
  const onVisibilityChange = () => {
    if (document.visibilityState !== HIDDEN_VISIBILITY_STATE) listener();
  };
  document.addEventListener("visibilitychange", onVisibilityChange);
  return () => document.removeEventListener("visibilitychange", onVisibilityChange);
}

export function usePageVisibility(): boolean {
  return useSyncExternalStore(
    subscribePageVisibility,
    getPageVisibleSnapshot,
    getServerPageVisibleSnapshot,
  );
}

/** Run the latest callback when the page becomes visible again. */
export function useOnPageVisible(callback: () => void, enabled = true): void {
  const callbackRef = useRef(callback);
  useEffect(() => {
    callbackRef.current = callback;
  });
  useEffect(() => {
    if (!enabled) return;
    return subscribePageVisible(() => callbackRef.current());
  }, [enabled]);
}
