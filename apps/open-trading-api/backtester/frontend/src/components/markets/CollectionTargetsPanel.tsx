"use client";

import { useEffect, useRef, useState, type FormEvent } from "react";
import { candlePeriodLabel, candleMarketLabel, coordinateStateLabel } from "@/lib/api/ingestion-observability";
import { ApiError } from "@/lib/api/client";
import { changeTargets, coordinateLabels, getStoredData, getTargetProgress, getTargets, getTrash, searchTargetSymbols, type Action, type BatchResult, type DataPage, type Market, type MinutePolicyChange, type TargetView, type TrashPage } from "@/lib/api/collection-targets";
import { formatOperatorError } from "@/lib/api/system-status";
import { statusTimestamp } from "@/lib/display";
import { useSymbolNames } from "@/lib/use-symbol-names";

const progressLabel = (state?: string) => ({ waiting: "대기", queued: "대기", new: "대기", running: "진행", completed: "완료", failed: "실패", unknown: "미확인" }[state ?? ""] ?? "미확인");
const dateLabel = (ts: number | null) => ts === null ? "미확인" : new Date(ts * 1000).toISOString().slice(0, 10);
const minuteOnLabel = "분봉도 수집";
const minuteOffLabel = "일·주·월·연봉만";
const minuteLabel = (enabled: boolean) => enabled ? minuteOnLabel : minuteOffLabel;
type MinuteFilter = "all" | "minute" | "period";
const rowStyle = { display: "flex", flexWrap: "wrap", gap: 8, alignItems: "center" } as const;

// `by-id` rows carry both the immutable `security_key` and its current ticker.
// Show the ticker as the primary label and a compact key badge so two lives of
// one ticker stay distinguishable. `item.symbol` remains the row identity.
function identityBadge(item: { security_key?: string | null; cik?: string | null }) {
  if (!item.security_key) return null;
  const label = item.cik ? `CIK ${item.cik}` : item.security_key.length > 20 ? `${item.security_key.slice(0, 17)}…` : item.security_key;
  return <span className="ds-muted" title={item.security_key}> · {label}</span>;
}

