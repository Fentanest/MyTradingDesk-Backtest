"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { SUMMARY_POLL_INTERVAL_MS } from "@/lib/api/ingestion-controls";
import { lastSuccessLabel, useStablePoll } from "@/lib/api/ingestion-stability";
import {
  TIMEFRAME_PROGRESS_POLL_MS, formatEta, formatProgressPct, formatRate, getTimeframeProgress,
  type MarketProgress, type TimeframeProgress,
} from "@/lib/api/timeframe-progress";

type Filter = "all" | "kr" | "us";
const FILTERS: Array<[Filter, string]> = [["all", "전체"], ["kr", "국내 주식"], ["us", "미국 주식"]];
const MARKET_LABEL = { kr: "국내 주식", us: "미국 주식" } as const;

function MarketBlock({ market }: { market: MarketProgress }) {
  const b = market.backfill;
  return <div data-market-block={market.market} style={{ display: "grid", gap: 8 }}>
    <div style={{ display: "flex", gap: 16, flexWrap: "wrap", alignItems: "center" }}>
      <b>{MARKET_LABEL[market.market]}</b>
      <span data-testid={`backfill-${market.market}`}>백필 {b.running ? "실행 중" : "멈춤"} · {b.done.toLocaleString("ko-KR")} / {b.total.toLocaleString("ko-KR")} ({formatProgressPct(b.progress_percent)}) · 처리 속도 {formatRate(b.rate_per_hour)} · 남은 시간 {formatEta(b.eta_seconds, b.eta_status)}</span>
    </div>
    <div style={{ overflowX: "auto" }}>
      <table className="ds-table ing-table">
        <thead><tr><th>거래소</th><th>주기</th><th>보유 / 대상</th><th>진행률</th><th>남은 종목</th><th>최장 깊이(오랜 날짜)</th><th>최신 날짜</th></tr></thead>
        <tbody>{market.rows.map(r => <tr key={`${r.venue}:${r.timeframe}`}>
          <td>{r.venue.toUpperCase()}</td><td>{r.timeframe}</td>
          <td>{r.stored_count.toLocaleString("ko-KR")} / {r.target_count === null ? "-" : r.target_count.toLocaleString("ko-KR")}</td>
          <td>{formatProgressPct(r.progress_percent)}</td>
          <td>{r.remaining_count === null ? "-" : r.remaining_count.toLocaleString("ko-KR")}</td>
          <td>{r.oldest_date ?? "-"}</td><td>{r.newest_date ?? "-"}</td>
        </tr>)}</tbody>
      </table>
    </div>
  </div>;
}

/** 표시만 담당한다(서버 렌더 시험용으로 분리). 데이터가 없으면 안내만 보인다. */
export function TimeframeProgressView({ data, filter, error }: { data: TimeframeProgress | null; filter: Filter; error: string | null }) {
  return <div style={{ display: "grid", gap: 14 }}>
    {error ? <div role="alert" className="ds-negative" data-testid="timeframe-progress-error">{error}</div> : null}
    {data ? data.markets.filter(m => filter === "all" || m.market === filter).map(m => <MarketBlock key={m.market} market={m} />)
      : error ? null : <span className="ds-muted">수집 진행률을 불러오는 중입니다.</span>}
  </div>;
}

/** 국장·미장 공용 주기별 수집 진행률·최장 깊이·백필 ETA. 배경 갱신은 기존 표를 비우지 않고 통째로 교체한다. */
export function TimeframeProgressTable() {
  const poll = useStablePoll<TimeframeProgress>();
  const { recordSuccess, recordFailure } = poll;
  const data = poll.data;
  const error = poll.failed ? `${poll.pendingError ?? "수집 진행률을 읽지 못했습니다."} · ${lastSuccessLabel(poll.lastSuccessAtMs)}` : null;
  const [filter, setFilter] = useState<Filter>("all");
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
    void load();
    const timer = setInterval(() => { if (document.visibilityState !== "hidden") void load(); }, TIMEFRAME_PROGRESS_POLL_MS);
    return () => { clearInterval(timer); inflight.current?.abort(); };
  }, [load]);

  // 30초 배경 폴링 주기보다 짧은 15초 유예를 지키도록, 유예 중에는 같은 5초 주기로 재확인한다.
  useEffect(() => {
    if (poll.failureSincePerfMs === null || poll.failed) return;
    const timer = window.setTimeout(() => {
      if (document.visibilityState !== "hidden") void load();
    }, SUMMARY_POLL_INTERVAL_MS);
    return () => window.clearTimeout(timer);
  }, [poll.failureSincePerfMs, poll.failed, retryTick, load]);

  return <section className="ds-card" style={{ padding: 16, marginBottom: 14, display: "grid", gap: 12 }} aria-label="주기별 수집 진행률">
    <div style={{ display: "flex", gap: 12, flexWrap: "wrap", alignItems: "center", justifyContent: "space-between" }}>
      <h2 style={{ margin: 0, fontSize: 16 }}>주기별 수집 진행률</h2>
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
        {FILTERS.map(([value, label]) => <button key={value} className={`ds-btn ds-btn--sm ${filter === value ? "ds-btn--primary" : "ds-btn--secondary"}`} aria-pressed={filter === value} onClick={() => setFilter(value)}>{label}</button>)}
        <button className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => void load()}>새로고침</button>
      </div>
    </div>
    <TimeframeProgressView data={data} filter={filter} error={error} />
  </section>;
}
