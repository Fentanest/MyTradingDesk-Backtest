"use client";

import { useState } from "react";
import { collectorStatusSummary, type CollectorState } from "@/lib/api/ingestion-controls";

/**
 * 수집 현황·이력 다시 적재 공용 수집기 제어줄(국장·미장 공통).
 * 상태 조회·챌린지·idempotency_key 는 부모가 `collectorAction` 으로 수행하고,
 * 이 컴포넌트는 표시와 「수집 재개」 확인 단계만 소유한다.
 */
export function CollectorControlBar({ hasToken, collectors, fresh, busy, summaryPausedFallback, onDrain, onResume, onRefresh }: {
  hasToken: boolean; collectors: CollectorState | null; fresh: boolean; busy: boolean; summaryPausedFallback: boolean;
  onDrain: () => void; onResume: () => void; onRefresh: () => void;
}) {
  const [confirming, setConfirming] = useState(false);
  const summary = collectorStatusSummary(collectors, fresh, summaryPausedFallback, { hasToken, busy });
  const row = { display: "flex", gap: 12, flexWrap: "wrap", alignItems: "center" } as const;
  return <div style={{ display: "grid", gap: 8 }}>
    <div style={row}>
      <b>{summary.label}</b>
      <button className="ds-btn ds-btn--secondary" disabled={!summary.canDrain} onClick={() => onDrain()}>수집 일시 정지</button>
      <button className="ds-btn ds-btn--secondary" disabled={!summary.canResume} onClick={() => setConfirming(true)}>수집 재개</button>
      <button className="ds-btn ds-btn--secondary" disabled={!hasToken || busy} onClick={() => onRefresh()}>상태 다시 확인</button>
    </div>
    {summary.pausedBanner ? <p role="status" className="ds-muted" style={{ margin: 0 }}>{summary.pausedBanner}</p> : null}
    {confirming ? <div role="alertdialog" aria-label="수집 재개 확인" className="ds-card" style={{ padding: 12, display: "grid", gap: 8 }}>
      <b>수집을 재개할까요?</b>
      <span className="ds-muted">정지가 풀리며 대기 중인 수집이 시작됩니다.</span>
      <div style={row}>
        <button className="ds-btn ds-btn--primary" disabled={!summary.canResume} onClick={() => { setConfirming(false); onResume(); }}>확인하고 재개</button>
        <button className="ds-btn ds-btn--secondary" onClick={() => setConfirming(false)}>취소</button>
      </div>
    </div> : null}
  </div>;
}
