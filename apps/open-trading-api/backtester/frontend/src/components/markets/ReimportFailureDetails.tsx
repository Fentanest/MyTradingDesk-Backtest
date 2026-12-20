"use client";
import { useEffect, useState } from "react";
import { getMaintenanceRuns, matchingFailures, type MaintenanceRun } from "@/lib/api/candle-reimport";
import { nativeFailureReason } from "@/lib/api/ingestion-display";
export function ReimportFailureDetails({ identity, errorClass, token }: { identity: { venue: string; symbol: string; timeframe: string; bucket_id: string }; errorClass: unknown; token: string }) {
  const [open, setOpen] = useState(false); const [runs, setRuns] = useState<MaintenanceRun[] | null>(null); const [failed, setFailed] = useState(false);
  useEffect(() => {
    const controller = new AbortController(); setRuns(null); setFailed(false);
    if (open && token) void getMaintenanceRuns("reimport", token, controller.signal).then(value => { if (!controller.signal.aborted) setRuns(value); }).catch(() => { if (!controller.signal.aborted) setFailed(true); });
    return () => controller.abort();
  }, [open, token]);
  const matches = runs ? matchingFailures(runs, identity) : [];
  return <details onToggle={event => setOpen(event.currentTarget.open)}><summary>실패 이유</summary>
    <p style={{ margin: "8px 0" }}>{nativeFailureReason(errorClass)}</p>
    <small className="ds-muted">관련 다시 받기 시도 이력 · 현재 수집 상태와 별도</small>
    {!token ? <p>고급 인증의 운영자 토큰을 입력하면 이력을 확인합니다.</p> : failed ? <p role="alert">다시 받기 이력을 조회하지 못했습니다.</p> : runs === null ? <p>이력 확인 중…</p> : matches.length === 0 ? <p>같은 거래소·종목·주기·날짜 범위의 실패 기록이 없습니다.</p> : matches.map(m => <p key={m.run_id} style={{ margin: "8px 0" }}><small className="ds-muted">{m.coordinate.start}~{m.coordinate.target} 다시 받기 시도</small><br />{m.reason}</p>)}
  </details>;
}
