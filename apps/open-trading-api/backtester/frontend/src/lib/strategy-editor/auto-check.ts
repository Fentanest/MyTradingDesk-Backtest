import type { StrategyCheckResult } from "@/types/file";

export const AUTO_CHECK_DELAY_MS = 500;

interface AutoCheckerOptions {
  /** Runs one check. Must reject/return null once `signal` is aborted. */
  run: (yaml: string, signal: AbortSignal) => Promise<StrategyCheckResult | null>;
  /** Called only for the latest, non-aborted check. */
  onResult: (yaml: string, result: StrategyCheckResult) => void;
  /** Called when the latest check ends without a usable result (superseded session, failure). */
  onSettled?: () => void;
  delayMs?: number;
  setTimer?: (callback: () => void, ms: number) => unknown;
  clearTimer?: (handle: unknown) => void;
}

/**
 * Debounced validation of the editor's current YAML: each new input restarts the delay, aborts the
 * request still in flight, and a late response of an older input is never delivered.
 */
export function createAutoChecker(options: AutoCheckerOptions) {
  const delay = options.delayMs ?? AUTO_CHECK_DELAY_MS;
  const setTimer = options.setTimer ?? ((callback: () => void, ms: number) => setTimeout(callback, ms));
  const clearTimer = options.clearTimer ?? ((handle: unknown) => clearTimeout(handle as ReturnType<typeof setTimeout>));
  let timer: unknown = null;
  let controller: AbortController | null = null;
  let token = 0;
  function cancel() {
    token += 1;
    if (timer !== null) clearTimer(timer);
    timer = null;
    controller?.abort();
    controller = null;
  }
  function schedule(yaml: string) {
    cancel();
    const mine = token;
    timer = setTimer(() => {
      timer = null;
      const own = new AbortController();
      controller = own;
      const settle = (result: StrategyCheckResult | null) => {
        if (mine !== token || own.signal.aborted) return;
        if (result) options.onResult(yaml, result); else options.onSettled?.();
      };
      void options.run(yaml, own.signal).then(settle, () => settle(null));
    }, delay);
  }
  return { schedule, cancel };
}
