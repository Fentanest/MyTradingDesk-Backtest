"use client";

/** BT #70 B2 — 국장·미장 공용 수동 수집(과거 데이터 채우기·최신 봉 업데이트·미국 과거 1분봉 기간 넓히기) 패널. */

import Link from "next/link";
import { useCallback, useEffect, useRef, useState } from "react";

import { ensureOpsSession } from "@/lib/api/ops-session";
import { formatOperatorError } from "@/lib/api/system-status";
import { formatTimeframeDisplay } from "@/lib/api/ingestion-display";
import {
  MANUAL_BACKFILL_PERIODS,
  getManualRunsStatus,
  summarizeManualRun,
  triggerManualIngestion,
  type ManualAction,
  type ManualMarket,
  type ManualRunKind,
  type ManualRunsStatus,
} from "@/lib/api/manual-ingestion";
import { ConfirmDialog } from "./ConfirmDialog";

const POLL_MS = 5000;
const ACTION_LABEL: Record<ManualAction, string> = {
  update: "최신 봉 업데이트 시작",
  backfill: "과거 데이터 채우기 시작",
  deepen: "미국 과거 1분봉 기간 넓히기 시작",
};

function RunCard({ title, raw, market, kind }: { title: string; raw: unknown; market: ManualMarket; kind: ManualRunKind }) {
  const s = summarizeManualRun(raw, market, kind);
  const retryVisible = s.retryPending || s.retryAttempts > 0 || s.retryNextAt !== "";
  const deepenText = s.deepen ? s.deepen.replace(/딥닝/g, "기간 넓히기") : "";
  return (
    <div className="mr-option-card">
      <strong>{title}</strong>: {s.running ? "실행 중" : "대기"}
      <div className="ds-muted">
        {s.done.toLocaleString()} / {s.total.toLocaleString()}{s.progressPct === null ? "" : ` (${s.progressPct}%)`} · 오류 {s.errors}건
      </div>
      {s.currentKey ? <div className="ds-muted">현재 대상: {s.currentKey}</div> : null}
      {s.updatedAt ? <div className="ds-muted">마지막 갱신: {s.updatedAt}</div> : null}
      {s.stoppedBecause ? <div className="ds-muted">중단 사유: {s.stoppedBecause}</div> : null}
      {deepenText ? <div className="ds-muted">미국 과거 1분봉 기간 넓히기: {deepenText}</div> : null}
      {s.lastError ? <div className="ds-negative">실패 사유: {s.lastError}</div> : null}
      {s.retryNotice ? <div className="ds-muted">{s.retryNotice}</div> : null}
      {retryVisible ? (
        <div className="ds-negative">
          자동 재시도 상태: {s.retryPending ? "대기" : "대기 아님"} · 시도 {s.retryAttempts}회{s.retryNextAt ? ` · 다음 시각 ${s.retryNextAt}` : ""}
        </div>
      ) : null}
      {s.needsReimport ? (
        <div className="mr-inline-controls">
          <span className="ds-badge ds-badge--muted">다시 받기 필요</span>
          <Link className="ds-btn ds-btn--secondary ds-btn--sm" href={s.reimportHref}>다시 받기</Link>
        </div>
      ) : null}
    </div>
  );
}

