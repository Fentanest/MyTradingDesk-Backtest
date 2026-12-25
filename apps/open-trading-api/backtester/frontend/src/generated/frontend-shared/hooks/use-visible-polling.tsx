"use client";

import { useEffect } from "react";

export interface VisiblePollingOptions {
  /** Run the callback immediately when the effect starts. Defaults to true. */
  immediate?: boolean;
  /** Run on `visibilitychange` when the document becomes visible. Defaults to true. */
  runOnVisible?: boolean;
  /** Also run on window `focus` while visible. Defaults to false. */
  pollOnFocus?: boolean;
  /** Enable or pause polling. Defaults to true. */
  enabled?: boolean;
}

/**
 * Shared visible-tab polling hook. Passes `false` for the initial call and
 * `true` for background refreshes triggered by the interval/focus/visibility.
 * Pauses while `document.visibilityState` is not `"visible"`.
 */
export function useVisiblePolling(
  callback: (background: boolean) => void | Promise<void>,
  intervalMs = 15_000,
  options: VisiblePollingOptions = {},
): void {
  const {
    enabled = true,
    immediate = true,
    runOnVisible = true,
    pollOnFocus = false,
  } = options;

  useEffect(() => {
    if (!enabled) return;
    if (immediate) void callback(false);
    const poll = () => {
      if (typeof document === "undefined") return;
      if (document.visibilityState === "visible") void callback(true);
    };
    const timer =
      typeof window !== "undefined"
        ? window.setInterval(poll, intervalMs)
        : null;
    if (typeof window !== "undefined" && pollOnFocus) {
      window.addEventListener("focus", poll);
    }
    if (typeof document !== "undefined" && runOnVisible) {
      document.addEventListener("visibilitychange", poll);
    }
    return () => {
      if (timer !== null && typeof window !== "undefined") {
        window.clearInterval(timer);
      }
      if (typeof window !== "undefined" && pollOnFocus) {
        window.removeEventListener("focus", poll);
      }
      if (typeof document !== "undefined" && runOnVisible) {
        document.removeEventListener("visibilitychange", poll);
      }
    };
  }, [callback, enabled, immediate, intervalMs, pollOnFocus, runOnVisible]);
}
