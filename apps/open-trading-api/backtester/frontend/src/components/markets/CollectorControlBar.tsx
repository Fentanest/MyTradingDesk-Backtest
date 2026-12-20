"use client";

import { useState } from "react";
import { collectorStatusSummary, type CollectorState } from "@/lib/api/ingestion-controls";
import { ConfirmDialog } from "./ConfirmDialog";

/**
 * 수집 현황·이력 다시 적재 공용 수집기 제어줄(국장·미장 공통).
 * 상태 조회·챌린지·idempotency_key 는 부모가 `collectorAction` 으로 수행하고,
 * 이 컴포넌트는 표시와 「수집 재개」 확인 단계만 소유한다.
 */
export function CollectorControlBar({ collectors, fresh, busy, summaryPausedFallback, onDrain, onResume, onRefresh }: {
  collectors: CollectorState | null; fresh: boolean; busy: boolean; summaryPausedFallback: boolean;
  onDrain: () => void; onResume: () => void; onRefresh: () => void;
}) {
  const [confirming, setConfirming] = useState(false);
  const summary = collectorStatusSummary(collectors, fresh, summaryPausedFallback, { busy });
  return (
    <div className="mr-stack">
      <div className="mr-inline-controls">
        <strong>{summary.label}</strong>
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!summary.canDrain} onClick={() => onDrain()}>수집 일시 정지</button>
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!summary.canResume} onClick={() => setConfirming(true)}>수집 재개</button>
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={() => onRefresh()}>상태 다시 확인</button>
      </div>
      {summary.pausedBanner ? <p role="status" className="ds-muted mr-status-line">{summary.pausedBanner}</p> : null}
      <ConfirmDialog
        open={confirming}
        title="수집을 재개할까요?"
        description="정지가 풀리며 대기 중인 수집이 시작됩니다."
        confirmLabel="확인하고 재개"
        cancelLabel="취소"
        busy={busy}
        onCancel={() => setConfirming(false)}
        onConfirm={() => { setConfirming(false); onResume(); }}
      />
    </div>
  );
}
