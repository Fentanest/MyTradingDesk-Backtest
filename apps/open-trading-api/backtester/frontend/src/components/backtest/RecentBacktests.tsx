"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { listBacktestJobs } from "@/lib/api/backtest";
import { strategyText, statusTimestamp } from "@/lib/display";
import { useFocusTrap } from "@/lib/strategy-editor/useFocusTrap";
import type { BacktestJobStatus } from "@/types";

const stateLabel: Record<string, string> = {
  completed: "완료", failed: "실패", queued: "대기 중", pending: "대기 중", running: "실행 중",
  cancelled: "취소됨",
};

export function backtestJobStateLabel(state: string): string {
  return stateLabel[state] ?? "처리 중";
}

export function RecentBacktests({ currentRun, busy, onOpen }: {
  currentRun?: string;
  busy: boolean;
  onOpen: (jobId: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const popoverRef = useFocusTrap<HTMLDivElement>(open, () => setOpen(false), triggerRef);
  const [jobs, setJobs] = useState<BacktestJobStatus[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [revision, setRevision] = useState(0);
  const refresh = useCallback(() => setRevision(value => value + 1), []);
  useEffect(() => {
    let cancelled = false;
    const controller = new AbortController();
    setLoading(true);
    setError("");
    listBacktestJobs(undefined, { signal: controller.signal }).then(response => {
      if (!response.success) throw new Error("list unavailable");
      if (!cancelled) setJobs([...response.data].sort((a, b) => b.created_at.localeCompare(a.created_at)).slice(0, 10));
    }).catch(() => {
      if (!cancelled) setError("최근 실행 목록을 불러오지 못했습니다. 다시 시도해 주세요.");
    }).finally(() => { if (!cancelled) setLoading(false); });
    return () => { cancelled = true; controller.abort(); };
  }, [currentRun, revision]);

  return <div className="se-bt-history-wrap">
    <button
      ref={triggerRef}
      type="button"
      className={`ds-btn ds-btn--secondary ds-btn--sm se-bt-popover-trigger${open ? " is-active" : ""}`}
      aria-expanded={open}
      aria-haspopup="dialog"
      aria-controls={open ? "backtest-history-popover" : undefined}
      onClick={() => setOpen(value => !value)}
    >
      이전 실행 <span aria-hidden="true">▾</span>
    </button>
    {open && (
      <div ref={popoverRef} id="backtest-history-popover" role="dialog" aria-label="이전 실행" className="ds-card se-bt-popover se-bt-history-popover" tabIndex={-1}>
        <section className="ds-stack" aria-label="최근 실행">
          <div className="ds-row ds-backtest-wrap se-bt-popover-head">
            <strong>이전 실행</strong>
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={loading} onClick={refresh}>목록 새로고침</button>
          </div>
          {error && <p role="status">{error}</p>}
          {loading && jobs.length === 0 ? <p className="ds-caption">불러오는 중…</p> : !error && jobs.length === 0 ? <p className="ds-caption">저장된 실행 결과가 없습니다.</p> : null}
          {jobs.map(job => <div key={job.job_id} className="se-bt-history-item">
            <div className="se-bt-history-main">
              <p className="ds-data-md"><strong>{strategyText(job.strategy_name) || "백테스트"}</strong> · {backtestJobStateLabel(job.state)}</p>
              {job.state === "completed" && ((job.data_warnings_count ?? 0) > 0 || job.membership_ledger_unavailable) && (
                <div className="ds-row ds-backtest-wrap">
                  <span className="ds-badge ds-badge--warning" data-testid="recent-backtest-low-confidence">⚠ 신뢰 낮음</span>
                  {job.membership_ledger_unavailable && <span className="ds-caption">상장 기간 기록 읽기 실패</span>}
                </div>
              )}
              <p className="ds-caption">{job.symbols.join(", ")} · {job.start_date} ~ {job.end_date}</p>
              <p className="ds-caption">{statusTimestamp(job.created_at, "실행 시각 미기록")}</p>
            </div>
            {job.state === "completed" && job.result_available && <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} aria-current={currentRun === job.job_id ? "true" : undefined} onClick={() => { setOpen(false); onOpen(job.job_id); }}>결과 보기</button>}
          </div>)}
        </section>
      </div>
    )}
  </div>;
}
