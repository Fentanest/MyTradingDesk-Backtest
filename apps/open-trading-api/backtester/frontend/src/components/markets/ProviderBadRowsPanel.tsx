"use client";

import Link from "next/link";
import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { ApiError } from "@/lib/api/client";
import { searchTargetSymbols } from "@/lib/api/collection-targets";
import { candleMarketLabel, candlePeriodLabel } from "@/lib/api/ingestion-observability";
import {
  changeBadRowsInChunks, dateFromYearsAgo, getBadRowDetail, getBadRowHistory, getBadRowNeighbors, getBadRows, getBadRowSummary, getRefetchStatus, workerNotice,
  type BadRowAction, type BadRowChunkProgress, type Detail, type Filters, type HistoryEvent, type ListPage, type Neighbors, type PublicItem, type Summary,
} from "@/lib/api/provider-bad-rows";
import { formatOperatorError } from "@/lib/api/system-status";
import { filtersFromSearch, keepSelection, refreshList, resolveOpen, symbolQueryFor } from "@/lib/api/provider-bad-rows-view";
import { statusTimestamp as fullTimestamp } from "@/lib/display";
import { useSymbolNames } from "@/lib/use-symbol-names";

const STATUS_LABEL: Record<string, string> = { detected_unhandled: "미처리", approved_excluded: "제외 확정", resolved_by_provider: "정정 저장 완료" };
const FIELD_LABEL: Record<string, string> = {
  open: "시가", high: "고가", low: "저가", close: "종가", volume: "거래량",
  // KIS 원문 필드 이름(예: stck_oprc)은 표시용으로만 한국어 이름에 매핑한다. 원문 JSON은 그대로 둔다.
  stck_oprc: "시가", stck_hgpr: "고가", stck_lwpr: "저가", stck_clpr: "종가", stck_prpr: "현재가",
  acml_vol: "거래량", cntg_vol: "거래량",
};
const KIND_LABEL: Record<string, string> = {
  nonpositive_timestamp: "시각 오류", timestamp_not_strictly_increasing: "시각 순서 오류", nonfinite_price: "가격 숫자 아님", nonpositive_price: "가격 0 이하",
  nonfinite_volume: "거래량 숫자 아님", negative_volume: "거래량 음수", ohlc_outside_range: "고가·저가 범위 위반",
};
const QUICK_KINDS: Array<[string, string]> = [
  ["nonpositive_price", "가격 0 이하"],
  ["ohlc_outside_range", "고가·저가 범위 위반"],
  ["nonpositive_timestamp", "시각 오류"],
  ["negative_volume", "거래량 음수"],
];
const REASON_PRESETS = ["증권사 원천 이상치 결손 확정", "상장 초기/구형 데이터 오류 제외", "증권사 정정 여부 재조회"];
const REFETCH_LABEL: Record<string, string> = { queued: "등록됨", running: "진행 중", completed: "완료", failed: "실패", deferred: "창 대기", unconfirmed: "미확인" };
const OUTCOME_LABEL: Record<string, string> = {
  still_invalid: "계속 불량", normal_stored_wal_pending: "정상값 저장 · 저장 반영 중", normal_stored_finality_pending: "정상값 저장 · 저장 완료", resolved_by_provider: "정정 저장 완료",
  row_absent: "원문 미출현", range_not_reached: "범위 미도달", provider_retention_expired: "공급자 보관 기간 만료", blocked: "차단", failed: "실패",
};
const fmt = (v: number | null) => v === null ? "해석 불가" : v.toLocaleString("ko-KR", { maximumFractionDigits: 6 });
/** Market-zone clock for a normalized absolute minute label, plus the original label. */
const marketTime = (ts: number, market: "kr" | "us", withLabel = true) => {
  const text = new Intl.DateTimeFormat("sv-SE", { timeZone: market === "us" ? "America/New_York" : "Asia/Seoul", year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hour12: false }).format(new Date(ts * 1000));
  return `${text} ${market === "us" ? "ET(미국 동부)" : "KST"}${withLabel ? ` · 라벨 ${ts}` : ""}`;
};
const VENUES: Record<string, string[]> = { kr: ["krx", "nxt", "unified"], us: ["us"] };
const SESSIONS: Record<string, string[]> = { kr: ["J", "NX", "UN"], us: ["premarket", "regular", "after", "daytime"] };
const US_MINUTE_PERIODS = ["1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m"];
const isMinutePeriod = (period: string) => US_MINUTE_PERIODS.includes(period);
const kindText = (k: string) => KIND_LABEL[k] ?? "기타 오류";
const SESSION_LABEL: Record<string, string> = { J: "한국거래소", NX: "넥스트레이드", UN: "통합", regular: "정규장", premarket: "프리마켓", after: "애프터마켓", daytime: "주간거래" };
/** `11/03 19:44` (KST) from the shared full timestamp; invalid values keep the shared fallback. */
const statusTimestamp = (value: unknown, fallback = "미확인") => { const t = fullTimestamp(value, ""); return t ? `${t.slice(5, 7)}/${t.slice(8, 10)} ${t.slice(11, 16)}` : fallback; };
const venueLabel = (v: string) => v === "unified" ? "통합" : candleMarketLabel(v) === "시장 미확인" ? v : candleMarketLabel(v);
const row = { display: "flex", flexWrap: "wrap", gap: 8, alignItems: "center", minWidth: 0 } as const;