export function ManualIngestionPanel() {
  const [market, setMarket] = useState<ManualMarket>("kr");
  const [runs, setRuns] = useState<ManualRunsStatus | null>(null);
  const [statusError, setStatusError] = useState("");
  const [notice, setNotice] = useState("");
  const [pending, setPending] = useState<ManualAction | null>(null);
  const [busy, setBusy] = useState(false);
  const runLockRef = useRef(false);
  const [periods, setPeriods] = useState<string[]>([]);
  const [tick, setTick] = useState(0);

  useEffect(() => { void ensureOpsSession().catch(() => undefined); }, []);
  useEffect(() => { setRuns(null); setPending(null); setPeriods([]); }, [market]);

  useEffect(() => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      if (document.visibilityState === "hidden") {
        timer = setTimeout(() => void poll(), POLL_MS);
        return;
      }
      try {
        const next = await getManualRunsStatus(market, "", controller.signal);
        if (controller.signal.aborted) return;
        setRuns(next);
        setStatusError("");
      } catch (cause) {
        if (controller.signal.aborted) return;
        setStatusError(formatOperatorError(cause));
      }
      if (!controller.signal.aborted) timer = setTimeout(() => void poll(), POLL_MS);
    };
    void poll();
    return () => { controller.abort(); if (timer) clearTimeout(timer); };
  }, [market, tick]);

  const run = useCallback(async (action: ManualAction) => {
    if (runLockRef.current) return;
    runLockRef.current = true;
    setPending(null);
    setBusy(true);
    try {
      const result = await triggerManualIngestion(market, action, "", { periods });
      const upstream = (result as { upstream?: { status?: string } } | null)?.upstream;
      const status = typeof upstream?.status === "string" ? upstream.status : "";
      setNotice(
        status === "started" ? `${ACTION_LABEL[action]} 요청을 접수했습니다.`
          : status === "already_running" ? "이미 실행 중입니다."
            : status === "collectors_paused" ? "수집 일시 정지 또는 점검 중이라 시작하지 않았습니다. 수집기 상태를 확인한 뒤 다시 시도해 주세요."
              : status === "shutting_down" ? "서버 종료 중이라 시작하지 않았습니다."
                : `${ACTION_LABEL[action]} 요청 결과를 확인하지 못했습니다${status ? ` (${status})` : ""}.`,
      );
      setTick(value => value + 1);
    } catch (cause) {
      setNotice(formatOperatorError(cause));
    } finally {
      runLockRef.current = false;
      setBusy(false);
    }
  }, [market, periods]);

  const toggle = (period: string) => setPeriods(current => current.includes(period) ? current.filter(item => item !== period) : [...current, period]);
  const actions: ManualAction[] = market === "us" ? ["update", "backfill", "deepen"] : ["update", "backfill"];

  return (
    <section className="ds-card mr-card mr-stack" aria-label="수동 수집">
      <h2 className="mr-section-title">수동 수집 (과거 데이터 채우기 · 최신 봉 업데이트)</h2>
      <div className="ds-segment" role="tablist" aria-label="수동 수집 시장">
        {(["kr", "us"] as const).map(value => (
          <button key={value} type="button" role="tab" aria-selected={market === value} disabled={busy} className={market === value ? "is-active" : undefined} onClick={() => setMarket(value)}>
            {value === "kr" ? "국내 주식" : "미국 주식"}
          </button>
        ))}
      </div>
      {statusError ? <p role="alert" className="ds-negative">{statusError}</p> : null}
      {runs ? (
        <div className="mr-inline-controls">
          <RunCard title="과거 데이터 채우기" raw={runs.backfill} market={market} kind="backfill" />
          <RunCard title="최신 봉 업데이트" raw={runs.update} market={market} kind="update" />
        </div>
      ) : null}
      <fieldset className="mr-fieldset">
        <legend className="ds-muted">과거 데이터 채우기 주기(선택 없으면 기본 전체)</legend>
        <div className="mr-inline-controls">
          {MANUAL_BACKFILL_PERIODS[market].map(period => (
            <label key={period} className="mr-check-label"><input type="checkbox" disabled={busy} checked={periods.includes(period)} onChange={() => toggle(period)} /> {formatTimeframeDisplay(period)}</label>
          ))}
        </div>
      </fieldset>
      <div className="mr-inline-controls">
        {actions.map(action => (
          <button key={action} type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={() => setPending(action)}>{ACTION_LABEL[action]}</button>
        ))}
      </div>
      <ConfirmDialog
        open={pending !== null}
        title="수동 수집을 실행할까요?"
        description={pending ? `「${ACTION_LABEL[pending]}」를 ${market === "kr" ? "국내 주식" : "미국 주식"}에 실행합니다. 증권사 호출 한도를 사용합니다. 계속할까요?` : ""}
        confirmLabel="확인하고 실행"
        cancelLabel="취소"
        busy={busy}
        onCancel={() => setPending(null)}
        onConfirm={() => { if (pending) void run(pending); }}
      />
      {notice ? <p role="status" aria-live="polite" className="mr-status-line">{notice}</p> : null}
    </section>
  );
}
