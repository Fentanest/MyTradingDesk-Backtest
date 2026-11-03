"use client";

/** OBS-W23: 보류된 수집 항목을 좌표(종목·주기·구간) 단위로 본다. 보기 전용 — 처리 버튼 없음.
 * 건수는 부모가 이미 폴링하는 summary(observations)만 재사용하고 독립 폴링을 만들지 않는다. */
import Link from "next/link";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import { useCallback, useEffect, useRef, useState } from "react";
import { ApiError } from "@/lib/api/client";
import {
  candleMarketLabel, candlePeriodLabel, coordinateStateLabel, getIngestionPage, issueKindLabel, issueKindNote, observationError,
  type ObservationFreshness, type ObservationOwner, type ObservationPage, type ObservationView,
} from "@/lib/api/ingestion-observability";
import { statusTimestamp } from "@/lib/display";

type CoordinateOwner = Exclude<ObservationOwner, "ectl">;
const OWNERS: Array<[CoordinateOwner, string]> = [["kr_incremental", "국내"], ["us_incremental", "미국"], ["us_period_incremental", "미국 주·월·년봉"]];
const isOwner = (value: string | null): value is CoordinateOwner => OWNERS.some(([owner]) => owner === value);

export function CoordinateIssuesPanel({ observations, freshness }: { observations: ObservationView | null; freshness: ObservationFreshness }) {
  const [owner, setOwner] = useState<CoordinateOwner>("kr_incremental");
  const [kind, setKind] = useState("");
  const [timeframe, setTimeframe] = useState("");
  const [symbol, setSymbol] = useState("");
  const [ready, setReady] = useState(false);
  const [page, setPage] = useState<ObservationPage | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [loading, setLoading] = useState(false);
  const sequence = useRef(0);

  // W1 배지 링크(?owner=&kind=#coordinate-issues)에서 선택을 읽는다. 같은 화면에서 query 만
  // 바뀌어도(Next soft navigation) 반영되도록 searchParams 를 따른다. 선택이 바뀌면 아래
  // load effect 가 이전 행·cursor 를 버리고 첫 페이지부터 다시 읽는다.
  const search = useSearchParams();
  const router = useRouter();
  const pathname = usePathname();
  // 탭·사유 칩 조작도 URL query 를 갱신해 URL 을 단일 원천으로 둔다(같은 배지 재클릭이 다시 반영됨).
  const select = (nextOwner: CoordinateOwner, nextKind: string) => {
    const query = new URLSearchParams(search?.toString() ?? "");
    query.set("owner", nextOwner);
    if (nextKind) query.set("kind", nextKind); else query.delete("kind");
    setOwner(nextOwner); setKind(nextKind);
    router.replace(`${pathname}?${query}#coordinate-issues`, { scroll: false });
  };
  const queryOwner = search?.get("owner") ?? null;
  const queryKind = search?.get("kind") ?? "";
  useEffect(() => {
    if (isOwner(queryOwner)) setOwner(queryOwner);
    setKind(queryKind);
    setReady(true);
    if (window.location.hash === "#coordinate-issues") document.getElementById("coordinate-issues")?.scrollIntoView();
  }, [queryOwner, queryKind]);

  const load = useCallback(async (cursor?: string, signal?: AbortSignal) => {
    const mine = ++sequence.current;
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
        expired = true; next = await getIngestionPage(owner, filters, undefined, signal);
      }
      if (!signal?.aborted && mine === sequence.current) { setPage(next); setError(""); setNotice(expired ? "목록의 유효기간이 지나 최신 첫 페이지로 갱신했습니다." : ""); }
    } catch (cause) { if (!signal?.aborted && mine === sequence.current) setError(observationError(cause)); }
    finally { if (!signal?.aborted && mine === sequence.current) setLoading(false); }
  }, [owner, kind, timeframe, symbol]);

  // 선택이 바뀌면 이전 행·cursor 를 버리고 첫 페이지부터 다시 읽는다.
  useEffect(() => {
    if (!ready) return;
    const controller = new AbortController(); setPage(null); void load(undefined, controller.signal);
    return () => controller.abort();
  }, [ready, load]);

  const block = observations?.[owner];
  const counts = block?.status === "ok" ? block.value.issue_counts ?? null : null;
  const totalHeld = counts ? Object.values(counts).reduce((sum, n) => sum + n, 0) : null;
  const chips = counts ? Object.entries(counts).filter(([name, n]) => (n > 0 || name === kind) && (name !== "ls_missing_outblock" || owner === "us_incremental")) : [];
  const note = issueKindNote(kind);

  return (
    <section id="coordinate-issues" className="ds-card" style={{ padding: 16, marginTop: 14, overflowX: "auto" }}>
      <h2 style={{ marginTop: 0 }}>보류된 수집 항목 (좌표 단위)</h2>
      <p className="ds-muted">이 목록은 종목·주기·구간 <b>수집 항목(좌표)</b> 단위입니다. 공급자가 보낸 <b>봉(행) 단위</b> 오류는 <Link href="/provider-bad-rows">공급자 오류 관리</Link>에서 보고 처리합니다. 최근 관측 스냅샷 기준이며, 미국은 과거 캠페인에서 남은 보류를 포함합니다. 새 캠페인이 시작되면 달라질 수 있습니다. 목록은 위 요약과 다른 시점의 스냅샷일 수 있습니다.</p>
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
        {OWNERS.map(([value, label]) => <button key={value} className={`ds-btn ds-btn--sm${owner === value ? " ds-btn--primary" : ""}`} aria-pressed={owner === value} onClick={() => select(value, "")}>{label}</button>)}
        <select className="ds-select" aria-label="보류 항목 봉 주기" value={timeframe} onChange={event => setTimeframe(event.target.value)}>
          <option value="">모든 주기</option>{["D", "W", "M", "Y", "1m", "3m"].map(value => <option key={value} value={value}>{candlePeriodLabel(value)}</option>)}
        </select>
        <input className="ds-input" aria-label="보류 항목 종목 코드" maxLength={128} value={symbol} onChange={event => setSymbol(event.target.value)} placeholder="종목 코드 정확히 입력" />
      </div>
      <div role="group" aria-label="보류 사유" style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 10 }}>
        {counts ? <>
          <button className={`ds-btn ds-btn--sm${kind === "" ? " ds-btn--primary" : ""}`} aria-pressed={kind === ""} onClick={() => select(owner, "")}>전체 보류 {totalHeld?.toLocaleString()}</button>
          {chips.map(([name, n]) => <button key={name} className={`ds-btn ds-btn--sm${kind === name ? " ds-btn--primary" : ""}`} aria-pressed={kind === name} onClick={() => select(owner, name)}>{issueKindLabel(name)} {n.toLocaleString()}</button>)}
        </> : <span className="ds-muted">사유별 건수를 확인할 수 없습니다(요약 미제공 또는 일부 대상 제외).</span>}
      </div>
      {freshness.readFailed ? <p className="ds-muted">요약 갱신에 실패해 사유별 건수가 최신이 아닐 수 있습니다.</p> : null}
      {note ? <p className="ds-muted" style={{ marginBottom: 0 }}>{note}</p> : null}
      <p className="ds-muted">이 항목은 지금 화면에서 처리할 수 없습니다(처리 방식은 별도 결정 대기).</p>
      {notice && <p role="status">{notice}</p>}
      {error ? <p role="alert" className="ds-negative">{error}</p> : null}
      <p role="status">검색 조건에 맞는 보류 항목 {page?.total ?? "—"}건 · 이번 페이지 {page?.returned_count ?? "—"}건</p>
      <table className="ds-table" style={{ width: "100%" }}>
        <thead><tr><th>종목</th><th>시장구분</th><th>주기</th><th>구간</th><th>원 캠페인</th><th>사유</th><th>시도</th><th>마지막 확인</th><th>상태</th></tr></thead>
        <tbody>{page?.rows.map(row => {
          const attempts = row.attempts as Record<string, unknown>;
          return <tr key={String(row.row_id)}>
            <td>{String(row.symbol)}</td><td>{candleMarketLabel(String(row.venue))}</td><td>{candlePeriodLabel(String(row.timeframe))}</td><td>{String(row.bucket_id)}</td><td>{String(row.origin_campaign_id)}</td>
            <td>{issueKindLabel(row.issue_kind)}{row.issue_kind === "other" && row.last_error_class != null ? ` · ${coordinateStateLabel(row.last_error_class)}` : ""}</td>
            <td>LS {String(attempts.ls)}회 / 한투 {String(attempts.kis)}회<br /><small className="ds-muted">현재 재시도 기간 기준</small></td>
            <td>{statusTimestamp(row.last_seen_at, "기록 없음")}</td>
            <td>{coordinateStateLabel(row.execution_state)} · {coordinateStateLabel(row.coverage_state)}</td>
          </tr>;
        })}</tbody>
      </table>
      {page && page.rows.length === 0 && !loading ? <p className="ds-muted">조건에 맞는 보류 항목이 없습니다.</p> : null}
      <button className="ds-btn" disabled={loading || !page?.next_cursor} onClick={() => void load(page?.next_cursor ?? undefined)}>다음 페이지</button>
    </section>
  );
}