/** Human summary such as `고가 504가 시가 4,700보다 낮음`. Only describes what the typed fields prove. */
export function problemText(item: PublicItem): string {
  const p = item.parsed_ohlcv;
  if (item.violation_kinds.includes("ohlc_outside_range") && p.high !== null && p.open !== null && p.close !== null && p.low !== null) {
    const others = [["시가", p.open], ["종가", p.close], ["저가", p.low]] as const;
    const top = others.reduce((a, b) => b[1] > a[1] ? b : a);
    if (p.high < top[1]) return `고가 ${fmt(p.high)}가 ${top[0]} ${fmt(top[1])}보다 낮음`;
    const lows = [["시가", p.open], ["종가", p.close], ["고가", p.high]] as const;
    const bottom = lows.reduce((a, b) => b[1] < a[1] ? b : a);
    if (p.low > bottom[1]) return `저가 ${fmt(p.low)}가 ${bottom[0]} ${fmt(bottom[1])}보다 높음`;
  }
  const fields = item.problem_fields.map(f => FIELD_LABEL[f] ?? FIELD_LABEL[f.toLowerCase()] ?? f).join("·");
  return [item.violation_kinds.map(kindText).join(", "), fields && `(${fields})`].filter(Boolean).join(" ");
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
    if (cause.statusCode === 501) return "다시 받아보기는 아직 서버에 연결되지 않았습니다. 요청은 등록되지 않았습니다.";
    if (cause.statusCode === 503) return "오류 행 저장소를 읽지 못했습니다. 빈 목록이 아닙니다. 잠시 후 다시 확인해 주세요.";
    if (cause.statusCode === 502) return "서버 연결에 실패했습니다. 빈 목록이 아닙니다.";
    if (cause.statusCode === 429) return "요청 한도(작업 종류별 분당 6회) 또는 재확인 한도를 넘었습니다. 잠시 후 다시 시도해 주세요.";
    if (cause.statusCode === 409) {
      const error = (cause.payload as { error?: { code?: string; message?: string } } | undefined)?.error;
      if (error?.code === "collectors_paused_or_maintenance") return "수집 정지 또는 점검 중이라 등록되지 않았습니다. 수집 재개 후 다시 시도해 주세요.";
      if (error?.code === "not_collected") return `수집 정책으로 다시 받아보기가 등록되지 않았습니다. ${error.message ?? ""}`.trim();
      return "항목이 바뀌었거나 이미 처리 중입니다. 목록을 새로고침한 뒤 다시 확인해 주세요.";
    }
  }
  return formatOperatorError(cause);
}

