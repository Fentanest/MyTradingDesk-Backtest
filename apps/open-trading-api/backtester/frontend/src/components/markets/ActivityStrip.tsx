"use client";

import { coordinateStateLabel } from "@/lib/api/ingestion-observability";
import type { BatchProgress, PartialBatch, ToastPayload, UiError, UncertainRequest } from "./useCollectionTargets";
import { ErrorNotice } from "./ErrorNotice";

export function ActivityStrip({
  busy,
  loading = false,
  error,
  toast,
  partial,
  uncertain,
  batchProgress,
  progressDelayed,
  onRetryUncertain,
  onReloadUncertain,
  onRetryPending,
  onClearToast,
}: {
  busy: boolean;
  loading?: boolean;
  error: UiError | null;
  toast: ToastPayload | null;
  partial: PartialBatch | null;
  uncertain: UncertainRequest | null;
  batchProgress: BatchProgress | null;
  progressDelayed: boolean;
  onRetryUncertain: () => void;
  onReloadUncertain: () => void;
  onRetryPending: () => void;
  onClearToast: (target?: ToastPayload) => void;
}) {
  const partialResult = partial?.result.partial ? partial : null;
  const completed = partialResult
    ? [...(partialResult.result.items?.map(item => item.symbol) ?? []), ...(partialResult.result.restored ?? [])]
    : [];
  const failed = partialResult?.result.failed ?? null;
  const pending = partialResult?.result.pending ?? [];
  const total = partialResult
    ? (partialResult.requested.length || completed.length + (failed ? 1 : 0) + pending.length)
    : 0;
  const hasContent = Boolean(busy || error || toast || partialResult || uncertain || batchProgress || progressDelayed);
  if (!hasContent) return null;
  return (
    <div className="mr-stack" aria-live="polite">
      {batchProgress ? (
        <p role="status" className="mr-status-line">
          <strong>{Math.min(batchProgress.total, batchProgress.done + 1)}/{batchProgress.total} 처리 중</strong>
        </p>
      ) : busy ? (
        <p role="status" className="mr-status-line">처리 중…</p>
      ) : null}
      {error ? <ErrorNotice message={error.message} detail={error.detail} /> : null}
      {toast ? (
        <div className="mr-toast" role="status">
          <span>{toast.message}</span>
          {toast.actionLabel ? (
            <button
              type="button"
              className="ds-btn ds-btn--ghost ds-btn--sm"
              disabled={busy || loading}
              onClick={() => {
                if (busy || loading) return;
                const clickedToast = toast;
                const result = clickedToast.onAction?.();
                if (result === false) return;
                if (result && typeof (result as Promise<unknown>).then === "function") {
                  void (result as Promise<boolean | void>).then(executed => {
                    if (executed !== false) onClearToast(clickedToast);
                  });
                  return;
                }
                onClearToast(clickedToast);
              }}
            >
              {toast.actionLabel}
            </button>
          ) : null}
        </div>
      ) : null}
      {partialResult ? (
        <div className="mr-partial" role="status">
          <p className="mr-status-line">
            {total}종목 중 {completed.length}종목 완료.{" "}
            {failed ? `${failed.symbol}은 ${failed.outcome === "unknown" ? "결과를 확인하지 못했" : "처리되지 않았"}고 ` : ""}
            {pending.length > 0 ? `${pending.length}종목은 아직 시도하지 않았어요.` : "나머지는 모두 처리했어요."}
          </p>
          {failed ? <small className="mr-caption">{coordinateStateLabel(failed.reason)}</small> : null}
          {pending.length > 0 ? (
            <div className="mr-inline-controls">
              <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onRetryPending}>
                남은 {pending.length}종목 처리
              </button>
            </div>
          ) : null}
        </div>
      ) : null}
      {uncertain ? (
        <div className="mr-uncertain" role="status">
          <span>처리됐는지 확인하지 못했어요. 중복되지 않게 같은 요청으로 다시 확인합니다.</span>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onRetryUncertain}>
            다시 확인
          </button>
          <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" disabled={busy} onClick={onReloadUncertain}>
            목록 새로고침
          </button>
        </div>
      ) : null}
      {progressDelayed ? <p className="mr-caption">진행률 갱신 지연</p> : null}
    </div>
  );
}