export function CollectionTargetsPanel() {
  const [market, setMarket] = useState<Market>("kr");
  const [token, setToken] = useState("");
  const [mutating, setMutating] = useState(false);
  return <div style={{ maxWidth: 1500, margin: "0 auto", padding: 24 }}>
    <h1 className="ds-prose-h1" style={{ marginBottom: 12 }}>봉 수집 설정</h1>
    <p className="ds-muted" style={{ marginBottom: 16 }}>수집할 종목과 분봉 주기를 설정하고 저장 데이터를 확인합니다.</p>
    <label className="ds-stack">운영자 토큰
      <input className="ds-input" type="password" autoComplete="off" aria-label="수집 대상 운영자 토큰" value={token} onChange={e => setToken(e.target.value)} />
    </label>
    <div role="tablist" aria-label="시장" style={{ ...rowStyle, margin: "16px 0" }}>
      {(["kr", "us"] as const).map(value => <button key={value} role="tab" aria-selected={market === value} className={`ds-btn ${market === value ? "ds-btn--primary" : "ds-btn--secondary"}`} disabled={mutating} onClick={() => setMarket(value)}>{value === "kr" ? "국내 주식" : "미국 주식"}</button>)}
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
  const [targetOffset, setTargetOffset] = useState(0);
  const [selected, setSelected] = useState<string[]>([]);
  const [minuteFilter, setMinuteFilter] = useState<MinuteFilter>("all");
  const [periodDraft, setPeriodDraft] = useState<string[] | null>(null);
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
  const minuteDefault = targets?.minute_collection_default ?? targets?.targets.minute_collection_default;
  const overrides = targets?.symbol_minute_overrides ?? targets?.targets.symbol_minute_overrides;
  const effectiveCodes = new Set(targets?.effective_symbols?.map(item => item.code));
  const minuteEnabled = (code: string) => overrides && Object.prototype.hasOwnProperty.call(overrides, code) ? overrides[code] : minuteDefault;
  const savedPeriods = targets?.minute_periods ?? targets?.targets.minute_periods ?? [];
  const periods = periodDraft ?? savedPeriods;
  const roster = targets?.targets.mode === "list" ? targets.targets.symbols : targets?.effective_symbols ?? [];
  const targetRows = minuteFilter === "all" ? roster : roster.filter(item =>
    effectiveCodes.has(item.code) && minuteEnabled(item.code) === (minuteFilter === "minute"));
  const visibleTargets = targetRows.slice(targetOffset, targetOffset + 50);
  const nameOf = useSymbolNames((tab === "targets" ? visibleTargets.map(item => item.code)
    : tab === "data" ? data?.items.map(item => item.symbol) ?? []
    : trash?.items.map(item => item.symbol) ?? []).map(code => ({ market, code })));
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);

  useEffect(() => {
    let active = true;
    setLoading(true); setError(""); setSelected([]);
    // No timer refresh for the cold data scan; one user action, one read.
    void (async () => {
      try {
        const current = await getTargets(market);
        if (!active) return;
        setTargets(current); setTargetOffset(0); setPeriodDraft(null);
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
      else setNotice(action.kind === "remove" ? "수집 중단 · 저장 데이터 유지"
        : action.kind === "add" ? "추가 완료 · 수집 요청"
        : action.kind === "minute-policy" ? "분봉 수집 설정 저장 완료" : "모드 변경 완료");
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
  const policyBlocked = blocked || minuteDefault === undefined;
  const scenario = targets?.call_budget_scenario;
  function changeMinutePolicy(change: MinutePolicyChange) {
    if (policyBlocked || !targets) return;
    const version = targets.targets.version;
    void mutate({ kind: "minute-policy", expected_version: Number.isSafeInteger(version) ? version : undefined, ...change });
  }
  function selectCode(code: string, checked: boolean) {
    setSelected(previous => checked ? [...previous, code] : previous.filter(item => item !== code));
  }
  const total = tab === "data" ? data?.total : trash?.total;
  function changePage(value: number) { setData(null); setTrash(null); setOffset(value); }
  function switchTab(value: typeof tab) {
    if (value === tab) return;
    setData(null); setTrash(null); setTab(value); setOffset(0); setSelected([]);
  }

  return <section className="ds-card" style={{ padding: 16 }} aria-busy={loading || busy}>
    <div role="tablist" aria-label="데이터 관리" style={rowStyle}>
      {(["targets", "data", "trash"] as const).map(value => <button key={value} className={`ds-btn ${tab === value ? "ds-btn--primary" : "ds-btn--secondary"}`} role="tab" aria-selected={tab === value} disabled={busy || loading} onClick={() => switchTab(value)}>{{ targets: "수집 대상", data: "저장 데이터", trash: "삭제 이력" }[value]}</button>)}
      <button className="ds-btn ds-btn--secondary" disabled={loading || busy} onClick={() => setRevision(value => value + 1)}>새로고침</button>
    </div>
    {loading && !data && !trash && <p role="status">불러오는 중…</p>}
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
      <h2 className="ds-prose-h2" style={{ margin: "20px 0 12px" }}>수집 대상 · {market === "kr" ? "국내 주식" : "미국 주식"}</h2>
      <div style={rowStyle}><span>모드: {targets ? targets.targets.mode === "all" ? "전체" : "목록" : "미확인"}</span>
        {(["all", "list"] as const).map(mode => <button key={mode} className={`ds-btn ${targets?.targets.mode === mode ? "ds-btn--primary" : "ds-btn--secondary"}`} aria-pressed={targets?.targets.mode === mode} disabled={blocked || targets?.targets.mode === mode} onClick={() => void mutate({ kind: "mode", mode })}>{mode === "all" ? "전체 종목" : "지정 목록"}</button>)}
      </div>
      <p className="ds-stat-value" style={{ margin: "12px 0" }} aria-label="수집 대상 수">수집 대상 {targets?.effective_symbols?.length.toLocaleString() ?? "미확인"}종목</p>
      <section className="ds-card ds-stack" style={{ padding: 12, margin: "12px 0", gap: 10 }} aria-labelledby="minute-policy-title">
        <h3 id="minute-policy-title" className="ds-prose-h3">분봉 수집</h3>
        <div style={rowStyle}>
          <span>기본값 {minuteDefault === undefined ? "미확인" : minuteLabel(minuteDefault)}</span>
          <button className="ds-btn ds-btn--secondary" disabled={policyBlocked}
            onClick={() => changeMinutePolicy({ action: "set_default", enabled: !minuteDefault })}>
            기본값만 {minuteDefault ? "끄기" : "켜기"}
          </button>
          <span className="ds-muted">종목별 설정 유지</span>
        </div>
        <div style={rowStyle}>
          <button className="ds-btn ds-btn--secondary" disabled={policyBlocked}
            onClick={() => changeMinutePolicy({ action: "bulk_all", enabled: true })}>전체 분봉 켜기</button>
          <button className="ds-btn ds-btn--secondary" disabled={policyBlocked}
            onClick={() => changeMinutePolicy({ action: "bulk_all", enabled: false })}>전체 일·주·월·연봉만</button>
          <span className="ds-muted">전체 적용 시 종목별 설정 초기화</span>
        </div>
        {targets?.effective_minute_count !== undefined && <p>분봉 수집 대상 {targets.effective_minute_count.toLocaleString()}종목</p>}
        <p className="ds-muted">수집 설정을 바꿔도 저장한 봉은 계속 열람할 수 있습니다.</p>
        {market === "kr" ? <p>한투 1분봉을 수집해 3·5·15·60분 등으로 조립합니다 (KRX/NXT).</p>
          : <>
            {!!targets?.minute_supported_periods?.length && <fieldset>
              <legend>수집 분봉 주기</legend>
              <div style={rowStyle}>
                {targets.minute_supported_periods.map(period => <label key={period}>
                  <input type="checkbox" checked={periods.includes(period)} disabled={policyBlocked}
                    onChange={event => setPeriodDraft(event.target.checked ? [...periods, period] : periods.filter(item => item !== period))} />
                  {" "}{candlePeriodLabel(period)}
                </label>)}
                <button className="ds-btn ds-btn--secondary" disabled={policyBlocked || periods.length === 0
                  || (periods.length === savedPeriods.length && periods.every(period => savedPeriods.includes(period)))}
                  onClick={() => changeMinutePolicy({ action: "set_periods", periods })}>주기 저장</button>
              </div>
              {periods.length === 0 && <p>수집 주기를 하나 이상 선택하세요.</p>}
            </fieldset>}
            {scenario && <CallBudget scenario={scenario} />}
          </>}
      </section>
      {targets?.targets.mode === "all" && <p>전체 모드 · 종목 원본 목록에서 수집 제외·휴지통 종목을 뺀 대상입니다. 지정 목록은 별도로 보존됩니다.</p>}
      <form onSubmit={search} style={rowStyle}><input className="ds-input" aria-label="수집 종목 검색" placeholder="종목명·코드" value={query} onChange={e => { setQuery(e.target.value); setMatches([]); setNotice(""); searchSequence.current++; }} /><button className="ds-btn" disabled={searching || !query.trim()}>검색</button></form>
      {searching && <p role="status">검색 중…</p>}
      <ul>{matches.map(item => <li key={item.code}>{item.code} {item.name} <button className="ds-btn" disabled={blocked || targets?.targets.mode !== "list" || targets.targets.symbols.some(row => row.code === item.code)} onClick={() => void mutate({ kind: "add", codes: [item.code] })}>추가</button></li>)}</ul>
      <div style={{ ...rowStyle, margin: "12px 0" }}>
        <label style={rowStyle}>분봉 수집 필터
          <select className="ds-input" value={minuteFilter}
            onChange={event => { setMinuteFilter(event.target.value as MinuteFilter); setTargetOffset(0); }}>
            <option value="all">전체</option>
            <option value="minute">{minuteOnLabel}</option>
            <option value="period">{minuteOffLabel}</option>
          </select>
        </label>
        <fieldset>
          <legend>선택 종목 일괄 적용 ({selected.length})</legend>
          <div style={rowStyle}>
            {[true, false].map(enabled => <button key={String(enabled)} className="ds-btn ds-btn--secondary"
              disabled={policyBlocked || !selected.length}
              onClick={() => changeMinutePolicy({ action: "bulk_selected", codes: selected, enabled })}>{minuteLabel(enabled)}</button>)}
            {selected.length > 0 && <button className="ds-btn ds-btn--secondary" onClick={() => setSelected([])}>선택 해제</button>}
          </div>
        </fieldset>
      </div>
      <div className="ds-table-scroll"><table className="ds-table" style={{ width: "100%" }}>
        <thead><tr><th>선택</th><th>종목</th><th>분봉 설정</th><th>진행</th><th>봉별 진행</th><th>수집</th></tr></thead>
        <tbody>{visibleTargets.map(item => {
          const row = progress?.symbols.find(row => row.code === item.code);
          const eligible = effectiveCodes.has(item.code);
          const enabled = minuteEnabled(item.code);
          return <tr key={item.code}>
            <td><input type="checkbox" aria-label={`${item.code} 선택`} checked={selected.includes(item.code)}
              disabled={policyBlocked || !eligible} onChange={event => selectCode(item.code, event.target.checked)} /></td>
            <td>{nameOf(market, item.code) || "종목명 미확인"}<br /><small className="ds-muted">{item.code}</small></td>
            <td>{eligible && enabled !== undefined
              ? <button className="ds-btn ds-btn--secondary" aria-label={`${item.code} 분봉 수집`} aria-pressed={enabled}
                disabled={policyBlocked} onClick={() => changeMinutePolicy({ action: "bulk_selected", codes: [item.code], enabled: !enabled })}>{minuteLabel(enabled)}</button>
              : eligible ? "미확인" : "수집 대상 아님"}</td>
            <td>{row ? progressLabel(row.state) : "추가 요청 기록 없음"}</td>
            <td>{row?.requests.map(leg => `${candleMarketLabel(leg.market)} ${candlePeriodLabel(leg.timeframe)} ${progressLabel(leg.state)}${leg.progress_percent === null ? "" : ` ${leg.progress_percent}%`}`).join(" · ") || "정기 수집 진행은 수집 현황에서 확인"}</td>
            <td><button className="ds-btn ds-btn--secondary" disabled={blocked || targets?.targets.mode !== "list"}
              onClick={() => void mutate({ kind: "remove", codes: [item.code] })}>제외</button></td>
          </tr>;
        })}</tbody>
      </table></div>
      <div style={{ ...rowStyle, marginTop: 12 }}><b>표시 목록 {targetRows.length.toLocaleString()}종목 · {targetRows.length ? `${targetOffset + 1}–${Math.min(targetOffset + 50, targetRows.length)}` : "0"}번째</b><button className="ds-btn ds-btn--secondary" disabled={targetOffset === 0} onClick={() => setTargetOffset(n => Math.max(0, n - 50))}>이전 대상</button><button className="ds-btn ds-btn--secondary" disabled={targetOffset + 50 >= targetRows.length} onClick={() => setTargetOffset(n => n + 50)}>다음 대상 (50종목씩)</button></div>
      {!loading && targets?.targets.mode === "all" && !targets.effective_symbols && <p>이 서버는 전체 종목 목록을 제공하지 않습니다. 수동 지정 목록 {targets.targets.symbols.length}개와 전체 수집 대상 수는 다릅니다.</p>}
      <p className="ds-muted">대상 설정 변경: {statusTimestamp(targets?.targets.updated_at)} · 이번 조회: {statusTimestamp(targets?.observed_at)}</p>
    </>}
    {tab === "data" && <>
      <h2>저장 데이터</h2>
      <p>선택한 저장 데이터를 바로 삭제합니다. 수집 대상 목록은 유지됩니다.</p>
      <button className="ds-btn" disabled={blocked || !selected.length} onClick={() => void mutate({ kind: "trash", codes: selected })}>선택 삭제 ({selected.length})</button>
      <div className="ds-table-scroll"><table className="ds-table" style={{ width: "100%" }}><thead><tr><th>선택</th><th>종목·시장</th><th>봉·기간·크기</th><th>수집 대상</th><th>삭제</th></tr></thead>
        <tbody>{data?.items.map(item => <tr key={item.symbol}>
          <td><input type="checkbox" aria-label={`${item.symbol} 선택`} checked={selected.includes(item.symbol)} disabled={blocked || !item.delete_allowed} onChange={e => selectCode(item.symbol, e.target.checked)} /></td>
          <td>{nameOf(item.market, item.display_symbol ?? item.symbol) || "종목명 미확인"}<br /><small className="ds-muted">{item.display_symbol ?? item.symbol} · {item.market === "kr" ? "국내 주식" : "미국 주식"}{identityBadge(item)}</small></td>
          <td>{item.coordinates.map(c => {
            const { coordinate, venue, timeframe } = coordinateLabels(c);
            return <div key={coordinate}>{candleMarketLabel(venue)} · {candlePeriodLabel(timeframe)} · {dateLabel(c.range.from_ts)} ~ {dateLabel(c.range.to_ts)} · {c.bytes.toLocaleString()} B</div>;
          })}</td>
          <td>{item.collection_target === null ? "미확인" : item.collection_target ? "대상" : "대상 아님"}</td>
          <td><button className="ds-btn" disabled={blocked || !item.delete_allowed} onClick={() => void mutate({ kind: "trash", codes: [item.symbol] })}>삭제</button>{!item.delete_allowed && <small> {item.delete_reason && /[가-힣]/.test(item.delete_reason) ? item.delete_reason : coordinateStateLabel(item.delete_reason)}</small>}</td>
        </tr>)}</tbody>
      </table></div>
      <p className="ds-muted">데이터 기준: {statusTimestamp(data?.data_observed_at)}</p>
    </>}
    {tab === "trash" && <>
      <h2>삭제 이력</h2><p>새 삭제 요청은 바로 처리합니다. 이전 휴지통 기록은 기존 복원 기한을 따릅니다.</p>
      <div className="ds-table-scroll"><table className="ds-table" style={{ width: "100%" }}><thead><tr><th>종목</th><th>시장·봉 주기</th><th>남은 기간</th><th>복원</th></tr></thead>
        <tbody>{trash?.items.map(item => <tr key={item.id}><td>{nameOf(market, item.display_symbol ?? item.symbol) || "종목명 미확인"}<br /><small className="ds-muted">{item.display_symbol ?? item.symbol}{identityBadge(item)}</small></td><td>{item.coordinates.map(c => {
          const { coordinate, venue, timeframe } = coordinateLabels(c);
          return <div key={coordinate}>{candleMarketLabel(venue)} · {candlePeriodLabel(timeframe)}</div>;
        })}</td><td>{item.state === "deleted" ? "삭제 완료" : item.state === "restored" ? "복원됨" : item.status === "permanent_delete_pending" || item.remaining_seconds <= 0 ? "영구 삭제 대기" : `${Math.ceil(item.remaining_seconds / 86400)}일`}<small> · {statusTimestamp(item.expires_at)}</small></td><td><button className="ds-btn" disabled={blocked || item.state !== "trashed" || item.remaining_seconds <= 0} onClick={() => void mutate({ kind: "restore", codes: [item.symbol] })}>복원</button></td></tr>)}</tbody>
      </table></div>
    </>}
    {tab !== "targets" && <div style={{ ...rowStyle, marginTop: 12 }}><span>전체 {total ?? "미확인"}종목{total !== undefined && total > 0 ? ` · ${offset + 1}부터` : ""}</span><button className="ds-btn" disabled={loading || busy || offset === 0} onClick={() => changePage(Math.max(0, offset - 50))}>이전</button><button className="ds-btn" disabled={loading || busy || total === undefined || offset + 50 >= total} onClick={() => changePage(offset + 50)}>다음</button>{!loading && total === 0 && <span>데이터 없음</span>}</div>}
  </section>;
}


function CallBudget({ scenario }: { scenario: NonNullable<TargetView["call_budget_scenario"]> }) {
  const hours = (calls: number) => (calls * scenario.seconds_per_call / 3600).toFixed(1);
  const min = scenario.seven_period_calls_per_day_min;
  const max = scenario.seven_period_calls_per_day_max;
  return <div className="ds-muted">
    <p><strong>추정 시나리오 · SLA 아님</strong></p>
    <p>{scenario.symbols.toLocaleString()}종목 · 7주기 기준 거래일당 {min.toLocaleString()}–{max.toLocaleString()}회 호출.
      단일 키로 호출당 {scenario.seconds_per_call.toFixed(2)}초 적용 시 {hours(min)}–{hours(max)}시간.</p>
    <p>120·240분을 더한 9주기는 거래일당 {scenario.nine_period_additional_calls_per_day.toLocaleString()}회 추가.
      재시도·겹침 등 추정 보정계수 {scenario.overhead_factor}.</p>
  </div>;
}
