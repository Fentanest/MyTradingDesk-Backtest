"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { SUMMARY_POLL_INTERVAL_MS } from "@/lib/api/ingestion-controls";
import { lastSuccessLabel, useStablePoll } from "@/lib/api/ingestion-stability";
import {
  TIMEFRAME_PROGRESS_POLL_MS, formatProgressPct, formatRate, getTimeframeProgress, resolveBackfillDisplay,
  type MarketProgress, type TimeframeProgress,
} from "@/lib/api/timeframe-progress";
import type { ObservationView } from "@/lib/api/ingestion-observability";
import {
  aggregateCoverageMatrix, formatTimeframeDisplay, formatVenueDisplay, isAssembledMinuteTimeframe, isMarketIncrementalUpdateActive,
  type CoverageMatrixRow,
} from "@/lib/api/ingestion-display";

export { aggregateCoverageMatrix, formatTimeframeDisplay, formatVenueDisplay, isAssembledMinuteTimeframe };

type Filter = "all" | "kr" | "us";
const FILTERS: Array<[Filter, string]> = [["all", "전체 시장"], ["kr", "국내 주식"], ["us", "미국 주식"]];
const MARKET_LABEL = { kr: "국내 주식", us: "미국 주식" } as const;

export type TimeframeProgressPoll = {
  data: TimeframeProgress | null;
  error: string | null;
  loading: boolean;
  refresh: () => Promise<void>;
};

/** 국장·미장 공용 진행률 배경 폴링 훅. 상위 화면(KPI+매트릭스)이 같은 응답을 공유한다. */
export function useTimeframeProgress(enabled = true): TimeframeProgressPoll {
  const poll = useStablePoll<TimeframeProgress>();
  const { recordSuccess, recordFailure } = poll;
  const error = poll.failed ? `${poll.pendingError ?? "수집 진행률을 읽지 못했습니다."} · ${lastSuccessLabel(poll.lastSuccessAtMs)}` : null;
  const [retryTick, setRetryTick] = useState(0);
  const inflight = useRef<AbortController | null>(null);

  const load = useCallback(async () => {
    inflight.current?.abort();
    const controller = new AbortController();
    inflight.current = controller;
    try {
      const next = await getTimeframeProgress(controller.signal);
      if (!controller.signal.aborted) recordSuccess(next);
    } catch (e) {
      if (!controller.signal.aborted) {
        recordFailure(e instanceof Error ? e.message : "수집 진행률을 읽지 못했습니다.");
        setRetryTick(t => t + 1);
      }
    }
  }, [recordSuccess, recordFailure]);

  useEffect(() => {
    if (!enabled) return;
    void load();
    const timer = setInterval(() => { if (document.visibilityState !== "hidden") void load(); }, TIMEFRAME_PROGRESS_POLL_MS);
    return () => { clearInterval(timer); inflight.current?.abort(); };
  }, [enabled, load]);

  // 30초 배경 폴링 주기보다 짧은 15초 유예를 지키도록, 유예 중에는 같은 5초 주기로 재확인한다.
  useEffect(() => {
    if (!enabled || poll.failureSincePerfMs === null || poll.failed) return;
    const timer = window.setTimeout(() => {
      if (document.visibilityState !== "hidden") void load();
    }, SUMMARY_POLL_INTERVAL_MS);
    return () => window.clearTimeout(timer);
  }, [enabled, poll.failureSincePerfMs, poll.failed, retryTick, load]);

  return {
    data: poll.data,
    error,
    loading: poll.data === null && !poll.failed && poll.failureSincePerfMs === null,
    refresh: load,
  };
}

function CoverageBar({ row }: { row: CoverageMatrixRow }) {
  const label = `정상 확보 ${formatProgressPct(row.securedPct)} · 진행·대기 ${formatProgressPct(row.inProgressPct)} · 보류·오류 ${formatProgressPct(row.heldPct)}`;
  return (
    <div className="mr-stack">
      <progress className="mr-progress" max={100} value={Math.min(100, Math.max(0, row.securedPct))} aria-label={label} title={label} />
      <div className="mr-caption">
        {row.assembledUnstored ? "1분봉에서 자동 계산" : `정상 ${formatProgressPct(row.securedPct)} · 진행 ${formatProgressPct(row.inProgressPct)} · 보류 ${formatProgressPct(row.heldPct)}`}
      </div>
    </div>
  );
}

function MatrixRow({ row, onOpenIssues }: { row: CoverageMatrixRow; onOpenIssues?: (owner: CoverageMatrixRow["owner"], timeframe: string) => void }) {
  const statusBadge = row.status === "complete" ? { cls: "ds-badge--success", text: "최신" }
    : row.status === "held" ? { cls: "ds-badge--warning", text: `보류 ${row.heldCount.toLocaleString("ko-KR")}건` }
    : row.status === "assembled" ? { cls: "ds-badge--muted", text: "1분봉에서 자동 계산" }
    : row.status === "empty" ? { cls: "ds-badge--muted", text: "대상 없음" }
    : { cls: "ds-badge--muted", text: row.remainingCount > 0 ? `남은 ${row.remainingCount.toLocaleString("ko-KR")}` : "수집 대기" };
  const actionable = row.heldCount > 0 || row.status === "held";
  return (
    <tr data-coverage-status={row.status}>
      <td><strong>{row.venueLabel}</strong></td>
      <td>{row.timeframeLabel}{row.assembled ? <><br /><span className="ds-badge ds-badge--muted">1분봉에서 자동 계산</span></> : null}</td>
      <td><CoverageBar row={row} /></td>
      <td>{row.storedCount.toLocaleString("ko-KR")} / {row.targetCount.toLocaleString("ko-KR")}</td>
      <td>{row.oldestDate ?? "-"} ~ {row.newestDate ?? "-"}</td>
      <td>
        {actionable ? <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => onOpenIssues?.(row.owner, row.timeframe)}>
          <span className={`ds-badge ${statusBadge.cls}`}>{statusBadge.text}</span> 목록 보기 →
        </button> : <span className={`ds-badge ${statusBadge.cls}`}>{statusBadge.text}</span>}
      </td>
    </tr>
  );
}

