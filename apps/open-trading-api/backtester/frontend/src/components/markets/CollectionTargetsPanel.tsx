"use client";

import { useEffect, useRef, useState, type FormEvent } from "react";
import { candlePeriodLabel, candleMarketLabel, coordinateStateLabel } from "@/lib/api/ingestion-observability";
import { ApiError } from "@/lib/api/client";
import { changeTargets, getStoredData, getTargetProgress, getTargets, getTrash, searchTargetSymbols, type Action, type BatchResult, type DataPage, type Market, type TargetView, type TrashPage } from "@/lib/api/collection-targets";
import { formatOperatorError } from "@/lib/api/system-status";
import { statusTimestamp } from "@/lib/display";

const progressLabel = (state?: string) => ({ waiting: "대기", queued: "대기", new: "대기", running: "진행", completed: "완료", failed: "실패", unknown: "미확인" }[state ?? ""] ?? "미확인");
const dateLabel = (ts: number | null) => ts === null ? "미확인" : new Date(ts * 1000).toISOString().slice(0, 10);
const rowStyle = { display: "flex", flexWrap: "wrap", gap: 8, alignItems: "center" } as const;

export function CollectionTargetsPanel() {
  const [market, setMarket] = useState<Market>("kr");
  const [token, setToken] = useState("");
  const [mutating, setMutating] = useState(false);
  return <div style={{ maxWidth: 1500, margin: "0 auto", padding: 24 }}>
    <h1>수집 대상</h1>
    <label className="ds-stack">운영자 토큰
      <input className="ds-input" type="password" autoComplete="off" aria-label="수집 대상 운영자 토큰" value={token} onChange={e => setToken(e.target.value)} />
    </label>
    <div role="tablist" aria-label="시장" style={{ ...rowStyle, margin: "16px 0" }}>
      {(["kr", "us"] as const).map(value => <button key={value} role="tab" aria-selected={market === value} className="ds-btn" disabled={mutating} onClick={() => setMarket(value)}>{value === "kr" ? "국내 주식" : "미국 주식"}</button>)}
    </div>
    <MarketPanel key={market} market={market} token={token} onBusy={setMutating} />
  </div>;
}

