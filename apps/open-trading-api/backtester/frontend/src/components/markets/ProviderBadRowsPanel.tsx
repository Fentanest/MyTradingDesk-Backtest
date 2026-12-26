"use client";

import { useCallback, useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { ApiError } from "@/lib/api/client";
import { searchTargetSymbols } from "@/lib/api/collection-targets";
import { candleMarketLabel, candlePeriodLabel } from "@/lib/api/ingestion-observability";
import {
  changeBadRowsInChunks, dateFromYearsAgo, getBadRowDetail, getBadRowHistory, getBadRowNeighbors, getBadRows, getBadRowSummary, getOldUnhandledCount, getRefetchStatus, workerNotice,
  type BadRowAction, type BadRowChunkProgress, type BadRowSegment, type Detail, type Filters, type HistoryEvent, type ListPage, type Neighbors, type PublicItem, type Summary,
} from "@/lib/api/provider-bad-rows";
import { ensureOpsSession } from "@/lib/api/ops-session";
import { safeRandomUUID } from "@/lib/safe-crypto";
import { formatOperatorError } from "@/lib/api/system-status";
import { filtersFromSearch, keepSelection, refreshList, resolveOpen, symbolQueryFor } from "@/lib/api/provider-bad-rows-view";
import { formatKstTimestamp } from "@/lib/markets/shared/desk-format";
import { MARKET_SESSION_FORMAL_LABELS } from "@/generated/frontend-shared/utils/market-sessions";
import { MINUTE_STRATEGY_TIMEFRAMES } from "@/generated/frontend-shared/strategy/strategy-timeframes";
import { useSymbolNames } from "@/lib/use-symbol-names";
import { ConfirmDialog } from "./ConfirmDialog";
import { KIND_LABEL, fmt, problemText } from "./provider-bad-rows-display";
export { FIELD_LABEL, KIND_LABEL, fmt, problemText } from "./provider-bad-rows-display";
import { DataStatusTabs } from "./DataStatusTabs";
import { ErrorNotice } from "./ErrorNotice";
import "./markets-redesign.css";

const STATUS_LABEL: Record<string, string> = { detected_unhandled: "확인 필요", approved_excluded: "빈 날로 확정", resolved_by_provider: "증권사가 고쳐 보내 채워짐" };
const REASON_PRESETS = ["증권사 원천 이상치 결손 확정", "상장 초기/구형 데이터 오류 제외", "증권사 정정 여부 재조회"];
const REFETCH_LABEL: Record<string, string> = { queued: "등록됨", running: "진행 중", completed: "완료", failed: "실패", deferred: "창 대기", unconfirmed: "미확인" };
const OUTCOME_LABEL: Record<string, string> = {
  still_invalid: "계속 불량", normal_stored_wal_pending: "정상값 저장 · 저장 반영 중", normal_stored_finality_pending: "정상값 저장 · 저장 완료", resolved_by_provider: "증권사가 고쳐 보내 채워짐",
  row_absent: "원문 미출현", range_not_reached: "범위 미도달", provider_retention_expired: "공급자 보관 기간 만료", blocked: "차단", failed: "실패",
};
/** Market-zone clock for a normalized absolute minute label, plus the original label. */
const marketTime = (ts: number, market: "kr" | "us", withLabel = true) => {
  const text = new Intl.DateTimeFormat("sv-SE", { timeZone: market === "us" ? "America/New_York" : "Asia/Seoul", year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hour12: false }).format(new Date(ts * 1000));
  return `${text} ${market === "us" ? "ET(미국 동부)" : "KST"}${withLabel ? ` · 라벨 ${ts}` : ""}`;
};
const VENUES: Record<string, string[]> = { kr: ["krx", "nxt", "unified"], us: ["us"] };
const SESSIONS: Record<string, string[]> = { kr: ["J", "NX", "UN"], us: ["premarket", "regular", "after", "daytime"] };
const US_MINUTE_PERIODS: readonly string[] = MINUTE_STRATEGY_TIMEFRAMES;
const isMinutePeriod = (period: string) => US_MINUTE_PERIODS.includes(period);
const SESSION_LABEL: Record<string, string> = { ...MARKET_SESSION_FORMAL_LABELS };
/** `11/03 19:44` (KST) from the shared full timestamp; invalid values keep the shared fallback. */
const shortStatusTimestamp = (value: unknown, fallback = "미확인") => {
  const t = formatKstTimestamp(typeof value === "string" ? value : null, { date: true, seconds: true, fallback: "" });
  return t ? `${t.slice(5, 7)}/${t.slice(8, 10)} ${t.slice(11, 16)}` : fallback;
};
const venueLabel = (v: string) => v === "unified" ? "통합" : candleMarketLabel(v) === "시장 미확인" ? v : candleMarketLabel(v);

export type { BadRowSegment };
const OLD_UNHANDLED_MS = 7 * 24 * 60 * 60 * 1000;

/** 7일 넘게 채워지지 않은 빈 봉은 확인 필요, 최근 미처리는 자동 처리 중, 빈 날 확정·정정 완료는 끝난 것으로 묶는다. */
export function badRowSegmentOf(item: PublicItem, nowMs: number = Date.now()): BadRowSegment {
  if (item.status !== "detected_unhandled") return "done";
  const detected = Date.parse(item.first_detected_at);
  if (!Number.isFinite(detected)) return "needs";
  return nowMs - detected >= OLD_UNHANDLED_MS ? "needs" : "auto";
}

function refetchText(item: PublicItem): string {
  const r = item.refetch;
  if (!r) return "";
  const outcome = r.result ? OUTCOME_LABEL[r.result.outcome] ?? "결과 미확인" : "";
  const text = `${REFETCH_LABEL[r.state] ?? "미확인"}${outcome ? ` · ${outcome}` : ""}`;
  // A result for an earlier observation must not look like the current item's outcome.
  return item.refetch_is_current ? text : `이전 관측 기준: ${text}`;
}

function impactText(item: PublicItem): string {
  if (item.canonical_present) return "수신 오류가 있으나 기존 저장 봉 유지";
  if (item.canonical_present === null) return "저장 봉 유무 미확인";
  return "이 날짜의 봉은 저장되지 않습니다";
}

function errorText(cause: unknown): string {
  if (cause instanceof ApiError) {
    if (cause.statusCode === 501) return "다시 받아 보기는 아직 서버에 연결되지 않았습니다. 요청은 등록되지 않았습니다.";
    if (cause.statusCode === 503) return "오류 행 저장소를 읽지 못했습니다. 빈 목록이 아닙니다. 잠시 후 다시 확인해 주세요.";
    if (cause.statusCode === 502) return "서버 연결에 실패했습니다. 빈 목록이 아닙니다.";
    if (cause.statusCode === 429) return "요청 한도(작업 종류별 분당 6회) 또는 재확인 한도를 넘었습니다. 잠시 후 다시 시도해 주세요.";
    if (cause.statusCode === 409) {
      const error = (cause.payload as { error?: { code?: string; message?: string } } | undefined)?.error;
      if (error?.code === "collectors_paused_or_maintenance") return "수집 정지 또는 점검 중이라 등록되지 않았습니다. 수집 재개 후 다시 시도해 주세요.";
      if (error?.code === "not_collected") return `수집 정책으로 다시 받아 보기가 등록되지 않았습니다. ${error.message ?? ""}`.trim();
      return "항목이 바뀌었거나 이미 처리 중입니다. 목록을 새로고침한 뒤 다시 확인해 주세요.";
    }
  }
  return formatOperatorError(cause);
}

export function ProviderBadRowsPanel() {
  const [filters, setFilters] = useState<Filters>({ market: "kr", status: "detected_unhandled" });
  const [draft, setDraft] = useState<Filters>(filters);
  const [segment, setSegment] = useState<BadRowSegment>("needs");
  const [list, setList] = useState<ListPage | null>(null);
  const [summary, setSummary] = useState<Summary | null>(null);
  const [totalOldUnhandledCount, setTotalOldUnhandledCount] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [summaryError, setSummaryError] = useState("");
  const [notice, setNotice] = useState("");
  const [selected, setSelected] = useState<Record<string, PublicItem>>({});
  const [openId, setOpenId] = useState<string | null>(null);
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [chunkProgress, setChunkProgress] = useState<BadRowChunkProgress | null>(null);
  const [confirm, setConfirm] = useState<BadRowAction | null>(null);
  const [revision, setRevision] = useState(0);
  const [ready, setReady] = useState(false);
  const [showMore, setShowMore] = useState(false);
  const lock = useRef(false);
  const draftSeq = useRef(0);
  const detailRef = useRef<HTMLElement | null>(null);
  const [symbolQuery, setSymbolQuery] = useState("");
  const [candidates, setCandidates] = useState<{ code: string; name: string }[]>([]);
  const [tick, setTick] = useState(0);
  const pending = useRef<{ key: string; sig: string } | null>(null);

  useEffect(() => { void ensureOpsSession().catch(() => undefined); }, []);
  useEffect(() => { void import("./markets-redesign.css"); }, []);
  useEffect(() => {
    const f = filtersFromSearch(window.location.search);
    setFilters(f);
    setDraft(f);
    setSegment(f.segment ?? (f.status === "approved_excluded" || f.status === "resolved_by_provider" ? "done" : "needs"));
    setSymbolQuery(symbolQueryFor(f));
    setShowMore(!!(f.violation_kind || f.venue || f.session || f.date_from || f.date_to));
    setReady(true);
  }, []);

  const requestFilters: Filters = useMemo(() => ({
    ...filters,
    segment,
    status: segment === "done"
      ? (filters.status === "approved_excluded" || filters.status === "resolved_by_provider" ? filters.status : undefined)
      : "detected_unhandled",
  }), [filters, segment]);

  useEffect(() => {
    if (!ready) return;
    const ctl = new AbortController();
    setLoading(true); setError(""); setList(null); setSelected({}); setOpenId(null);
    getBadRows(requestFilters, ctl.signal).then(setList).catch(c => { if (!ctl.signal.aborted) setError(errorText(c)); }).finally(() => { if (!ctl.signal.aborted) setLoading(false); });
    return () => ctl.abort();
  }, [requestFilters, revision, ready]);

  useEffect(() => {
    if (!ready) return;
    let active = true; let timer: ReturnType<typeof setTimeout>; let ctl = new AbortController();
    const load = async () => {
      if (document.visibilityState === "visible") {
        ctl = new AbortController();
        try {
          const [s, oldTotal] = await Promise.all([
            getBadRowSummary({ market: filters.market }, ctl.signal),
            getOldUnhandledCount(ctl.signal),
          ]);
          if (active) {
            setSummary(s);
            setSummaryError("");
            if (oldTotal !== undefined) setTotalOldUnhandledCount(oldTotal);
          }
        } catch (c) {
          if (active && !ctl.signal.aborted) { setSummary(null); setSummaryError(errorText(c)); }
        }
      }
      if (active) timer = setTimeout(load, 60000);
    };
    setSummary(null); void load();
    return () => { active = false; clearTimeout(timer); ctl.abort(); };
  }, [filters.market, revision, ready]);

  // Silent refresh bound to the current filters/market: a filter or market change (or unmount)
  // aborts it and a late response is dropped. Selections whose revision/raw/status changed are
  // dropped, never silently rebound.
  const selectedRef = useRef(selected);
  useEffect(() => { selectedRef.current = selected; }, [selected]);
  const handledTick = useRef(0);
  useEffect(() => {
    if (!ready || tick === 0 || handledTick.current === tick) return;
    handledTick.current = tick;
    const ctl = new AbortController();
    refreshList(requestFilters, ctl.signal, next => {
      setList(next); setError("");
      const { kept, dropped } = keepSelection(selectedRef.current, next.items);
      setSelected(kept);
      if (dropped) setConfirm(null);
    }).catch(c => { if (!ctl.signal.aborted) setError(errorText(c)); });
    return () => ctl.abort();
  }, [tick, ready, requestFilters, revision]);

  useEffect(() => {
    if (!openId) return;
    const frame = window.requestAnimationFrame(() => detailRef.current?.scrollIntoView({ behavior: "smooth", block: "start" }));
    return () => window.cancelAnimationFrame(frame);
  }, [openId]);

  const activeRequests = Array.from(new Set((list?.items ?? []).flatMap(i => i.refetch && (i.refetch.state === "queued" || i.refetch.state === "running") ? [i.refetch.request_id] : [])));
  const activeKey = activeRequests.join(",");
  useEffect(() => {
    if (!ready) return;
    let active = true; let timer: ReturnType<typeof setTimeout>; const ctl = new AbortController();
    const ids = activeKey ? activeKey.split(",") : [];
    const loop = () => { timer = setTimeout(async () => {
      if (document.visibilityState === "visible") {
        // Status path is only a change signal; the list stays the displayed truth. 501 = not connected.
        await Promise.allSettled(ids.slice(0, 20).map(id => getRefetchStatus(id, "", ctl.signal)));
        if (active && !ctl.signal.aborted) setTick(v => v + 1);
      }
      if (active) loop();
    }, ids.length ? 5000 : 60000); };
    loop();
    return () => { active = false; clearTimeout(timer); ctl.abort(); };
  }, [ready, activeKey]);

  // Names come from the shared symbol catalog (module cache + in-flight dedup); a miss shows the code only.
  const lookupName = useSymbolNames((list?.items ?? []).map(i => ({ market: i.market, code: i.symbol })));
  const nameOf = (i: PublicItem) => lookupName(i.market, i.symbol);

  const visibleItems = list?.items ?? [];
  const picked = Object.values(selected);
  const first = picked[0];
  const recentCutoff = dateFromYearsAgo(3);
  const canAct = (action: BadRowAction) => picked.length > 0 && !busy
    && picked.every(i => action === "approve" ? i.status === "detected_unhandled" : action === "revoke" ? i.status === "approved_excluded" : i.status !== "resolved_by_provider");

  function changeSegment(next: BadRowSegment) {
    if (next === segment) return;
    const nextStatus = (current: string | undefined) => next === "done"
      ? (current === "approved_excluded" || current === "resolved_by_provider" ? current : undefined)
      : "detected_unhandled";
    setSegment(next);
    setFilters(prev => ({ ...prev, status: nextStatus(prev.status), page: 1 }));
    setDraft(prev => ({ ...prev, status: nextStatus(prev.status), page: 1 }));
    setSelected({});
    setConfirm(null);
    setOpenId(null);
  }

  function toggle(item: PublicItem, on: boolean) {
    setConfirm(null);
    setSelected(prev => { const next = { ...prev }; if (on) next[item.id] = item; else delete next[item.id]; return next; });
  }

  function quickAction(item: PublicItem, action: BadRowAction) {
    setSelected({ [item.id]: item });
    setReason(previous => previous.trim() ? previous : action === "approve" ? "증권사 원천 이상치 결손 확정" : action === "revoke" ? "증권사 정정 여부 재조회" : "증권사 정정 여부 재조회");
    setConfirm(action);
  }

  function applyQuick(patch: Partial<Filters>) {
    const next = { ...draft, ...patch, page: 1 };
    setConfirm(null); setCandidates([]); setDraft(next); setFilters(next);
  }

  async function run(action: BadRowAction) {
    if (lock.current || !canAct(action) || !reason.trim()) return;
    lock.current = true; setBusy(true); setError(""); setNotice(""); setChunkProgress(null);
    let latestProgress: BadRowChunkProgress | null = null;
    try {
      const sig = `${action}|${picked.map(i => `${i.id}:${i.revision}`).sort().join(",")}|${reason.trim()}`;
      // Same request after an ambiguous failure reuses its idempotency key.
      const key = pending.current?.sig === sig ? pending.current.key : `badrow-${safeRandomUUID()}`;
      pending.current = { key, sig };
      await changeBadRowsInChunks(action, "", picked.map(i => ({ id: i.id, revision: i.revision, raw_row_sha256: i.raw_row_sha256 })), reason, key, progress => { latestProgress = progress; setChunkProgress(progress); });
      pending.current = null;
      setNotice(`${picked.length}건 ${action === "approve" ? "빈 날로 확정" : action === "revoke" ? "빈 날 확정 취소" : "다시 받아 보기 등록"} 완료`);
      setConfirm(null); setReason(""); setRevision(v => v + 1);
    } catch (c) {
      if (c instanceof ApiError && c.statusCode < 500) pending.current = null;
      const failedProgress = latestProgress as BadRowChunkProgress | null;
      if ((failedProgress?.completedChunks ?? 0) > 0) {
        pending.current = null;
        const committed = new Set(failedProgress?.completedIds ?? []);
        if (committed.size > 0) {
          setSelected(prev => {
            const next = { ...prev };
            for (const id of committed) delete next[id];
            return next;
          });
        }
        setRevision(v => v + 1);
      }
      const failed = failedProgress?.failedChunk ? ` (${failedProgress.failedChunk}/${failedProgress.totalChunks}번째 묶음에서 실패)` : "";
      setError(`${errorText(c)}${failed}`); setConfirm(null);
    } finally { lock.current = false; setBusy(false); }
  }

  async function applyDraft() {
    const text = symbolQuery.trim(); setCandidates([]);
    const seq = ++draftSeq.current; const market = draft.market;
    if (draft.status === "approved_excluded" || draft.status === "resolved_by_provider") {
      setSegment("done");
    } else if (draft.status === "detected_unhandled" && segment === "done") {
      setSegment("needs");
    }
    if (!text) { setFilters({ ...draft, symbol: undefined, page: 1 }); return; }
    try {
      const found = await searchTargetSymbols(market, text);
      if (seq !== draftSeq.current) return; // market/filters changed while searching
      const exact = found.find(x => x.code.toUpperCase() === text.toUpperCase());
      if (exact || found.length === 1) { const code = (exact ?? found[0]).code; setSymbolQuery(code); setFilters({ ...draft, symbol: code, page: 1 }); }
      else if (found.length > 1) setCandidates(found.slice(0, 10));
      else if (/^[A-Za-z0-9.-]+$/.test(text)) setFilters({ ...draft, symbol: text.toUpperCase(), page: 1 });
      else setError("종목을 찾을 수 없습니다. 종목명이나 코드를 확인해 주세요.");
    } catch (c) { if (seq === draftSeq.current) setError(errorText(c)); }
  }
  const setMarket = (market: "kr" | "us") => {
    draftSeq.current++;
    const next: Filters = { ...draft, market, symbol: undefined, venue: undefined, session: undefined, period: undefined, page: 1 };
    setSymbolQuery(""); setCandidates([]); setDraft(next); setFilters(next); setSelected({}); setConfirm(null); setOpenId(null);
  };
  const pages = list ? Math.max(1, Math.ceil(list.total / list.page_size)) : 1;
  const stale = summary && Date.now() - Date.parse(summary.checked_at) > 10 * 60 * 1000;
  const r = summary?.refetch;
  const segmentCounts: Record<BadRowSegment, number | null> = {
    needs: summary ? summary.old_unhandled_count : null,
    auto: summary ? Math.max(0, summary.unhandled_count - summary.old_unhandled_count) : null,
    done: summary ? summary.approved_excluded_count + summary.resolved_count : null,
  };
  const segmentOptions: Array<[BadRowSegment, string]> = [
    ["needs", "확인 필요"],
    ["auto", "자동 처리 중"],
    ["done", "끝난 것"],
  ];
  const warn = summary && (stale || summary.old_unhandled_count > 0 || (r && (!r.connected || workerNotice(r, summary.checked_at) === "stopped" || r.failure_count > 0)));
  const progressChunk = chunkProgress && busy ? Math.min(chunkProgress.totalChunks, chunkProgress.completedChunks + 1) : chunkProgress?.completedChunks ?? 0;
  const progressRangeStart = chunkProgress ? Math.min(chunkProgress.totalItems, chunkProgress.processedItems + 1) : 0;
  const progressRangeEnd = chunkProgress ? Math.min(chunkProgress.totalItems, chunkProgress.processedItems + 20) : 0;

  const totalFilteredCount = summary ? summary.unhandled_count + summary.approved_excluded_count + summary.resolved_count : null;

  return <div data-market={draft.market === "us" ? "us" : "kr"} className="mr-page mr-page--narrow mr-stack">
    <DataStatusTabs active="bad-rows" badRowsCount={totalOldUnhandledCount} />

    <p className="mr-data-summary-line">
      전체 걸러낸 봉 <strong>{totalFilteredCount !== null ? totalFilteredCount.toLocaleString("ko-KR") : "—"}</strong>개 중 미처리 <strong>{summary ? summary.unhandled_count.toLocaleString("ko-KR") : "—"}</strong>개입니다. 백테스트 가격에는 섞이지 않고, 그 날짜만 비어 있습니다.
    </p>

    <div className="mr-row mr-row--between">
      <div className="ds-segment" role="tablist" aria-label="시장">
        {(["kr", "us"] as const).map(m => <button key={m} type="button" role="tab" aria-selected={filters.market === m} className={filters.market === m ? "is-active" : undefined} onClick={() => setMarket(m)}>{m === "kr" ? "국내 주식" : "미국 주식"}</button>)}
      </div>
      <div className="ds-segment" role="tablist" aria-label="오류 봉 처리 상태">
        {segmentOptions.map(([value, label]) => (
          <button key={value} type="button" role="tab" aria-selected={segment === value} className={segment === value ? "is-active" : undefined} onClick={() => changeSegment(value)}>
            {label}{segmentCounts[value] === null ? "" : ` ${segmentCounts[value].toLocaleString("ko-KR")}`}
          </button>
        ))}
      </div>
    </div>

    {summaryError ? <ErrorNotice message={summaryError} /> : null}
    {warn && summary ? (
      <div className="mr-stack">
        {stale ? <p role="alert" className="ds-negative">요약이 10분 넘게 갱신되지 않았어요. 오래된 데이터일 수 있어요.</p> : null}
        {summary.old_unhandled_count > 0 ? (
          <p className="mr-status-line">
            <span className="ds-badge ds-badge--warning">확인 필요</span>
            7일 넘게 채워지지 않은 빈 봉 {summary.old_unhandled_count.toLocaleString("ko-KR")}건이 있어요.
          </p>
        ) : null}
        {r && !r.connected ? <p role="status" className="mr-status-line">자동 다시 받기가 서버에 연결되어 있지 않아요. 빈 날로 확정과 취소만 사용할 수 있습니다.</p> : null}
        {r && workerNotice(r, summary.checked_at) === "stopped" ? <p role="alert" className="ds-negative" title={`상태 값: ${r.worker_status}`}>자동 확인 작업이 동작 중이 아니에요.</p> : null}
        {r && r.failure_count > 0 ? <p role="alert" className="ds-negative">자동 확인 실패 {r.failure_count}건 · 마지막 실패 {shortStatusTimestamp(r.last_failure_at)}</p> : null}
      </div>
    ) : null}
    {summary ? (
      <details className="mr-details">
        <summary>자동 다시 받기 현황 자세히</summary>
        <div className="mr-details-body">
          <p className="mr-caption">확인 {shortStatusTimestamp(summary.checked_at)} · 같은 빈칸에 여러 항목이 있을 수 있어 항목 수와 빈칸 수는 다릅니다.</p>
          {r && workerNotice(r, summary.checked_at) === "booting" ? <p role="status" className="mr-muted">자동 확인 작업이 기동 대기 중입니다. 첫 확인 주기(최대 약 1분) 전까지 정상일 수 있습니다.</p> : null}
          {r ? <p className="ds-muted">확인 대기 {r.due_count} · 등록 {r.queued_count} · 진행 {r.running_count} · 지연 {r.delayed_count} · 마지막 시도 {shortStatusTimestamp(r.last_attempt_at)}</p> : null}
          <p className="mr-caption">미처리 빈칸 {summary.unhandled_gap_count.toLocaleString("ko-KR")}곳 · 확정 결손 {summary.approved_excluded_gap_count.toLocaleString("ko-KR")}곳 · 날짜 미확인 {summary.unknown_gap_count.toLocaleString("ko-KR")}건</p>
        </div>
      </details>
    ) : !summaryError ? (
      <div className="mr-skeleton-block" aria-busy="true" aria-label="오류 봉 요약을 준비하고 있어요">
        <span className="mr-skeleton-line mr-skeleton-line--wide" />
        <span className="mr-skeleton-line mr-skeleton-line--short" />
      </div>
    ) : null}

    <form className="ds-card mr-card mr-stack" aria-label="필터" onSubmit={e => { e.preventDefault(); void applyDraft(); }}>
      <div className="mr-chip-row" aria-label="빠른 필터">
        <button type="button" className={`mr-chip ${draft.date_from === recentCutoff ? "mr-chip--active" : ""}`} aria-pressed={draft.date_from === recentCutoff} onClick={() => applyQuick({ date_from: draft.date_from === recentCutoff ? undefined : recentCutoff })}>최근 3년</button>
        <button type="button" className={`mr-chip ${draft.period === "D" ? "mr-chip--active" : ""}`} aria-pressed={draft.period === "D"} onClick={() => applyQuick({ period: draft.period === "D" ? undefined : "D" })}>일봉만</button>
        <span className="mr-caption">오류 유형별</span>
        {(["nonpositive_price", "ohlc_outside_range", "nonpositive_timestamp", "negative_volume"] as const).map(kind => (
          <button key={kind} type="button" className={`mr-chip ${draft.violation_kind === kind ? "mr-chip--active" : ""}`} aria-pressed={draft.violation_kind === kind} onClick={() => applyQuick({ violation_kind: draft.violation_kind === kind ? undefined : kind })}>
            {KIND_LABEL[kind]}
          </button>
        ))}
      </div>
      <div className="mr-row mr-row--end">
        <label className="ds-stack">처리 상태
          <select className="ds-select" value={draft.status ?? ""} onChange={e => setDraft({ ...draft, status: e.target.value || undefined })}>
            <option value="">전체</option>{Object.entries(STATUS_LABEL).map(([k, v]) => <option key={k} value={k}>{v}</option>)}
          </select></label>
        <label className="ds-stack">봉 주기
          <select className="ds-select" value={draft.period ?? ""} onChange={e => setDraft({ ...draft, period: e.target.value || undefined })}>
            <option value="">전체</option>{["D", "W", "M", "Y", ...(draft.market === "us" ? US_MINUTE_PERIODS : ["1m"])].map(p => <option key={p} value={p}>{candlePeriodLabel(p)}</option>)}
          </select></label>
        <label className="ds-stack mr-filter-symbol">종목 (이름·코드)
          <input className="ds-input" value={symbolQuery} onChange={e => { setSymbolQuery(e.target.value); setCandidates([]); }} /></label>
        <button className="ds-btn ds-btn--secondary ds-btn--sm" disabled={loading}>조회</button>
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={loading || busy} onClick={() => setRevision(v => v + 1)}>새로고침</button>
        <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" aria-expanded={showMore} onClick={() => setShowMore(v => !v)}>{showMore ? "접기" : "더 보기"}</button>
      </div>
      {showMore && <div className="mr-row mr-row--end">
        <label className="ds-stack">오류 종류
          <select className="ds-select" value={draft.violation_kind ?? ""} onChange={e => setDraft({ ...draft, violation_kind: e.target.value || undefined })}>
            <option value="">전체</option>{Object.entries(KIND_LABEL).map(([k, v]) => <option key={k} value={k}>{v}</option>)}
          </select></label>
        <label className="ds-stack">거래소
          <select className="ds-select" value={draft.venue ?? ""} onChange={e => setDraft({ ...draft, venue: e.target.value || undefined })}>
            <option value="">전체</option>{VENUES[draft.market].map(v => <option key={v} value={v}>{venueLabel(v)}</option>)}
          </select></label>
        <label className="ds-stack">세션
          <select className="ds-select" value={draft.session ?? ""} onChange={e => setDraft({ ...draft, session: e.target.value || undefined })}>
            <option value="">{draft.market === "us" ? "전체 거래 세션" : "전체"}</option>
            {[...SESSIONS[draft.market], ...(draft.session && !SESSIONS[draft.market].includes(draft.session) ? [draft.session] : [])].map(v => <option key={v} value={v}>{SESSION_LABEL[v] ?? v}</option>)}
          </select></label>
        <label className="ds-stack">시작일
          <input className="ds-input" type="date" value={draft.date_from ?? ""} onChange={e => setDraft({ ...draft, date_from: e.target.value || undefined })} /></label>
        <label className="ds-stack">종료일
          <input className="ds-input" type="date" value={draft.date_to ?? ""} onChange={e => setDraft({ ...draft, date_to: e.target.value || undefined })} /></label>
      </div>}
      {candidates.length > 0 && <div role="group" aria-label="종목 후보" className="mr-inline-controls">{candidates.map(c => <button type="button" key={c.code} className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { setSymbolQuery(c.code); setCandidates([]); setFilters({ ...draft, symbol: c.code, page: 1 }); }}>{c.name} {c.code}</button>)}</div>}
    </form>

    {error ? <ErrorNotice message={error} /> : null}
    {notice ? <p role="status" className="mr-status-line">{notice}</p> : null}

    {picked.length === 0
      ? <p className="mr-caption">행을 선택하면 빈 날로 확정·다시 받아 보기를 할 수 있어요. 날짜·주기가 다른 항목도 함께 선택할 수 있으며 20건 단위로 자동 나누어 처리합니다.</p>
      : <section className="ds-card mr-card mr-stack" aria-label="처리 작업">
        <div className="mr-row">
          <strong>선택 {picked.length}건{first?.date ? ` · ${first.date}${picked.length > 1 ? " 외" : ""}` : ""}</strong>
          <input className="ds-input mr-reason-input" aria-label="처리 사유" placeholder="사유 (필수, 1000자 이하)" value={reason} onChange={e => { setReason(e.target.value); setConfirm(null); }} />
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!canAct("approve") || !reason.trim()} onClick={() => setConfirm("approve")}>빈 날로 확정</button>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!canAct("revoke") || !reason.trim()} onClick={() => setConfirm("revoke")}>빈 날 확정 취소</button>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!canAct("refetch") || !reason.trim()} onClick={() => setConfirm("refetch")}>다시 받아 보기</button>
          <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" onClick={() => { setSelected({}); setConfirm(null); }}>선택 해제</button>
        </div>
        <div className="mr-chip-row" aria-label="사유 프리셋">
          <span className="mr-caption">사유 프리셋</span>
          {REASON_PRESETS.map(preset => <button key={preset} type="button" className={`mr-chip ${reason === preset ? "mr-chip--active" : ""}`} aria-pressed={reason === preset} onClick={() => { setReason(preset); setConfirm(null); }}>{preset}</button>)}
        </div>
        {chunkProgress ? <div className="mr-progress-panel" role="status" aria-label="일괄 처리 진행">
          <strong>{busy ? `${progressChunk}/${chunkProgress.totalChunks} 처리 중 (${progressRangeStart}~${progressRangeEnd} / ${chunkProgress.totalItems}건)` : `${progressChunk}/${chunkProgress.totalChunks} 완료 (${chunkProgress.processedItems} / ${chunkProgress.totalItems}건)`}</strong>
          <progress className="mr-progress" aria-label="일괄 처리 진행률" max={Math.max(1, chunkProgress.totalItems)} value={chunkProgress.processedItems} />
        </div> : null}
      </section>}

    {loading && !list ? (
      <div className="mr-table-scroll mr-roster-scroll" aria-busy="true" aria-label="오류 봉 목록을 준비하고 있어요">
        <table className="ds-table mr-roster-table">
          <tbody>
            {Array.from({ length: 6 }, (_, index) => (
              <tr key={index} className="mr-skeleton-row" aria-hidden="true">
                <td><span className="mr-skeleton-line mr-skeleton-line--wide" /></td>
                <td><span className="mr-skeleton-line mr-skeleton-line--short" /></td>
                <td><span className="mr-skeleton-line mr-skeleton-line--wide" /></td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    ) : null}

    {list && <section className="ds-card mr-card mr-stack" aria-label="오류 행 목록">
      <div className="mr-row mr-row--between">
        <strong>오류·빈 봉 {list.total.toLocaleString("ko-KR")}건</strong>
        <span className="ds-muted"><small>{list.page}/{pages}쪽 · 걸러낸 오류 봉은 백테스트 가격에 섞이지 않습니다</small></span>
      </div>
      {visibleItems.length === 0 && <p className="mr-status-line">조건에 맞는 오류 봉이 없어요.</p>}
      {visibleItems.length > 0 && <div className="mr-table-scroll"><table className="ds-table mr-badrow-table">
        <thead><tr><th>선택</th><th>종목 × 주기</th><th>날짜</th><th>문제</th><th>처리 상태</th><th>바로 처리</th><th>상세</th></tr></thead>
        <tbody>{visibleItems.map(item => {
          const refetch = refetchText(item);
          const where = [venueLabel(item.venue), item.market === "us" ? SESSION_LABEL[item.session] ?? item.session : "", candlePeriodLabel(item.period)].filter(Boolean).join(" · ");
          return <tr key={item.id} aria-selected={openId === item.id}>
            <td><label className="mr-checkbox-hit"><input type="checkbox" aria-label={`${item.symbol} ${item.date ?? "날짜 미확인"} 선택`} checked={!!selected[item.id]} disabled={busy} onChange={e => toggle(item, e.target.checked)} /></label></td>
            <td title={`${venueLabel(item.venue)} · 세션 ${SESSION_LABEL[item.session] ?? item.session}`}><strong>{nameOf(item) || item.symbol}</strong><br /><small className="ds-muted">{nameOf(item) ? `${item.symbol} · ` : ""}{where}</small></td>
            <td>{item.date ?? "날짜 미확인"}{isMinutePeriod(item.period) && item.timestamp !== null ? <small className="ds-muted"><br />{marketTime(item.timestamp, item.market, false)}</small> : null}</td>
            <td><strong>{problemText(item)}</strong><br /><small className="ds-muted">{impactText(item)}{item.conflict_count > 0 ? ` · 같은 시각 다른 원문 ${item.conflict_count}건 추가` : ""}</small></td>
            <td><span className={`ds-badge ${item.status === "resolved_by_provider" ? "ds-badge--success" : "ds-badge--muted"}`}>{STATUS_LABEL[item.status]}</span>{refetch && <><br /><small className="ds-muted">{refetch}</small></>}</td>
            <td>
              {item.status === "detected_unhandled" ? (
                <div className="mr-row-actions">
                  <button type="button" className="ds-btn ds-btn--secondary ds-btn--xs" disabled={busy} onClick={() => quickAction(item, "refetch")}>다시 받아 보기</button>
                  <small className="mr-caption">고쳐 보냈으면 채워집니다</small>
                  <button type="button" className="ds-btn ds-btn--secondary ds-btn--xs" disabled={busy} onClick={() => quickAction(item, "approve")}>빈 날로 확정</button>
                  <small className="mr-caption">더 시도하지 않습니다</small>
                </div>
              ) : item.status === "approved_excluded" ? (
                <div className="mr-row-actions">
                  <button type="button" className="ds-btn ds-btn--secondary ds-btn--xs" disabled={busy} onClick={() => quickAction(item, "revoke")}>빈 날 확정 취소</button>
                  <small className="mr-caption">미처리로 되돌립니다</small>
                </div>
              ) : <small className="mr-caption">증권사가 고쳐 보내 채워짐</small>}
            </td>
            <td><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" aria-expanded={openId === item.id} onClick={() => setOpenId(openId === item.id ? null : item.id)}>{openId === item.id ? "닫기" : "열기"}</button></td>
          </tr>;
        })}</tbody>
      </table></div>}
      <div className="mr-pagination">
        <span>페이지 {list.page} / {pages}</span>
        <div className="mr-inline-controls">
          {list.page > 1 ? <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={loading} onClick={() => setFilters({ ...filters, page: list.page - 1 })}>이전</button> : null}
          {list.page < pages ? <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={loading} onClick={() => setFilters({ ...filters, page: list.page + 1 })}>다음</button> : null}
        </div>
      </div>
    </section>}

    {openId && list && (() => {
      const open = resolveOpen(list, openId);
      return open
        ? <DetailPanel key={openId} item={open} name={nameOf(open)} detailRef={detailRef} />
        : <p role="status" className="mr-status-line">열어 둔 항목이 현재 목록에 없습니다(상태가 바뀌었거나 다른 쪽으로 이동). <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setOpenId(null)}>닫기</button></p>;
    })()}

    <ConfirmDialog
      open={confirm !== null}
      title={confirm === "approve" ? "빈 날로 확정할까요?" : confirm === "revoke" ? "빈 날 확정을 취소할까요?" : "다시 받아 볼까요?"}
      description={
        confirm === "approve" ? "이 행은 저장하지 않고 빈 날로 확정합니다. 더 시도하지 않습니다."
          : confirm === "revoke" ? "빈 날 확정을 취소하고 미처리로 되돌립니다. 저장 데이터는 바뀌지 않습니다."
          : confirm === "refetch" ? "공급자에서 해당 구간을 다시 받아 확인합니다. 고쳐 보냈으면 채워집니다. 값은 보정하지 않습니다."
          : ""
      }
      confirmLabel={busy ? "처리 중…" : "확인하고 실행"}
      cancelLabel="취소"
      busy={busy}
      onCancel={() => setConfirm(null)}
      onConfirm={() => { if (confirm) void run(confirm); }}
    >
      {confirm === "approve" || confirm === "revoke" || confirm === "refetch" ? (
        <div className="mr-stack">
          <p className="mr-caption">대상 {picked.length}건{picked.length > 20 ? ` · 20건 단위 ${Math.ceil(picked.length / 20)}개 묶음으로 자동 처리` : ""} · {first?.date ?? "날짜 미확인"} · {Array.from(new Set(picked.map(i => i.symbol))).join(", ")}</p>
          <p className="mr-caption">사유: {reason.trim()}</p>
        </div>
      ) : null}
    </ConfirmDialog>
  </div>;
}

function DetailPanel({ item, name, detailRef }: { item: PublicItem; name: string; detailRef: RefObject<HTMLElement | null> }) {
  const [neighbors, setNeighbors] = useState<Neighbors | null>(null);
  const [detail, setDetail] = useState<Detail | null>(null);
  const [history, setHistory] = useState<HistoryEvent[] | null>(null);
  const [nErr, setNErr] = useState(""); const [dErr, setDErr] = useState(""); const [hErr, setHErr] = useState("");
  const load = useCallback((signal: AbortSignal) => {
    getBadRowNeighbors(item.id, signal).then(n => { if (!signal.aborted) setNeighbors(n); }).catch(c => { if (!signal.aborted) setNErr(errorText(c)); });
    getBadRowDetail(item.id, "", signal).then(d => { if (!signal.aborted) { setDetail(d); setDErr(""); } }).catch(c => { if (!signal.aborted) setDErr(errorText(c)); });
    getBadRowHistory(item.id, "", signal).then(r => { if (!signal.aborted) { setHistory(r.events); setHErr(""); } }).catch(c => { if (!signal.aborted) setHErr(errorText(c)); });
  }, [item.id]);
  const stamp = `${item.revision}:${item.status}:${item.refetch?.state ?? ""}:${item.refetch?.completed_at ?? ""}`;
  useEffect(() => { const ctl = new AbortController(); load(ctl.signal); return () => ctl.abort(); }, [load, stamp]);
  const bad = new Set(item.problem_fields);
  const minute = isMinutePeriod(item.period);
  const ts = (t: number) => minute ? marketTime(t, item.market) : new Date(t * 1000).toISOString().slice(0, 10);
  const line = (key: string, label: string, c: { ts: number; open: number; high: number; low: number; close: number; volume: number } | null) =>
    <tr key={key}><td>{label}</td><td>{c ? ts(c.ts) : item.date ?? "날짜 미확인"}</td>
      {(["open", "high", "low", "close", "volume"] as const).map(f => <td key={f} className={!c && bad.has(f) ? "mr-compare-bad ds-t-right" : "ds-t-right"}>{c ? c[f].toLocaleString("ko-KR") : `${fmt(item.parsed_ohlcv[f])}${bad.has(f) ? " ⚠" : ""}`}</td>)}</tr>;
  return <section ref={detailRef} className="ds-card mr-card mr-stack" aria-label="상세">
    <h2 className="mr-section-title">{name ? `${name} (${item.symbol})` : item.symbol} · {item.date ?? "날짜 미확인"} 상세</h2>
    <p className="ds-muted" title={`${venueLabel(item.venue)} · 세션 ${item.session}`}><small>{venueLabel(item.venue)} · {item.market === "us" ? `${SESSION_LABEL[item.session] ?? item.session} · ` : ""}{candlePeriodLabel(item.period)}{minute && item.timestamp !== null ? ` · ${marketTime(item.timestamp, item.market)}` : ""}</small></p>
    <p><strong>{problemText(item)}</strong> — {impactText(item)}</p>
    {item.status === "detected_unhandled" && <p className="ds-muted"><small>미처리 상태여도 잘못된 가격은 백테스트에 반영되지 않으며, 이 날짜의 봉은 비어 있습니다.</small></p>}
    {item.correction && <p>정상값 저장 상태: {{ wal_pending: "저장 반영 중", finality_pending: "저장 완료", eligible_settled: "저장 완료" }[item.correction.state]}</p>}
    <p className="ds-muted"><small>최근 확인 {shortStatusTimestamp(item.last_checked_at, "확인 이력 없음")}</small></p>
    <h3 className="mr-section-title">앞뒤 3봉 비교 <small className="ds-muted">(참고용 · 보정 값으로 쓰지 않음)</small></h3>
    {nErr && <p role="alert" className="ds-negative">{nErr}</p>}
    {!neighbors && !nErr && <div className="mr-skeleton-block" aria-busy="true" aria-label="앞뒤 봉을 준비하고 있어요"><span className="mr-skeleton-line mr-skeleton-line--wide" /><span className="mr-skeleton-line mr-skeleton-line--short" /></div>}
    {neighbors && <div className="mr-table-scroll"><table className="ds-table">
      <thead><tr><th>위치</th><th>일시</th><th>시가</th><th>고가</th><th>저가</th><th>종가</th><th>거래량</th></tr></thead>
      <tbody>{neighbors.before.map((n, i) => line(`b${i}`, "앞", n.candle))}{line("self", "문제 봉", null)}{neighbors.after.map((n, i) => line(`a${i}`, "뒤", n.candle))}</tbody>
    </table>{neighbors.before.length + neighbors.after.length === 0 && <p>비교할 저장 봉이 없습니다.</p>}</div>}
    {dErr && <p role="alert" className="ds-negative">{dErr}</p>}
    {hErr && <p role="alert" className="ds-negative">{hErr}</p>}
    <details className="mr-details">
      <summary>처리 이력 {history ? `(${history.length}건)` : ""}</summary>
      {history?.length === 0 && <p>이력이 없습니다.</p>}
      <ul>{history?.map(e => <li key={e.sequence}>{shortStatusTimestamp(e.at)} · {e.kind}{e.reason ? ` · ${e.reason}` : ""}</li>)}</ul>
    </details>
    <details className="mr-details">
      <summary>기술 진단 원문 (개발자용)</summary>
      <div className="mr-details-body">
        <p><small className="ds-muted">공급자 {item.provider} · {item.tr_id} · 가격 기준 {item.price_basis}</small></p>
        <p className="mr-break">행 SHA-256: {item.raw_row_sha256}</p>
        {detail && <>
          <p className="mr-break">응답 SHA-256: {detail.observation.response_sha256} · 쪽 {detail.observation.source_evidence.page_index}{detail.observation.row_index !== null ? ` · 행 ${detail.observation.row_index}` : ""}</p>
          <pre className="mr-pre">{JSON.stringify(detail.observation.raw_row, null, 2)}</pre>
          {detail.conflicting_observations.map(o => <pre key={o.raw_row_sha256} className="mr-pre">{JSON.stringify(o.raw_row, null, 2)}</pre>)}
          {detail.decision && <p>현재 결정: {detail.decision.reason} ({shortStatusTimestamp(detail.decision.at)})</p>}
        </>}
      </div>
    </details>
  </section>;
}
