"use client";

/** OBS-W23: 보류된 수집 항목을 좌표(종목·주기·구간) 단위로 본다. 보기 전용 — 처리 버튼 없음.
 * 건수는 부모가 이미 폴링하는 summary(observations)만 재사용하고 독립 폴링을 만들지 않는다. */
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
import { attemptsText, campaignLabel, shortTime, bucketLabel } from "@/lib/api/ingestion-display";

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
  const [trail, setTrail] = useState<(string | undefined)[]>([]);
  const cur = useRef<string | undefined>(undefined);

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

  const gate = ownerDetailGate(observations, freshness, owner);
  const load = useCallback(async (cursor?: string, signal?: AbortSignal) => {
    const mine = ++sequence.current;
    if (!cursor) { setTrail([]); cur.current = undefined; }
    if (gate !== "ready") {
      setPage(null); setError(""); setLoading(false);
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
      if (!signal?.aborted && mine === sequence.current) { setPage(next); setError(""); setNotice(expired ? "목록의 유효기간이 지나 최신 첫 페이지로 갱신했습니다." : ""); }
    } catch (cause) { if (!signal?.aborted && mine === sequence.current) setError(observationError(cause)); }
    finally { if (!signal?.aborted && mine === sequence.current) setLoading(false); }
  }, [owner, kind, timeframe, symbol, gate]);

  // 선택이 바뀌면 이전 행·cursor 를 버리고 첫 페이지부터 다시 읽는다.
  useEffect(() => {
    if (!ready) return;
    const controller = new AbortController(); setPage(null); void load(undefined, controller.signal);
    return () => controller.abort();
  }, [ready, load]);

  const nameOf = useSymbolNames(page?.rows.map(row => ({
    market: row.market, code: String(row.symbol), asset: row.asset,
  })) ?? []);
  const block = observations?.[owner];
  const counts = block?.status === "ok" ? block.value.issue_counts ?? null : null;
  const totalHeld = counts ? Object.values(counts).reduce((sum, n) => sum + n, 0) : null;
  const chips = counts ? Object.entries(counts).filter(([name, n]) => (n > 0 || name === kind) && (name !== "ls_missing_outblock" || owner === "us_incremental")) : [];
  const note = issueKindNote(kind);

  return (
    <section id="coordinate-issues" className="ds-card" style={{ padding: 16, marginTop: 14, display: "flex", flexDirection: "column", gap: 12 }}>
      <div>
        <h2 style={{ margin: 0 }}>보류된 수집 항목</h2>
        <p className="ds-muted" style={{ margin: "4px 0 0" }}>종목·주기·구간 단위로 보류된 항목입니다. 보기 전용이며 이 화면에서는 처리할 수 없습니다.</p>
        <details>
          <summary className="ds-muted" style={{ cursor: "pointer" }}>안내 보기</summary>
          <p className="ds-muted" style={{ margin: "6px 0 0" }}>증권사가 보낸 봉 단위 오류는 잘못된 봉 처리 화면에서 확인합니다. <Link className="ds-link" href="/provider-bad-rows">잘못된 봉 처리 열기</Link><br />미국 보류 항목은 과거 수집 기록도 포함합니다. 새 수집 이후 달라질 수 있으며, 요약과 목록의 조회 시각이 다를 수 있습니다.</p>
        </details>
      </div>
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
        {OWNERS.map(([value, label]) => <button key={value} className={`ds-btn ds-btn--sm${owner === value ? " ds-btn--primary" : ""}`} aria-pressed={owner === value} onClick={() => select(value, "")}>{label}</button>)}
        <select className="ds-select" aria-label="보류 항목 봉 주기" value={timeframe} onChange={event => setTimeframe(event.target.value)}>
          <option value="">모든 주기</option>{INGESTION_TIMEFRAMES.map(value => <option key={value} value={value}>{candlePeriodLabel(value)}</option>)}
        </select>
        <input className="ds-input" aria-label="보류 항목 종목 코드" maxLength={128} value={symbol} onChange={event => setSymbol(event.target.value)} placeholder="종목 코드 정확히 입력" />
      </div>
      <div>
        <div className="ds-stat-label" style={{ marginBottom: 6 }}>보류 사유 (건수 큰 순 · 눌러서 걸러 보기)</div>
        <div role="group" aria-label="보류 사유" style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
          {counts ? <>
            <button className={`ds-btn ds-btn--sm${kind === "" ? " ds-btn--primary" : ""}`} aria-pressed={kind === ""} onClick={() => select(owner, "")}>전체 보류 {totalHeld?.toLocaleString()}</button>
            {chips.sort((a, b) => b[1] - a[1]).map(([name, n]) => <button key={name} className={`ds-btn ds-btn--sm${kind === name ? " ds-btn--primary" : ""}`} aria-pressed={kind === name} onClick={() => select(owner, name)}>{issueKindLabel(name)} {n.toLocaleString()}</button>)}
          </> : <span className="ds-muted">사유별 건수를 확인할 수 없습니다(요약 미제공 또는 일부 대상 제외).</span>}
        </div>
      </div>
      {freshness.readFailed ? <p className="ds-muted" style={{ margin: 0 }}>요약 갱신에 실패해 사유별 건수가 최신이 아닐 수 있습니다.</p> : null}
      {note ? <details open><summary className="ds-muted" style={{ cursor: "pointer" }}>이 사유는 무엇인가요?</summary><p className="ds-muted" style={{ margin: "6px 0 0" }}>{note}</p></details> : null}
      {notice && <p role="status" style={{ margin: 0 }}>{notice}</p>}
      {error ? <p role="alert" className="ds-negative" style={{ margin: 0 }}>{error}</p> : null}
      <div role="status" className="ds-muted">조건에 맞는 보류 항목 <b>{page?.total?.toLocaleString("ko-KR") ?? "—"}</b>건 · 이번 페이지 {page?.returned_count ?? "—"}건</div>
      <div className="ds-table-scroll"><table className="ds-table ing-table" style={{ width: "100%", tableLayout: "fixed", overflowWrap: "anywhere" }}>
        <thead><tr><th style={{ width: "20%" }}>종목</th><th style={{ width: "20%" }}>주기·구간</th><th style={{ width: "22%" }}>사유</th><th style={{ width: "16%" }}>시도</th><th style={{ width: "10%" }}>마지막 확인</th><th style={{ width: "12%" }}>상태</th></tr></thead>
        <tbody>{page?.rows.map(row => {
          return <tr key={String(row.row_id)}>
            <td><b>{nameOf(row.market, String(row.symbol), row.asset) || "종목명 미확인"}</b><br /><small className="ds-muted">{`${String(row.symbol)} · `}{candleMarketLabel(String(row.venue))}</small></td>
            <td>{candlePeriodLabel(String(row.timeframe))} · {bucketLabel(row.bucket_id)}<br /><small className="ds-muted">{campaignLabel(row.origin_campaign_id)}</small></td>
            <td>{coordinateFailureText(row)}</td>
            <td>{attemptsText(row.attempts, row.owner)}</td>
            <td>{shortTime(row.last_seen_at)}</td>
            <td><span className="ds-badge ds-badge--muted" style={{ whiteSpace: "normal" }} title={coordinateStateLabel(row.execution_state)}>{coordinateStateLabel(row.coverage_state)}</span></td>
          </tr>;
        })}</tbody>
      </table></div>
      {page && page.rows.length === 0 && !loading ? <p className="ds-muted" style={{ margin: 0 }}>조건에 맞는 보류 항목이 없습니다.</p> : null}
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}><button className="ds-btn" disabled={loading || trail.length === 0} onClick={() => { const prev = trail[trail.length - 1]; setTrail(t => t.slice(0, -1)); cur.current = prev; void load(prev); }}>이전</button><button className="ds-btn" disabled={loading || !page?.next_cursor} onClick={() => { const from = cur.current; setTrail(t => [...t, from]); cur.current = page?.next_cursor ?? undefined; void load(page?.next_cursor ?? undefined); }}>다음 (20줄씩)</button></div>
    </section>
  );
}