function MarketPanel({ market, token, onBusy }: { market: Market; token: string; onBusy: (busy: boolean) => void }) {
  const [tab, setTab] = useState<"targets" | "data" | "trash">("targets");
  const [targets, setTargets] = useState<TargetView | null>(null);
  const [progress, setProgress] = useState<TargetView["progress"]>();
  const [data, setData] = useState<DataPage | null>(null);
  const [trash, setTrash] = useState<TrashPage | null>(null);
  const [offset, setOffset] = useState(0);
  const [selected, setSelected] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [batchKind, setBatchKind] = useState<"trash" | "restore">("trash");
  const [result, setResult] = useState<BatchResult | null>(null);
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<{ code: string; name: string }[]>([]);
  const [searching, setSearching] = useState(false);
  const [revision, setRevision] = useState(0);
  const [uncertain, setUncertain] = useState<{ action: Action; key: string } | null>(null);
  const mutationLock = useRef(false);
  const mounted = useRef(true);
  const searchSequence = useRef(0);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);

  useEffect(() => {
    let active = true;
    setLoading(true); setError(""); setSelected([]); setData(null); setTrash(null);
    // No timer refresh for the cold data scan; one user action, one read.
    void (async () => {
      try {
        const current = await getTargets(market);
        if (!active) return;
        setTargets(current);
        if (tab === "targets") {
          const next = await getTargetProgress(market);
          if (active) setProgress(next.progress);
        } else if (tab === "data") {
          const next = await getStoredData(market, offset);
          if (active) setData(next);
        } else {
          const next = await getTrash(market, offset);
          if (active) setTrash(next);
        }
      } catch (cause) { if (active) setError(formatOperatorError(cause)); }
      finally { if (active) setLoading(false); }
    })();
    return () => { active = false; };
  }, [market, tab, offset, revision]);

  // Progress only: wait for each response before scheduling another request.
  useEffect(() => {
    if (tab !== "targets" || loading || busy) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const schedule = () => { timer = setTimeout(async () => {
      try {
        const next = await getTargetProgress(market);
        if (active) { setProgress(next.progress); setError(""); }
      } catch (cause) { if (active) { setProgress(undefined); setError(formatOperatorError(cause)); } }
      if (active) schedule();
    }, 15000); };
    schedule();
    return () => { active = false; clearTimeout(timer); };
  }, [market, tab, loading, busy]);

  async function mutate(action: Action, retry?: { action: Action; key: string }) {
    if (!token || mutationLock.current || loading) return;
    mutationLock.current = true; setBusy(true); onBusy(true); setError(""); setNotice(""); setResult(null); setUncertain(null);
    const request = retry ?? { action, key: `targets-${crypto.randomUUID()}` };
    try {
      const next = await changeTargets(market, token, request.action, request.key);
      if (!mounted.current) return;
      if ("partial" in next) { setBatchKind(action.kind === "restore" ? "restore" : "trash"); setResult(next); setNotice(next.partial ? "일부 처리" : "처리 완료"); }
      else setNotice(action.kind === "remove" ? "수집 중단 · 저장 데이터 유지" : action.kind === "add" ? "추가 완료 · 수집 요청" : "모드 변경 완료");
      setMatches([]); setQuery(""); setProgress(undefined); setSelected([]); setRevision(value => value + 1);
    } catch (cause) {
      if (!mounted.current) return;
      setError(formatOperatorError(cause));
      // An ambiguous transport/5xx outcome must reuse the same key and scope.
      if (!(cause instanceof ApiError) || cause.statusCode >= 500) setUncertain(request);
    } finally { mutationLock.current = false; onBusy(false); if (mounted.current) setBusy(false); }
  }

  async function search(event: FormEvent) {
    event.preventDefault();
    if (!query.trim() || searching) return;
    const sequence = ++searchSequence.current;
    setSearching(true); setMatches([]); setError(""); setNotice("");
    try { const next = await searchTargetSymbols(market, query.trim()); if (mounted.current && sequence === searchSequence.current) { setMatches(next); setNotice(next.length ? "" : "검색 결과가 없습니다. 종목명이나 코드를 확인해 주세요."); } }
    catch (cause) { if (mounted.current) setError(formatOperatorError(cause)); }
    finally { if (mounted.current) setSearching(false); }
  }
  const blocked = !targets || !token || busy || loading || Boolean(uncertain);
  const total = tab === "data" ? data?.total : trash?.total;
  function switchTab(value: typeof tab) { setTab(value); setOffset(0); setSelected([]); }

  return <section className="ds-card" style={{ padding: 16 }} aria-busy={loading || busy}>
    <div role="tablist" aria-label="데이터 관리" style={rowStyle}>
      {(["targets", "data", "trash"] as const).map(value => <button key={value} className="ds-btn" role="tab" aria-selected={tab === value} disabled={busy || loading} onClick={() => switchTab(value)}>{{ targets: "수집 대상", data: "저장 데이터", trash: "휴지통" }[value]}</button>)}
      <button className="ds-btn" disabled={loading || busy} onClick={() => setRevision(value => value + 1)}>새로고침</button>
    </div>
    {loading && <p role="status">불러오는 중…</p>}
    {busy && <p role="status">처리 중…</p>}
    {error && <p role="alert" className="ds-negative">{error}</p>}
    {notice && <p role="status">{notice}</p>}
    {uncertain && <div><p>처리 결과 미확인 · 같은 요청으로 확인</p><button className="ds-btn" disabled={!token || busy || loading} onClick={() => void mutate(uncertain.action, uncertain)}>같은 요청 재확인</button><button className="ds-btn" disabled={busy || loading} onClick={() => { setUncertain(null); setRevision(value => value + 1); }}>목록 다시 확인</button></div>}
    {result?.partial && <div role="status">
      <p>완료: {[...(result.items?.map(item => item.symbol) ?? []), ...(result.restored ?? [])].join(", ") || "없음"}</p>
      {result.failed && <p>{result.failed.symbol}: {result.failed.outcome === "unknown" ? "결과 미확인" : "처리 안 됨"} · {coordinateStateLabel(result.failed.reason)}</p>}
      <p>미실행: {result.pending?.join(", ") || "없음"}</p>
      {!!result.pending?.length && <button className="ds-btn" disabled={blocked} onClick={() => void mutate({ kind: batchKind, codes: result.pending! })}>미실행 종목만 새 요청</button>}
    </div>}
    {tab === "targets" && <>
      <h2>수집 대상 · {market === "kr" ? "국내 주식" : "미국 주식"}</h2>
      <div style={rowStyle}><span>모드: {targets ? targets.targets.mode === "all" ? "전체" : "목록" : "미확인"}</span>
        {(["all", "list"] as const).map(mode => <button key={mode} className="ds-btn" disabled={blocked || targets?.targets.mode === mode} onClick={() => void mutate({ kind: "mode", mode })}>{mode === "all" ? "전체" : "목록"}</button>)}
      </div>
      <p className="ds-muted">일·주·월·년·분봉 · 목록에서 제외해도 저장 데이터 유지</p>
      {targets?.targets.mode === "all" && <p>전체 종목 수집 · 목록으로 바꾸면 아래 종목만 수집</p>}
      <form onSubmit={search} style={rowStyle}><input className="ds-input" aria-label="수집 종목 검색" placeholder="종목명·코드" value={query} onChange={e => { setQuery(e.target.value); setMatches([]); setNotice(""); searchSequence.current++; }} /><button className="ds-btn" disabled={searching || !query.trim()}>검색</button></form>
      {searching && <p role="status">검색 중…</p>}
      <ul>{matches.map(item => <li key={item.code}>{item.code} {item.name} <button className="ds-btn" disabled={blocked || targets?.targets.mode !== "list" || targets.targets.symbols.some(row => row.code === item.code)} onClick={() => void mutate({ kind: "add", codes: [item.code] })}>추가</button></li>)}</ul>
      <div style={{ overflowX: "auto" }}><table className="ds-table" style={{ width: "100%" }}><thead><tr><th>종목</th><th>진행</th><th>봉별 진행</th><th>수집</th></tr></thead>
        <tbody>{targets?.targets.symbols.map(item => { const row = progress?.symbols.find(row => row.code === item.code); return <tr key={item.code}><td>{item.code}</td><td>{progressLabel(row?.state)}</td><td>{row?.requests.map(leg => `${candleMarketLabel(leg.market)} ${candlePeriodLabel(leg.timeframe)} ${progressLabel(leg.state)}${leg.progress_percent === null ? "" : ` ${leg.progress_percent}%`}`).join(" · ") || "미확인"}</td><td><button className="ds-btn" disabled={blocked || targets.targets.mode !== "list"} onClick={() => void mutate({ kind: "remove", codes: [item.code] })}>제외</button></td></tr>; })}</tbody>
      </table></div>
      {!loading && targets?.targets.symbols.length === 0 && <p>목록 0종목</p>}
      <p className="ds-muted">갱신: {statusTimestamp(targets?.targets.updated_at)}</p>
    </>}
    {tab === "data" && <>
      <h2>저장 데이터</h2>
      {market === "kr" && targets?.targets.mode === "all" && <p>국내 주식 전체 모드 · 상장 종목 삭제 불가 · 상장폐지 종목만 삭제 가능</p>}
      <p>삭제 후 7일 안 복원 가능</p>
      <button className="ds-btn" disabled={blocked || !selected.length} onClick={() => void mutate({ kind: "trash", codes: selected })}>선택 삭제 ({selected.length})</button>
      <div style={{ overflowX: "auto" }}><table className="ds-table" style={{ width: "100%" }}><thead><tr><th>선택</th><th>종목·시장</th><th>봉·기간·크기</th><th>수집 대상</th><th>삭제</th></tr></thead>
        <tbody>{data?.items.map(item => <tr key={item.symbol}>
          <td><input type="checkbox" aria-label={`${item.symbol} 선택`} checked={selected.includes(item.symbol)} disabled={blocked || !item.delete_allowed} onChange={e => setSelected(previous => e.target.checked ? [...previous, item.symbol] : previous.filter(code => code !== item.symbol))} /></td>
          <td>{item.symbol} · {item.market === "kr" ? "국내 주식" : "미국 주식"}</td>
          <td>{item.coordinates.map(c => <div key={c.coordinate}>{candleMarketLabel(c.coordinate.split("/")[1])} · {candlePeriodLabel(c.timeframe)} · {dateLabel(c.range.from_ts)} ~ {dateLabel(c.range.to_ts)} · {c.bytes.toLocaleString()} B</div>)}</td>
          <td>{item.collection_target === null ? "미확인" : item.collection_target ? "대상" : "대상 아님"}</td>
          <td><button className="ds-btn" disabled={blocked || !item.delete_allowed} onClick={() => void mutate({ kind: "trash", codes: [item.symbol] })}>삭제</button>{!item.delete_allowed && <small> {item.delete_reason && /[가-힣]/.test(item.delete_reason) ? item.delete_reason : coordinateStateLabel(item.delete_reason)}</small>}</td>
        </tr>)}</tbody>
      </table></div>
      <p className="ds-muted">데이터 기준: {statusTimestamp(data?.data_observed_at)}</p>
    </>}
    {tab === "trash" && <>
      <h2>휴지통</h2><p>7일 경과 뒤 첫 정비 가능 시점에 영구 삭제</p>
      <div style={{ overflowX: "auto" }}><table className="ds-table" style={{ width: "100%" }}><thead><tr><th>종목</th><th>시장·봉 주기</th><th>남은 기간</th><th>복원</th></tr></thead>
        <tbody>{trash?.items.map(item => <tr key={item.id}><td>{item.symbol}</td><td>{item.coordinates.map(c => <div key={c}>{candleMarketLabel(c.split("/")[1])} · {candlePeriodLabel(c.split("/")[2])}</div>)}</td><td>{item.status === "permanent_delete_pending" || item.remaining_seconds <= 0 ? "영구 삭제 대기" : `${Math.ceil(item.remaining_seconds / 86400)}일`}<small> · {statusTimestamp(item.expires_at)}</small></td><td><button className="ds-btn" disabled={blocked || item.state !== "trashed" || item.remaining_seconds <= 0} onClick={() => void mutate({ kind: "restore", codes: [item.symbol] })}>복원</button></td></tr>)}</tbody>
      </table></div>
    </>}
    {tab !== "targets" && <div style={{ ...rowStyle, marginTop: 12 }}><span>전체 {total ?? "미확인"}종목{total !== undefined && total > 0 ? ` · ${offset + 1}부터` : ""}</span><button className="ds-btn" disabled={loading || busy || offset === 0} onClick={() => setOffset(Math.max(0, offset - 50))}>이전</button><button className="ds-btn" disabled={loading || busy || total === undefined || offset + 50 >= total} onClick={() => setOffset(offset + 50)}>다음</button>{!loading && total === 0 && <span>데이터 없음</span>}</div>}
  </section>;
}