export function ProviderBadRowsPanel() {
  const [token, setToken] = useState("");
  const [filters, setFilters] = useState<Filters>({ market: "kr", status: "detected_unhandled" });
  const [draft, setDraft] = useState<Filters>(filters);
  const [list, setList] = useState<ListPage | null>(null);
  const [summary, setSummary] = useState<Summary | null>(null);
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

  useEffect(() => { void import("./markets-redesign.css"); }, []);
  useEffect(() => { const f = filtersFromSearch(window.location.search); setFilters(f); setDraft(f); setSymbolQuery(symbolQueryFor(f)); setShowMore(!!(f.violation_kind || f.venue || f.session || f.date_from || f.date_to)); setReady(true); }, []);

  useEffect(() => {
    if (!ready) return;
    const ctl = new AbortController();
    setLoading(true); setError(""); setList(null); setSelected({}); setOpenId(null);
    getBadRows(filters, ctl.signal).then(setList).catch(c => { if (!ctl.signal.aborted) setError(errorText(c)); }).finally(() => { if (!ctl.signal.aborted) setLoading(false); });
    return () => ctl.abort();
  }, [filters, revision, ready]);

  useEffect(() => {
    if (!ready) return;
    let active = true; let timer: ReturnType<typeof setTimeout>; let ctl = new AbortController();
    const load = async () => {
      if (document.visibilityState === "visible") {
        ctl = new AbortController();
        try { const s = await getBadRowSummary({ market: filters.market }, ctl.signal); if (active) { setSummary(s); setSummaryError(""); } }
        catch (c) { if (active && !ctl.signal.aborted) { setSummary(null); setSummaryError(errorText(c)); } }
      }
      if (active) timer = setTimeout(load, 60000);
    };
    setSummary(null); void load();
    return () => { active = false; clearTimeout(timer); ctl.abort(); };
  }, [filters.market, revision, ready]);

  // Silent refresh bound to the current filters/market: a filter or market change (or unmount)
  // aborts it and a late response is dropped. Selections whose revision/raw/status changed are
  // dropped, never silently rebound.
  const handledTick = useRef(0);
  useEffect(() => {
    if (!ready || tick === 0 || handledTick.current === tick) return;
    handledTick.current = tick;
    const ctl = new AbortController();
    refreshList(filters, ctl.signal, next => {
      setList(next); setError("");
      setSelected(prev => { const { kept, dropped } = keepSelection(prev, next.items); if (dropped) setConfirm(null); return kept; });
    }).catch(c => { if (!ctl.signal.aborted) setError(errorText(c)); });
    return () => ctl.abort();
  }, [tick, ready, filters, revision]);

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
        if (token) await Promise.allSettled(ids.slice(0, 20).map(id => getRefetchStatus(id, token, ctl.signal)));
        if (active && !ctl.signal.aborted) setTick(v => v + 1);
      }
      if (active) loop();
    }, ids.length ? 5000 : 60000); };
    loop();
    return () => { active = false; clearTimeout(timer); ctl.abort(); };
  }, [ready, activeKey, token]);

  // Names come from the shared symbol catalog (module cache + in-flight dedup); a miss shows the code only.
  const lookupName = useSymbolNames((list?.items ?? []).map(i => ({ market: i.market, code: i.symbol })));
  const nameOf = (i: PublicItem) => lookupName(i.market, i.symbol);

  const picked = Object.values(selected);
  const first = picked[0];
  const recentCutoff = dateFromYearsAgo(3);
  const canAct = (action: BadRowAction) => picked.length > 0 && !!token && !busy
    && picked.every(i => action === "approve" ? i.status === "detected_unhandled" : action === "revoke" ? i.status === "approved_excluded" : i.status !== "resolved_by_provider");

  function toggle(item: PublicItem, on: boolean) {
    setConfirm(null);
    setSelected(prev => { const next = { ...prev }; if (on) next[item.id] = item; else delete next[item.id]; return next; });
  }

  function applyQuick(patch: Partial<Filters>) {
    const next = { ...draft, ...patch, page: 1 };
    setConfirm(null); setCandidates([]); setDraft(next); setFilters(next);
  }

  async function run(action: BadRowAction) {
    if (lock.current || !canAct(action) || !reason.trim()) return;
    lock.current = true; setBusy(true); setError(""); setNotice(""); setChunkProgress(null);
    const sig = `${action}|${picked.map(i => `${i.id}:${i.revision}`).sort().join(",")}|${reason.trim()}`;
    // Same request after an ambiguous failure reuses its idempotency key.
    const key = pending.current?.sig === sig ? pending.current.key : `badrow-${crypto.randomUUID()}`;
    pending.current = { key, sig };
    let latestProgress: BadRowChunkProgress | null = null;
    try {
      await changeBadRowsInChunks(action, token, picked.map(i => ({ id: i.id, revision: i.revision, raw_row_sha256: i.raw_row_sha256 })), reason, key, progress => { latestProgress = progress; setChunkProgress(progress); });
      pending.current = null;
      setNotice(`${picked.length}건 ${action === "approve" ? "예외 처리" : action === "revoke" ? "예외 취소" : "다시 받아보기 등록"} 완료`);
      setConfirm(null); setReason(""); setRevision(v => v + 1);
    } catch (c) {
      if (c instanceof ApiError && c.statusCode < 500) pending.current = null;
      const failedProgress = latestProgress as BadRowChunkProgress | null;
      const failed = failedProgress?.failedChunk ? ` (청크 ${failedProgress.failedChunk}/${failedProgress.totalChunks}에서 실패)` : "";
      setError(`${errorText(c)}${failed}`); setConfirm(null);
    } finally { lock.current = false; setBusy(false); }
  }

  async function applyDraft() {
    const text = symbolQuery.trim(); setCandidates([]);
    const seq = ++draftSeq.current; const market = draft.market;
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
  const setMarket = (market: "kr" | "us") => { draftSeq.current++; const next = { market, status: draft.status }; setSymbolQuery(""); setCandidates([]); setDraft(next); setFilters(next); };
  const pages = list ? Math.max(1, Math.ceil(list.total / list.page_size)) : 1;
  const stale = summary && Date.now() - Date.parse(summary.checked_at) > 10 * 60 * 1000;
  const r = summary?.refetch;

  const tile = (label: string, value: number, unit: string, sub?: string, tone?: "danger" | "success") =>
    <div className="ds-stat" key={label} style={{ minWidth: 0 }}>
      <span className="ds-stat-label">{label}</span>
      <span className="ds-stat-value" style={tone && value > 0 ? { color: tone === "danger" ? "var(--ds-danger)" : "var(--ds-success)" } : undefined}>{value.toLocaleString("ko-KR")}<small style={{ fontSize: 13, fontWeight: 500 }}> {unit}</small></span>
      {sub && <small className="ds-muted">{sub}</small>}
    </div>;
  const warn = summary && (stale || summary.old_unhandled_count > 0 || (r && (!r.connected || workerNotice(r, summary.checked_at) === "stopped" || r.failure_count > 0)));
  const progressChunk = chunkProgress && busy ? Math.min(chunkProgress.totalChunks, chunkProgress.completedChunks + 1) : chunkProgress?.completedChunks ?? 0;
  const progressRangeStart = chunkProgress ? Math.min(chunkProgress.totalItems, chunkProgress.processedItems + 1) : 0;
  const progressRangeEnd = chunkProgress ? Math.min(chunkProgress.totalItems, chunkProgress.processedItems + 20) : 0;

  return <div data-market={draft.market === "us" ? "us" : "kr"} className="mr-page mr-page--narrow">
    <header className="mr-header">
      <div>
        <h1>오류·누락 봉 점검</h1>
        <p className="ds-muted" style={{ margin: "4px 0 0" }}>증권사가 보낸 원본 봉의 오류와 누락을 확인합니다. 잘못된 봉은 저장소 진입 전에 자동 차단되므로 미처리 상태여도 백테스트 가격은 오염되지 않습니다.</p>
      </div>
      <div className="mr-header-actions">
        <Link className="ds-btn ds-btn--secondary ds-btn--sm" href="/markets/candle-reimport">데이터 다시 받기</Link>
        <details className="mr-details mr-auth" style={{ padding: 0, border: 0, background: "transparent" }}>
          <summary>고급 인증 (운영자 토큰)</summary>
          <label style={{ ...row, flexWrap: "nowrap", marginTop: 6 }}><span className="ds-muted">운영자 토큰</span>
            <input className="ds-input" type="password" autoComplete="off" aria-label="공급자 오류 운영자 토큰" placeholder="처리·원문 열람 시 입력" value={token} onChange={e => setToken(e.target.value)} style={{ width: 220, maxWidth: "100%" }} />
          </label>
        </details>
      </div>
    </header>

    <div className="mr-banner mr-banner--safe" role="note" aria-label="백테스트 오염 자동 차단 안내">
      <div className="mr-banner-body">
        <strong>백테스트 오염 자동 차단됨</strong>
        <p className="mr-muted">고가가 저가보다 낮거나 가격이 0 이하인 등 물리적으로 잘못된 봉은 저장소에 들어오기 전에 자동으로 걸러집니다. 미처리 상태로 두어도 잘못된 가격이 백테스트에 섞이지 않으며, 해당 날짜의 봉만 비어 있음을 결과에서 알려줍니다.</p>
      </div>
    </div>

    <div className="mr-row mr-row--between">
      <div role="tablist" aria-label="시장" className="mr-row">
        {(["kr", "us"] as const).map(m => <button key={m} type="button" role="tab" aria-selected={filters.market === m} className={`ds-btn ${filters.market === m ? "ds-btn--primary" : "ds-btn--secondary"}`} onClick={() => setMarket(m)}>{m === "kr" ? "국내 주식" : "미국 주식"}</button>)}
      </div>
    </div>

    <section className="ds-card mr-card" aria-label="요약">
      {summaryError && <p role="alert" className="ds-negative">요약을 불러오지 못했습니다. {summaryError}</p>}
      {!summary && !summaryError && <p role="status">요약 불러오는 중…</p>}
      {summary && <>
        <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(160px, 1fr))", gap: 16 }}>
          {tile("미처리 오류", summary.unhandled_count, "건", "아직 처리하지 않은 항목", "danger")}
          {tile("미처리 빈칸", summary.unhandled_gap_count, "곳", "봉이 없는 날짜·주기 수")}
          {tile("제외 확정", summary.approved_excluded_count, "건", `확정 결손 ${summary.approved_excluded_gap_count.toLocaleString("ko-KR")}곳`)}
          {tile("정상화", summary.resolved_count, "건", "공급자 정정 저장 (현재 누계)", "success")}
          {summary.unknown_gap_count > 0 && tile("날짜 미확인", summary.unknown_gap_count, "건")}
        </div>
        <p className="ds-muted" style={{ margin: "12px 0 0" }}><small>확인 {statusTimestamp(summary.checked_at)} · 같은 빈칸에 여러 항목이 있을 수 있어 항목 수와 빈칸 수는 다릅니다.</small></p>
        {warn && <div style={{ marginTop: 8 }}>
          {stale && <p role="alert" className="ds-negative" style={{ margin: "4px 0" }}>요약이 10분 넘게 갱신되지 않았습니다. 오래된 데이터일 수 있습니다.</p>}
          {summary.old_unhandled_count > 0 && <p role="alert" className="ds-negative" style={{ margin: "4px 0" }}>7일 이상 방치된 미처리 {summary.old_unhandled_count}건이 있습니다.</p>}
          {r && !r.connected && <p role="status" style={{ margin: "4px 0" }}>자동 다시 받기가 서버에 연결되어 있지 않습니다. 예외 처리·취소만 사용할 수 있습니다.</p>}
          {r && workerNotice(r, summary.checked_at) === "stopped" && <p role="alert" className="ds-negative" style={{ margin: "4px 0" }} title={`상태 값: ${r.worker_status}`}>자동 확인 작업이 동작 중이 아닙니다.</p>}
          {r && r.failure_count > 0 && <p role="alert" className="ds-negative" style={{ margin: "4px 0" }}>자동 확인 실패 {r.failure_count}건 · 마지막 실패 {statusTimestamp(r.last_failure_at)}</p>}
        </div>}
        {r && <details className="mr-details" style={{ marginTop: 8 }}><summary>자동 다시 받기 현황</summary>
          {workerNotice(r, summary.checked_at) === "booting" && <p role="status" className="ds-muted">자동 확인 작업이 기동 대기 중입니다. 첫 확인 주기(최대 약 1분) 전까지 정상일 수 있습니다.</p>}
          <p className="ds-muted">확인 대기 {r.due_count} · 등록 {r.queued_count} · 진행 {r.running_count} · 지연 {r.delayed_count} · 마지막 시도 {statusTimestamp(r.last_attempt_at)}</p>
        </details>}
      </>}
    </section>

    <form className="ds-card mr-card" aria-label="필터" onSubmit={e => { e.preventDefault(); void applyDraft(); }}>
      <div className="mr-chip-row" aria-label="빠른 필터" style={{ marginBottom: 12 }}>
        <button type="button" className={`mr-chip ${draft.date_from === recentCutoff ? "mr-chip--active" : ""}`} aria-pressed={draft.date_from === recentCutoff} onClick={() => applyQuick({ date_from: draft.date_from === recentCutoff ? undefined : recentCutoff })}>최근 3년 오류만</button>
        <button type="button" className={`mr-chip ${draft.period === "D" ? "mr-chip--active" : ""}`} aria-pressed={draft.period === "D"} onClick={() => applyQuick({ period: draft.period === "D" ? undefined : "D" })}>일봉만</button>
        <span className="mr-caption" style={{ alignSelf: "center" }}>오류 유형별</span>
        {QUICK_KINDS.map(([kind, label]) => <button key={kind} type="button" className={`mr-chip ${draft.violation_kind === kind ? "mr-chip--active" : ""}`} aria-pressed={draft.violation_kind === kind} onClick={() => applyQuick({ violation_kind: draft.violation_kind === kind ? undefined : kind })}>{label}</button>)}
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
        <label className="ds-stack" style={{ flex: "1 1 220px" }}>종목 (이름·코드)
          <input className="ds-input" value={symbolQuery} onChange={e => { setSymbolQuery(e.target.value); setCandidates([]); }} /></label>
        <button className="ds-btn ds-btn--primary" disabled={loading}>조회</button>
        <button type="button" className="ds-btn ds-btn--secondary" disabled={loading || busy} onClick={() => setRevision(v => v + 1)}>새로고침</button>
        <button type="button" className="ds-btn ds-btn--secondary" aria-expanded={showMore} onClick={() => setShowMore(v => !v)}>{showMore ? "접기" : "더 보기"}</button>
      </div>
      {showMore && <div className="mr-row mr-row--end" style={{ marginTop: 12 }}>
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
      {candidates.length > 0 && <div role="group" aria-label="종목 후보" style={{ ...row, marginTop: 12 }}>{candidates.map(c => <button type="button" key={c.code} className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { setSymbolQuery(c.code); setCandidates([]); setFilters({ ...draft, symbol: c.code, page: 1 }); }}>{c.name} {c.code}</button>)}</div>}
    </form>

    {loading && <p role="status">불러오는 중…</p>}
    {error && <p role="alert" className="ds-negative">{error}</p>}
    {notice && <p role="status">{notice}</p>}

    {picked.length === 0
      ? <p className="ds-muted" aria-label="처리 작업" style={{ margin: 0 }}>행을 선택하면 예외 처리·다시 받아보기를 할 수 있습니다. 날짜·주기가 다른 항목도 함께 선택할 수 있으며 20건 단위로 자동 나누어 처리합니다.</p>
      : <section className="ds-card mr-card" style={{ borderColor: "var(--ds-primary)", display: "grid", gap: 10 }} aria-label="처리 작업">
        <div className="mr-row">
          <strong>선택 {picked.length}건{first?.date ? ` · ${first.date}${picked.length > 1 ? " 외" : ""}` : ""}</strong>
          <input className="ds-input" aria-label="처리 사유" placeholder="사유 (필수, 1000자 이하)" value={reason} onChange={e => { setReason(e.target.value); setConfirm(null); }} style={{ flex: "1 1 240px" }} />
          <button className="ds-btn ds-btn--primary" disabled={!canAct("approve") || !reason.trim()} onClick={() => setConfirm("approve")}>예외 처리</button>
          <button className="ds-btn ds-btn--secondary" disabled={!canAct("revoke") || !reason.trim()} onClick={() => setConfirm("revoke")}>예외 취소</button>
          <button className="ds-btn ds-btn--secondary" disabled={!canAct("refetch") || !reason.trim()} onClick={() => setConfirm("refetch")}>다시 받아보기</button>
          <button className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { setSelected({}); setConfirm(null); }}>선택 해제</button>
        </div>
        <div className="mr-chip-row" aria-label="사유 프리셋">
          <span className="mr-caption" style={{ alignSelf: "center" }}>사유 프리셋</span>
          {REASON_PRESETS.map(preset => <button key={preset} type="button" className={`mr-chip ${reason === preset ? "mr-chip--active" : ""}`} aria-pressed={reason === preset} onClick={() => { setReason(preset); setConfirm(null); }}>{preset}</button>)}
        </div>
        {chunkProgress ? <div className="mr-progress-panel" role="status" aria-label="일괄 처리 진행">
          <strong>{busy ? `청크 ${progressChunk} / ${chunkProgress.totalChunks} 처리 중 (${progressRangeStart}~${progressRangeEnd} / ${chunkProgress.totalItems}건)` : `청크 ${chunkProgress.completedChunks} / ${chunkProgress.totalChunks} 완료 (${chunkProgress.processedItems} / ${chunkProgress.totalItems}건)`}</strong>
          <progress max={Math.max(1, chunkProgress.totalItems)} value={chunkProgress.processedItems} style={{ width: "100%" }} />
        </div> : null}
        {confirm && <div role="alertdialog" aria-label="처리 확인" className="ds-card ds-card--sunken" style={{ padding: 12 }}>
          <p>{confirm === "approve" ? "이 행은 저장하지 않고 결손으로 확정합니다." : confirm === "revoke" ? "제외 확정을 취소하고 미처리로 되돌립니다. 저장 데이터는 바뀌지 않습니다." : "공급자에서 해당 구간을 다시 받아 확인합니다. 값은 보정하지 않습니다."}</p>
          <p>대상 {picked.length}건{picked.length > 20 ? ` · 20건 단위 ${Math.ceil(picked.length / 20)}개 청크로 자동 처리` : ""} · {first?.date ?? "날짜 미확인"} · {Array.from(new Set(picked.map(i => i.symbol))).join(", ")}</p>
          <p>사유: {reason.trim()}</p>
          <div style={row}>
            <button className="ds-btn ds-btn--primary" disabled={busy} autoFocus onClick={() => void run(confirm)}>{busy ? "처리 중…" : "확인하고 실행"}</button>
            <button className="ds-btn ds-btn--secondary" disabled={busy} onClick={() => setConfirm(null)}>취소</button>
          </div>
        </div>}
        {!token && <p className="ds-muted" style={{ margin: 0 }}>처리와 원문·이력 열람에는 고급 인증의 운영자 토큰이 필요합니다.</p>}
      </section>}

    {list && <section className="ds-card mr-card" aria-label="오류 행 목록">
      <div className="mr-row mr-row--between" style={{ marginBottom: 8 }}>
        <strong>오류·누락 봉 {list.total.toLocaleString("ko-KR")}건</strong>
        <span className="ds-muted"><small>{list.page}/{pages}쪽 · 미처리 항목은 이미 저장이 차단되어 백테스트 가격을 오염시키지 않습니다</small></span>
      </div>
      {list.total === 0 && <p>조건에 맞는 오류 행이 없습니다.</p>}
      {list.total > 0 && <div className="mr-table-scroll"><table className="ds-table" style={{ width: "100%" }}>
        <thead><tr><th style={{ width: 40 }}>선택</th><th>종목</th><th>날짜</th><th>문제</th><th>상태</th><th style={{ width: 70 }}>상세</th></tr></thead>
        <tbody>{list.items.map(item => {
          const refetch = refetchText(item);
          const where = [venueLabel(item.venue), item.market === "us" ? SESSION_LABEL[item.session] ?? item.session : "", candlePeriodLabel(item.period)].filter(Boolean).join(" · ");
          return <tr key={item.id} aria-selected={openId === item.id} style={selected[item.id] ? { background: "var(--ds-surface-sunken)" } : undefined}>
            <td><input type="checkbox" aria-label={`${item.symbol} ${item.date ?? "날짜 미확인"} 선택`} checked={!!selected[item.id]} disabled={busy} onChange={e => toggle(item, e.target.checked)} /></td>
            <td title={`${venueLabel(item.venue)} · 세션 ${SESSION_LABEL[item.session] ?? item.session}`}><strong>{nameOf(item) || item.symbol}</strong><br /><small className="ds-muted">{nameOf(item) ? `${item.symbol} · ` : ""}{where}</small></td>
            <td style={{ fontVariantNumeric: "tabular-nums" }}>{item.date ?? "날짜 미확인"}{isMinutePeriod(item.period) && item.timestamp !== null ? <small className="ds-muted"><br />{marketTime(item.timestamp, item.market, false)}</small> : null}</td>
            <td><span style={{ fontWeight: 600 }}>{problemText(item)}</span><br /><small className="ds-muted">{impactText(item)}{item.conflict_count > 0 ? ` · 같은 시각 다른 원문 ${item.conflict_count}건 추가` : ""}</small></td>
            <td><span className={`ds-badge ${item.status === "detected_unhandled" ? "ds-badge--warning" : item.status === "resolved_by_provider" ? "ds-badge--success" : "ds-badge--muted"}`}>{STATUS_LABEL[item.status]}</span>{refetch && <><br /><small className="ds-muted">{refetch}</small></>}</td>
            <td><button className="ds-btn ds-btn--secondary ds-btn--sm" aria-expanded={openId === item.id} onClick={() => setOpenId(openId === item.id ? null : item.id)}>{openId === item.id ? "닫기" : "열기"}</button></td>
          </tr>;
        })}</tbody>
      </table></div>}
      <div style={{ ...row, marginTop: 12 }}>
        <button className="ds-btn ds-btn--secondary" disabled={loading || list.page <= 1} onClick={() => setFilters({ ...filters, page: list.page - 1 })}>이전</button>
        <button className="ds-btn ds-btn--secondary" disabled={loading || list.page >= pages} onClick={() => setFilters({ ...filters, page: list.page + 1 })}>다음</button>
      </div>
    </section>}

    {openId && list && (() => {
      const open = resolveOpen(list, openId);
      return open
        ? <DetailPanel key={openId} item={open} token={token} name={nameOf(open)} detailRef={detailRef} />
        : <p role="status">열어 둔 항목이 현재 목록에 없습니다(상태가 바뀌었거나 다른 쪽으로 이동). <button className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setOpenId(null)}>닫기</button></p>;
    })()}
  </div>;
}

