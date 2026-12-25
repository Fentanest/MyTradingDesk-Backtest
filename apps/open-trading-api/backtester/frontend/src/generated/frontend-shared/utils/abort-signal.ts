/** Shared cancellation helpers (WTS + BT aborted request paths). */

export function abortError(message = "요청이 취소되었습니다"): Error {
  return Object.assign(new Error(message), { name: "AbortError" });
}

/**
 * Subscribe to `signal` without leaking a listener. Already-aborted signals
 * invoke the handler once immediately.
 */
export function onAbort(
  signal: AbortSignal | undefined,
  handler: () => void,
): () => void {
  if (!signal) return () => {};
  if (signal.aborted) {
    handler();
    return () => {};
  }
  signal.addEventListener("abort", handler, { once: true });
  return () => signal.removeEventListener("abort", handler);
}

/**
 * Promise delay that rejects with `AbortError` when `signal` aborts and always
 * clears the pending timer (no dangling `setTimeout` after cancellation).
 */
export function abortableSleep(
  ms: number,
  signal?: AbortSignal,
  message = "요청이 취소되었습니다",
): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    if (signal?.aborted) {
      reject(abortError(message));
      return;
    }
    let timer: ReturnType<typeof setTimeout> | undefined;
    const detach = onAbort(signal, () => {
      if (timer !== undefined) clearTimeout(timer);
      timer = undefined;
      reject(abortError(message));
    });
    timer = setTimeout(() => {
      timer = undefined;
      detach();
      resolve();
    }, ms);
  });
}
