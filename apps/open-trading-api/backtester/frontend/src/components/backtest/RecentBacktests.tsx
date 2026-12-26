"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { useOutsideClick } from "@/generated/frontend-shared/hooks/use-outside-click";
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

export function RecentBacktests({ currentRun, busy, onOpen, open, onOpenChange }: {
  currentRun?: string;
  busy: boolean;
  onOpen: (jobId: string) => void;
  open?: boolean;
  onOpenChange?: (next: boolean) => void;
}) {
  const [localOpen, setLocalOpen] = useState(false);
  const isOpen = open ?? localOpen;
  const setIsOpen = useCallback((next: boolean) => {
    if (onOpenChange) onOpenChange(next);
    else setLocalOpen(next);
  }, [onOpenChange]);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const popoverRef = useFocusTrap<HTMLDivElement>(isOpen, () => setIsOpen(false), triggerRef);
  useOutsideClick([triggerRef, popoverRef], () => setIsOpen(false), isOpen);
  const [revision, setRevision] = useState(0);
  const fetchKey = `${currentRun ?? ""}:${revision}`;
  const [fetchState, setFetchState] = useState<{
    key: string;
    jobs: BacktestJobStatus[];
    error: string;
  }>({ key: "", jobs: [], error: "" });
  const loading = fetchState.key !== fetchKey;
  const jobs = fetchState.jobs;
  const error = fetchState.key === fetchKey ? fetchState.error : "";
  const refresh = useCallback(() => setRevision(value => value + 1), []);
  useEffect(() => {
    let cancelled = false;
    const controller = new AbortController();
    listBacktestJobs(undefined, { signal: controller.signal }).then(response => {
      if (!response.success) throw new Error("list unavailable");
      if (!cancelled) {
        setFetchState({
          key: fetchKey,
          jobs: [...response.data].sort((a, b) => b.created_at.localeCompare(a.created_at)).slice(0, 10),
          error: "",
        });
      }
    }).catch(() => {
      if (!cancelled) {
        setFetchState(prev => ({
          key: fetchKey,
          jobs: prev.jobs,
          error: "최근 실행 목록을 불러오지 못했습니다. 다시 시도해 주세요.",
        }));
      }
    });
    return () => { cancelled = true; controller.abort(); };
  }, [fetchKey]);

  return <div className="se-bt-history-wrap">
    <button
      ref={triggerRef}
      type="button"
      className={`ds-btn ds-btn--secondary ds-btn--sm se-bt-popover-trigger${isOpen ? " is-active" : ""}`}
      aria-expanded={isOpen}
      aria-haspopup="dialog"
      aria-controls={isOpen ? "backtest-history-popover" : undefined}
      onClick={() => setIsOpen(!isOpen)}
    >
      이전 실행 <span aria-hidden="true">▾</span>
    </button>
    {isOpen && (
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
            {job.state === "completed" && job.result_available && <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} aria-current={currentRun === job.job_id ? "true" : undefined} onClick={() => { setIsOpen(false); onOpen(job.job_id); }}>결과 보기</button>}
          </div>)}
        </section>
      </div>
    )}
  </div>;
}