function DetailPanel({ item, token, name, detailRef }: { item: PublicItem; token: string; name: string; detailRef: RefObject<HTMLElement | null> }) {
  const [neighbors, setNeighbors] = useState<Neighbors | null>(null);
  const [detail, setDetail] = useState<Detail | null>(null);
  const [history, setHistory] = useState<HistoryEvent[] | null>(null);
  const [nErr, setNErr] = useState(""); const [dErr, setDErr] = useState("");
  const load = useCallback((signal: AbortSignal) => {
    getBadRowNeighbors(item.id, signal).then(setNeighbors).catch(c => { if (!signal.aborted) setNErr(errorText(c)); });
    if (!token) return;
    getBadRowDetail(item.id, token, signal).then(d => { setDetail(d); setDErr(""); }).catch(c => { if (!signal.aborted) setDErr(errorText(c)); });
    getBadRowHistory(item.id, token, signal).then(r => setHistory(r.events)).catch(c => { if (!signal.aborted) setDErr(errorText(c)); });
  }, [item.id, token]);
  const stamp = `${item.revision}:${item.status}:${item.refetch?.state ?? ""}:${item.refetch?.completed_at ?? ""}`;
  useEffect(() => { const ctl = new AbortController(); load(ctl.signal); return () => ctl.abort(); }, [load, stamp]);
  const bad = new Set(item.problem_fields);
  const minute = isMinutePeriod(item.period);
  const ts = (t: number) => minute ? marketTime(t, item.market) : new Date(t * 1000).toISOString().slice(0, 10);
  const line = (key: string, label: string, c: { ts: number; open: number; high: number; low: number; close: number; volume: number } | null) =>
    <tr key={key}><td>{label}</td><td>{c ? ts(c.ts) : item.date ?? "날짜 미확인"}</td>
      {(["open", "high", "low", "close", "volume"] as const).map(f => <td key={f} className={!c && bad.has(f) ? "mr-compare-bad" : undefined} style={{ textAlign: "right", fontVariantNumeric: "tabular-nums", ...(!c && bad.has(f) ? { background: "color-mix(in srgb, var(--ds-danger) 15%, transparent)", fontWeight: 700 } : {}) }}>{c ? c[f].toLocaleString("ko-KR") : `${fmt(item.parsed_ohlcv[f])}${bad.has(f) ? " ⚠" : ""}`}</td>)}</tr>;
  return <section ref={detailRef} className="ds-card mr-card" aria-label="상세">
    <h2 style={{ margin: 0 }}>{name ? `${name} (${item.symbol})` : item.symbol} · {item.date ?? "날짜 미확인"} 상세</h2>
    <p className="ds-muted" title={`${venueLabel(item.venue)} · 세션 ${item.session}`}><small>{venueLabel(item.venue)} · {item.market === "us" ? `${SESSION_LABEL[item.session] ?? item.session} · ` : ""}{candlePeriodLabel(item.period)}{minute && item.timestamp !== null ? ` · ${marketTime(item.timestamp, item.market)}` : ""}</small></p>
    <p><strong>{problemText(item)}</strong> — {impactText(item)}</p>
    {item.status === "detected_unhandled" && <p className="ds-muted"><small>미처리 상태여도 잘못된 가격은 백테스트에 반영되지 않으며, 이 날짜의 봉은 비어 있습니다.</small></p>}
    {item.correction && <p>정상값 저장 상태: {{ wal_pending: "저장 반영 중", finality_pending: "저장 완료", eligible_settled: "저장 완료" }[item.correction.state]}</p>}
    <p className="ds-muted"><small>최근 확인 {statusTimestamp(item.last_checked_at, "확인 이력 없음")}</small></p>
    <h3>앞뒤 3봉 비교 <small className="ds-muted">(참고용 · 보정 값으로 쓰지 않음)</small></h3>
    {nErr && <p role="alert" className="ds-negative">{nErr}</p>}
    {!neighbors && !nErr && <p role="status">불러오는 중…</p>}
    {neighbors && <div className="mr-table-scroll"><table className="ds-table" style={{ width: "100%" }}>
      <thead><tr><th>위치</th><th>일시</th><th>시가</th><th>고가</th><th>저가</th><th>종가</th><th>거래량</th></tr></thead>
      <tbody>{neighbors.before.map((n, i) => line(`b${i}`, "앞", n.candle))}{line("self", "문제 봉", null)}{neighbors.after.map((n, i) => line(`a${i}`, "뒤", n.candle))}</tbody>
    </table>{neighbors.before.length + neighbors.after.length === 0 && <p>비교할 저장 봉이 없습니다.</p>}</div>}
    {!token && <p className="ds-muted">고급 인증의 운영자 토큰을 입력하면 원문과 처리 이력을 볼 수 있습니다.</p>}
    {dErr && <p role="alert" className="ds-negative">{dErr}</p>}
    <details className="mr-details">
      <summary>처리 이력 {history ? `(${history.length}건)` : ""}</summary>
      {history?.length === 0 && <p>이력이 없습니다.</p>}
      <ul>{history?.map(e => <li key={e.sequence}>{statusTimestamp(e.at)} · {e.kind}{e.reason ? ` · ${e.reason}` : ""}</li>)}</ul>
    </details>
    <details className="mr-details">
      <summary>기술 진단 원문 (개발자용)</summary>
      <div className="mr-details-body">
        <p style={{ margin: 0 }}><small className="ds-muted">공급자 {item.provider} · {item.tr_id} · 가격 기준 {item.price_basis}</small></p>
        <p style={{ wordBreak: "break-all", margin: 0 }}>행 SHA-256: {item.raw_row_sha256}</p>
        {detail && <>
          <p style={{ wordBreak: "break-all", margin: 0 }}>응답 SHA-256: {detail.observation.response_sha256} · 쪽 {detail.observation.source_evidence.page_index}{detail.observation.row_index !== null ? ` · 행 ${detail.observation.row_index}` : ""}</p>
          <pre className="mr-pre" style={{ margin: 0 }}>{JSON.stringify(detail.observation.raw_row, null, 2)}</pre>
          {detail.conflicting_observations.map(o => <pre key={o.raw_row_sha256} className="mr-pre" style={{ margin: 0 }}>{JSON.stringify(o.raw_row, null, 2)}</pre>)}
          {detail.decision && <p style={{ margin: 0 }}>현재 결정: {detail.decision.reason} ({statusTimestamp(detail.decision.at)})</p>}
        </>}
      </div>
    </details>
  </section>;
}
