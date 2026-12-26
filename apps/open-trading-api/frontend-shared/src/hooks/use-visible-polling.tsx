"use client";

import { useEffect, useRef } from "react";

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
 * Pure single-flight wrapper used by `useVisiblePolling` (exported for unit tests).
 * Skips overlapping sync/async triggers while a previous invocation is still pending,
 * and always releases the guard on resolve, reject, or synchronous throw.
 */
export function createSingleFlightTrigger(
  invoke: (background: boolean) => void | Promise<void>,
): (background: boolean) => boolean {
  let inFlight = false;
  return (background: boolean): boolean => {
    if (inFlight) return false;
    inFlight = true;
    try {
      const result = invoke(background);
      if (result && typeof (result as PromiseLike<void>).then === "function") {
        void Promise.resolve(result).then(
          () => {
            inFlight = false;
          },
          () => {
            inFlight = false;
          },
        );
      } else {
        inFlight = false;
      }
    } catch {
      inFlight = false;
    }
    return true;
  };
}

/**
 * Shared visible-tab polling hook. Passes `false` for the initial call and
 * `true` for background refreshes triggered by the interval/focus/visibility.
 * Pauses while `document.visibilityState` is not `"visible"` and skips
 * overlapping invocations while a previous poll is still in flight.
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
  const callbackRef = useRef(callback);

  useEffect(() => {
    callbackRef.current = callback;
  });

  useEffect(() => {
    if (!enabled) return;
    const run = createSingleFlightTrigger((background) => callbackRef.current(background));
    if (immediate) run(false);
    const poll = () => {
      if (typeof document === "undefined") return;
      if (document.visibilityState === "visible") run(true);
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
  }, [enabled, immediate, intervalMs, pollOnFocus, runOnVisible]);
}