function MarketBlock({ market, observations, observedAt, onOpenIssues }: { market: MarketProgress; observations?: ObservationView | null; observedAt?: string | null; onOpenIssues?: (owner: CoverageMatrixRow["owner"], timeframe: string) => void }) {
  const b = market.backfill;
  const rows = aggregateCoverageMatrix([market], observations);
  const backfillDisplay = resolveBackfillDisplay(b, { observedAt, updateRunning: market.update?.running === true, incrementalUpdateActive: isMarketIncrementalUpdateActive(observations, market.market) });
  const done = b.done.toLocaleString("ko-KR");
  const total = b.total.toLocaleString("ko-KR");
  const pct = formatProgressPct(b.progress_percent);
  return <div data-market-block={market.market} className="mr-stack">
    <div className="mr-row">
      <strong>{MARKET_LABEL[market.market]}</strong>
      <span className="ds-muted" data-testid={`backfill-${market.market}`}>{backfillDisplay.kind === "yielded"
        ? `과거 데이터 채우기 대기 중 · ${done} / ${total} (${pct}) · ${backfillDisplay.etaText}`
        : backfillDisplay.kind === "stale"
          ? `과거 데이터 채우기 실행 중 · ${done} / ${total} (${pct}) · 남은 시간 ${backfillDisplay.etaText}`
          : `과거 데이터 채우기 ${b.running ? "실행 중" : "멈춤"} · ${done} / ${total} (${pct}) · 처리 속도 ${formatRate(b.rate_per_hour)} · 남은 시간 ${backfillDisplay.etaText}`}</span>
    </div>
    <div className="mr-table-scroll">
      <table className="ds-table ing-table mr-matrix-table">
        <thead><tr><th>시장·거래소</th><th>봉 주기</th><th>데이터 확보 분포 (정상 / 진행·대기 / 보류)</th><th>정상 / 대상 종목</th><th>보관 기간 (최초~최신)</th><th>상태·조치</th></tr></thead>
        <tbody>{rows.map(r => <MatrixRow key={`${r.venue}:${r.timeframe}`} row={r} onOpenIssues={onOpenIssues} />)}</tbody>
      </table>
    </div>
  </div>;
}

/** 표시만 담당한다(서버 렌더 시험용으로 분리). 데이터가 없으면 안내만 보인다. */
export function TimeframeProgressView({
  data,
  filter,
  error,
  observations = null,
  onOpenIssues,
}: {
  data: TimeframeProgress | null;
  filter: Filter;
  error: string | null;
  observations?: ObservationView | null;
  onOpenIssues?: (owner: CoverageMatrixRow["owner"], timeframe: string) => void;
}) {
  return <div className="mr-stack">
    {error ? <div role="alert" className="ds-negative" data-testid="timeframe-progress-error">{error}</div> : null}
    <div className="mr-legend" aria-label="분포 범례">
      <span><i className="mr-legend-dot mr-legend-dot--secured" />정상 확보</span>
      <span><i className="mr-legend-dot mr-legend-dot--progress" />진행·대기</span>
      <span><i className="mr-legend-dot mr-legend-dot--held" />보류·오류</span>
      <span>· 3분봉 이상 분봉 주기는 1분봉에서 자동 계산됩니다.</span>
    </div>
    {data ? data.markets.filter(m => filter === "all" || m.market === filter).map(m => <MarketBlock key={m.market} market={m} observations={observations} observedAt={data.observed_at} onOpenIssues={onOpenIssues} />)
      : error ? null : (
        <div className="mr-skeleton-block" aria-busy="true" aria-label="수집 진행률을 준비하고 있어요">
          <span className="mr-skeleton-line mr-skeleton-line--wide" />
          <span className="mr-skeleton-line mr-skeleton-line--short" />
        </div>
      )}
  </div>;
}

/** 국장·미장 공용 시장×봉 주기 커버리지 매트릭스. 배경 갱신은 기존 표를 비우지 않고 통째로 교체한다. */
export function TimeframeProgressTable({
  observations = null,
  poll,
  onOpenIssues,
}: {
  observations?: ObservationView | null;
  poll?: TimeframeProgressPoll;
  onOpenIssues?: (owner: CoverageMatrixRow["owner"], timeframe: string) => void;
} = {}) {
  const internal = useTimeframeProgress(!poll);
  const active = poll ?? internal;
  const [filter, setFilter] = useState<Filter>("all");
  return <section className="ds-card mr-card" aria-label="시장 × 봉 주기 수집 현황">
    <div className="mr-row mr-row--between">
      <h2 className="mr-section-title">시장 × 봉 주기 수집 현황</h2>
      <div className="mr-row">
        <div className="ds-segment" role="tablist" aria-label="진행률 시장 필터">
          {FILTERS.map(([value, label]) => <button key={value} type="button" className={filter === value ? "is-active" : undefined} aria-pressed={filter === value} onClick={() => setFilter(value)}>{label}</button>)}
        </div>
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => void active.refresh()}>새로고침</button>
      </div>
    </div>
    <TimeframeProgressView data={active.data} filter={filter} error={active.error} observations={observations} onOpenIssues={onOpenIssues} />
  </section>;
}
