"use client";

/** OBS-W23: 보류된 수집 항목을 좌표(종목·주기·구간) 단위로 본다. BT70-B5: 운영자 토큰이 있을 때만
 * 단건·일괄(최대 20건) 재수집을 기존 단건 내구 계약으로 요청한다. 건수는 부모가 이미 폴링하는 summary(observations)만 재사용하고 독립 폴링을 만들지 않는다. */
import Link from "next/link";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import { useCallback, useEffect, useRef, useState } from "react";
import { ApiError } from "@/lib/api/client";
import { INGESTION_TIMEFRAMES } from "@/lib/api/ingestion-controls";
import {
  candleMarketLabel, candlePeriodLabel, coordinateStateLabel, coordinateFailureText, getIngestionPage, issueKindLabel, issueKindNote, observationError, ownerDetailGate,
  type ObservationFreshness, type ObservationOwner, type ObservationPage, type ObservationView,
} from "@/lib/api/ingestion-observability";
import { useSymbolNames } from "@/lib/use-symbol-names";
import { MAX_BULK_RETRY, retryHeldCoordinate, runBulkHeldRetry, type BulkRetryProgress, type HeldRetryTarget, type RetryItemOutcome } from "@/lib/api/coordinate-bulk-retry";
import { attemptsText, campaignLabel, shortTime, bucketLabel } from "@/lib/api/ingestion-display";
import { lastSuccessLabel, useStablePoll } from "@/lib/api/ingestion-stability";

type CoordinateOwner = Exclude<ObservationOwner, "ectl">;
const OWNERS: Array<[CoordinateOwner, string]> = [["kr_incremental", "국내"], ["us_incremental", "미국"], ["us_period_incremental", "미국 주·월·연봉"]];
const isOwner = (value: string | null): value is CoordinateOwner => OWNERS.some(([owner]) => owner === value);

const STATUS_LABEL: Record<RetryItemOutcome["status"], string> = { queued: "접수", skipped: "건너뜀", failed: "실패", cancelled: "중단" };

export function CoordinateIssuesPanel({ observations, freshness, operatorToken = "", embedded = false }: { observations: ObservationView | null; freshness: ObservationFreshness; operatorToken?: string; embedded?: boolean }) {
  const [owner, setOwner] = useState<CoordinateOwner>("kr_incremental");
  const [kind, setKind] = useState("");
  const [timeframe, setTimeframe] = useState("");
  const [symbol, setSymbol] = useState("");
  const [ready, setReady] = useState(false);
  // 보류 항목 목록은 자동 폴링이 없으므로 수동 조회 실패를 유예 없이 즉시 알린다.
  const pagePoll = useStablePoll<ObservationPage>(0);
  const { recordSuccess: recordPageSuccess, recordFailure: recordPageFailure, reset: resetPage } = pagePoll;
  const page = pagePoll.data;
  const [notice, setNotice] = useState("");
  const [loading, setLoading] = useState(false);
  const sequence = useRef(0);
  const [trail, setTrail] = useState<(string | undefined)[]>([]);
  const cur = useRef<string | undefined>(undefined);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [results, setResults] = useState<Record<string, RetryItemOutcome>>({});
  const [progress, setProgress] = useState<BulkRetryProgress | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [singleBusy, setSingleBusy] = useState("");
  const cancelled = useRef(false);
  const abort = useRef<AbortController | null>(null);
  const busy = singleBusy !== "" || progress?.running === true;

  // W1 배지 링크(?owner=&kind=#coordinate-issues)에서 선택을 읽는다. 같은 화면에서 query 만
  // 바뀌어도(Next soft navigation) 반영되도록 searchParams 를 따른다. 선택이 바뀌면 아래
  // load effect 가 이전 행·cursor 를 버리고 첫 페이지부터 다시 읽는다.
  const search = useSearchParams();
  const router = useRouter();
  const pathname = usePathname();
  // 탭·사유 칩 조작도 URL query 를 갱신해 URL 을 단일 원천으로 둔다(같은 배지 재클릭이 다시 반영됨).
  const select = (nextOwner: CoordinateOwner, nextKind: string, nextTimeframe = timeframe) => {
    const query = new URLSearchParams(search?.toString() ?? "");
    query.set("owner", nextOwner);
    if (nextKind) query.set("kind", nextKind); else query.delete("kind");
    if (nextTimeframe) query.set("timeframe", nextTimeframe); else query.delete("timeframe");
    setOwner(nextOwner); setKind(nextKind); setTimeframe(nextTimeframe);
    router.replace(`${pathname}?${query}#coordinate-issues`, { scroll: false });
  };
  const queryOwner = search?.get("owner") ?? null;
  const queryKind = search?.get("kind") ?? "";
  const queryTimeframe = search?.get("timeframe") ?? "";
  useEffect(() => {
    if (isOwner(queryOwner)) setOwner(queryOwner);
    setKind(queryKind);
    setTimeframe(INGESTION_TIMEFRAMES.includes(queryTimeframe as typeof INGESTION_TIMEFRAMES[number]) ? queryTimeframe : "");
    setReady(true);
    if (window.location.hash === "#coordinate-issues") document.getElementById("coordinate-issues")?.scrollIntoView();
  }, [queryOwner, queryKind, queryTimeframe]);

  const gate = ownerDetailGate(observations, freshness, owner);
  const load = useCallback(async (cursor?: string, signal?: AbortSignal) => {
    const mine = ++sequence.current;
    if (!cursor) { setTrail([]); cur.current = undefined; }
    if (gate !== "ready") {
      resetPage(); setLoading(false);
      setNotice(gate === "absent" ? "아직 수집 기록이 없습니다." : "");
      return;
    }
    setLoading(true); setNotice("");
    const filters: Record<string, string> = { held: "true" };
    if (kind) filters.issue_kind = kind;
    if (timeframe) filters.timeframe = timeframe;
    if (symbol.trim()) filters.symbol = symbol.trim();
    try {
      let next: ObservationPage; let expired = false;
      try { next = await getIngestionPage(owner, filters, cursor, signal); }
      catch (cause) {
        if (!cursor || !(cause instanceof ApiError) || cause.statusCode !== 410) throw cause;
        expired = true; setTrail([]); cur.current = undefined; next = await getIngestionPage(owner, filters, undefined, signal);
      }
      if (!signal?.aborted && mine === sequence.current) { recordPageSuccess(next); setNotice(expired ? "목록의 유효기간이 지나 최신 첫 페이지로 갱신했습니다." : ""); }
    } catch (cause) { if (!signal?.aborted && mine === sequence.current) recordPageFailure(observationError(cause)); }
    finally { if (!signal?.aborted && mine === sequence.current) setLoading(false); }
  }, [owner, kind, timeframe, symbol, gate, recordPageSuccess, recordPageFailure, resetPage]);

  // 선택이 바뀌면 이전 행·cursor 를 버리고 첫 페이지부터 다시 읽는다.
  useEffect(() => {
    if (!ready) return;
    const controller = new AbortController(); resetPage(); void load(undefined, controller.signal);
    return () => controller.abort();
  }, [ready, load, resetPage]);

  // 필터·페이지가 바뀌어 사라진 행은 선택에서 뺀다(배경 새로고침으로 남은 행의 선택은 유지).
  useEffect(() => {
    const ids = new Set(page?.rows.map(row => String(row.row_id)) ?? []);
    setSelected(prev => { const next = new Set([...prev].filter(id => ids.has(id))); return next.size === prev.size ? prev : next; });
    setConfirming(false);
  }, [page]);
  useEffect(() => () => { cancelled.current = true; abort.current?.abort(); }, []);
  useEffect(() => { if (!operatorToken) { setSelected(new Set()); setConfirming(false); } }, [operatorToken]);

  const targetOf = (row: ObservationPage["rows"][number]): HeldRetryTarget => ({
    row_id: String(row.row_id), owner, symbol: String(row.symbol), venue: String(row.venue), timeframe: String(row.timeframe), bucket_id: String(row.bucket_id),
    ...(typeof row.security_key === "string" && row.security_key ? { security_key: row.security_key } : {}),
  });
  const record = (outcome: RetryItemOutcome) => setResults(prev => ({ ...prev, [outcome.rowId]: outcome }));
  async function retryOne(row: ObservationPage["rows"][number]) {
    if (!operatorToken || busy) return;
    const id = String(row.row_id); setSingleBusy(id);
    abort.current = new AbortController();
    try { record(await retryHeldCoordinate(operatorToken, targetOf(row), {}, abort.current.signal)); }
    finally { setSingleBusy(""); }
  }
  async function retryBulk() {
    const targets = (page?.rows ?? []).filter(row => selected.has(String(row.row_id))).slice(0, MAX_BULK_RETRY).map(targetOf);
    if (!operatorToken || busy || targets.length === 0) return;
    setConfirming(false); cancelled.current = false; abort.current = new AbortController();
    const counts: BulkRetryProgress = { total: targets.length, processed: 0, queued: 0, skipped: 0, failed: 0, cancelled: 0, running: true };
    setProgress({ ...counts });
    await runBulkHeldRetry(operatorToken, targets, outcome => {
      record(outcome); counts.processed++; counts[outcome.status]++; setProgress({ ...counts });
    }, () => cancelled.current, {}, abort.current.signal);
    setProgress({ ...counts, running: false });
    void load(cur.current);
  }
  const rowIds = page?.rows.map(row => String(row.row_id)) ?? [];

  const nameOf = useSymbolNames(page?.rows.map(row => ({
    market: row.market, code: String(row.symbol), asset: row.asset,
  })) ?? []);
  const block = observations?.[owner];
  const counts = block?.status === "ok" ? block.value.issue_counts ?? null : null;
  const totalHeld = counts ? Object.values(counts).reduce((sum, n) => sum + n, 0) : null;
  const chips = counts ? Object.entries(counts).filter(([name, n]) => (n > 0 || name === kind) && (name !== "ls_missing_outblock" || owner === "us_incremental")) : [];
  const note = issueKindNote(kind);

  return (
    <section id="coordinate-issues" className={embedded ? "mr-stack" : "ds-card mr-card"} style={embedded ? undefined : { marginTop: 14 }}>
      <div>
        <h2 style={{ margin: 0, fontSize: 16 }}>보류·누락 항목</h2>
        <p className="ds-muted" style={{ margin: "4px 0 0" }}>종목·봉 주기·데이터 구간 단위로 보류된 항목입니다. 운영자 토큰을 입력하면 단건 또는 일괄(최대 20건) 재수집을 요청할 수 있습니다.</p>
        <details>
          <summary className="ds-muted" style={{ cursor: "pointer" }}>안내 보기</summary>
          <p className="ds-muted" style={{ margin: "6px 0 0" }}>증권사가 보낸 봉 단위 오류는 오류·누락 봉 점검 화면에서 확인합니다. <Link className="ds-link" href="/provider-bad-rows">오류·누락 봉 점검 열기</Link><br />미국 보류 항목은 과거 수집 기록도 포함합니다. 새 수집 이후 달라질 수 있으며, 요약과 목록의 조회 시각이 다를 수 있습니다.</p>
        </details>
      </div>
      {operatorToken ? <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
        <button className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy || rowIds.length === 0} onClick={() => setSelected(new Set(rowIds.slice(0, MAX_BULK_RETRY)))}>현재 페이지 전체 선택</button>
        <button className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy || selected.size === 0} onClick={() => setSelected(new Set())}>선택 해제</button>
        <button className="ds-btn ds-btn--sm ds-btn--primary" disabled={busy || selected.size === 0} onClick={() => setConfirming(true)}>선택 항목 일괄 재시도 ({selected.size}건)</button>
        <small className="ds-muted">한 번에 최대 {MAX_BULK_RETRY}건까지 순차 요청합니다.</small>
        {confirming ? <div role="alertdialog" aria-label="일괄 재시도 확인" style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
          <span>선택한 {selected.size}건의 보류 항목을 순차 재수집 요청할까요?</span>
          <button className="ds-btn ds-btn--sm ds-btn--primary" onClick={() => void retryBulk()}>확인하고 실행</button>
          <button className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setConfirming(false)}>취소</button>
        </div> : null}
        {progress ? <span role="status" aria-label="일괄 재시도 진행">
          {progress.running ? <progress max={progress.total} value={progress.processed} style={{ verticalAlign: "middle", marginRight: 6 }} /> : null}
          처리 {progress.processed} / {progress.total} · 접수 {progress.queued} · 건너뜀 {progress.skipped} · 실패 {progress.failed}{progress.cancelled ? ` · 중단 ${progress.cancelled}` : ""}
          {progress.running ? <button className="ds-btn ds-btn--secondary ds-btn--sm" style={{ marginLeft: 6 }} onClick={() => { cancelled.current = true; abort.current?.abort(); }}>중단</button> : null}
        </span> : null}
      </div> : <p className="ds-muted" style={{ margin: 0 }}>재수집은 운영자 토큰 입력 후 사용할 수 있습니다.</p>}
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
        {OWNERS.map(([value, label]) => <button key={value} className={`ds-btn ds-btn--sm ${owner === value ? "ds-btn--primary" : "ds-btn--secondary"}`} aria-pressed={owner === value} onClick={() => select(value, "")}>{label}</button>)}
        <select className="ds-select" aria-label="보류 항목 봉 주기" value={timeframe} onChange={event => select(owner, kind, event.target.value)}>
          <option value="">모든 주기</option>{INGESTION_TIMEFRAMES.map(value => <option key={value} value={value}>{candlePeriodLabel(value)}</option>)}
        </select>
        <input className="ds-input" aria-label="보류 항목 종목 코드" maxLength={128} value={symbol} onChange={event => setSymbol(event.target.value)} placeholder="종목 코드 정확히 입력" />
      </div>
      <div>
        <div className="ds-stat-label" style={{ marginBottom: 6 }}>보류 사유 (건수 큰 순 · 눌러서 걸러 보기)</div>
        <div role="group" aria-label="보류 사유" style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
          {counts ? <>
            <button className={`ds-btn ds-btn--sm ${kind === "" ? "ds-btn--primary" : "ds-btn--secondary"}`} aria-pressed={kind === ""} onClick={() => select(owner, "")}>전체 보류 {totalHeld?.toLocaleString()}</button>
            {chips.sort((a, b) => b[1] - a[1]).map(([name, n]) => <button key={name} className={`ds-btn ds-btn--sm ${kind === name ? "ds-btn--primary" : "ds-btn--secondary"}`} aria-pressed={kind === name} onClick={() => select(owner, name)}>{issueKindLabel(name)} {n.toLocaleString()}</button>)}
          </> : <span className="ds-muted">사유별 건수를 확인할 수 없습니다(요약 미제공 또는 일부 대상 제외).</span>}
        </div>
      </div>
      {freshness.readFailed || freshness.failureShown ? <p className="ds-muted" style={{ margin: 0 }}>요약 갱신에 실패해 사유별 건수가 최신이 아닐 수 있습니다 · {lastSuccessLabel(freshness.lastSuccessAtMs ?? null)}</p> : null}
      {note ? <details open><summary className="ds-muted" style={{ cursor: "pointer" }}>이 사유는 무엇인가요?</summary><p className="ds-muted" style={{ margin: "6px 0 0" }}>{note}</p></details> : null}
      {notice && <p role="status" style={{ margin: 0 }}>{notice}</p>}
      {pagePoll.failed && pagePoll.pendingError ? <p role="alert" className="ds-negative" style={{ margin: 0 }}>{pagePoll.pendingError} · {lastSuccessLabel(pagePoll.lastSuccessAtMs)}</p> : null}
      <div role="status" className="ds-muted">조건에 맞는 보류 항목 <b>{page?.total?.toLocaleString("ko-KR") ?? "—"}</b>건 · 이번 페이지 {page?.returned_count ?? "—"}건</div>
      <div className="ds-table-scroll"><table className="ds-table ing-table" style={{ width: "100%", tableLayout: "fixed", overflowWrap: "anywhere" }}>
        <thead><tr>{operatorToken ? <th style={{ width: 36 }} aria-label="선택" /> : null}<th style={{ width: "20%" }}>종목</th><th style={{ width: "20%" }}>주기·구간</th><th style={{ width: "22%" }}>사유</th><th style={{ width: "16%" }}>시도</th><th style={{ width: "10%" }}>마지막 확인</th><th style={{ width: "12%" }}>상태</th>{operatorToken ? <th style={{ width: "14%" }}>재수집</th> : null}</tr></thead>
        <tbody>{page?.rows.map(row => {
          const id = String(row.row_id); const result = results[id];
          return <tr key={id}>
            {operatorToken ? <td><input type="checkbox" aria-label={`${String(row.symbol)} ${String(row.timeframe)} 선택`} checked={selected.has(id)} disabled={busy} onChange={event => setSelected(prev => { const next = new Set(prev); if (event.target.checked && next.size < MAX_BULK_RETRY) next.add(id); else next.delete(id); return next; })} /></td> : null}
            <td><b>{nameOf(row.market, String(row.symbol), row.asset) || "종목명 미확인"}</b><br /><small className="ds-muted">{`${String(row.symbol)} · `}{candleMarketLabel(String(row.venue))}</small></td>
            <td>{candlePeriodLabel(String(row.timeframe))} · {bucketLabel(row.bucket_id)}<br /><small className="ds-muted">{campaignLabel(row.origin_campaign_id)}</small></td>
            <td>{coordinateFailureText(row)}</td>
            <td>{attemptsText(row.attempts, row.owner)}</td>
            <td>{shortTime(row.last_seen_at)}</td>
            <td><span className="ds-badge ds-badge--muted" style={{ whiteSpace: "normal" }} title={coordinateStateLabel(row.execution_state)}>{coordinateStateLabel(row.coverage_state)}</span></td>
            {operatorToken ? <td><button className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={() => void retryOne(row)}>{singleBusy === id ? "요청 중" : "다시 수집"}</button>{result ? <><br /><span className={`ds-badge ${result.status === "queued" ? "ds-badge--muted" : "ds-negative"}`} style={{ whiteSpace: "normal" }} title={result.detail}>{STATUS_LABEL[result.status]}</span><br /><small className="ds-muted">{result.detail}</small></> : null}</td> : null}
          </tr>;
        })}</tbody>
      </table></div>
      {page && page.rows.length === 0 && !loading ? <p className="ds-muted" style={{ margin: 0 }}>조건에 맞는 보류 항목이 없습니다.</p> : null}
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}><button className="ds-btn ds-btn--secondary" disabled={loading || trail.length === 0} onClick={() => { const prev = trail[trail.length - 1]; setTrail(t => t.slice(0, -1)); cur.current = prev; void load(prev); }}>이전</button><button className="ds-btn ds-btn--secondary" disabled={loading || !page?.next_cursor} onClick={() => { const from = cur.current; setTrail(t => [...t, from]); cur.current = page?.next_cursor ?? undefined; void load(page?.next_cursor ?? undefined); }}>다음 (20줄씩)</button></div>
    </section>
  );
}
