"use client";

import { useCallback, useEffect, useState } from "react";
import {
  buildSnapshot, deleteUniverse, exportUniverse, getUniverse, isBacktestSafe, listUniverses, runScreener, saveUniverse,
  type ScreenerMode, type ScreenerRequest, type ScreenerResult, type UniverseSummary,
} from "@/lib/api/universes";

interface Props {
  market: "kr" | "us";
  stocks: string[];
  /** Replaces the backtest stock list (shared by the KR and US pages). */
  onApply: (codes: string[]) => void;
}

const num = (raw: string) => (raw.trim() === "" || Number.isNaN(Number(raw)) ? undefined : Number(raw));

export function UniverseScreenerPanel({ market, stocks, onApply }: Props) {
  const [mode, setMode] = useState<ScreenerMode>("pit");
  const [asOf, setAsOf] = useState("");
  const [preset, setPreset] = useState(true);
  const [minPrice, setMinPrice] = useState("");
  const [maxPrice, setMaxPrice] = useState("");
  const [advDays, setAdvDays] = useState("20");
  const [minAdv, setMinAdv] = useState("");
  const [returnDays, setReturnDays] = useState("20");
  const [minReturn, setMinReturn] = useState("");
  const [maxVol, setMaxVol] = useState("");
  const [rankBy, setRankBy] = useState<NonNullable<ScreenerRequest["rank_by"]> | "">("");
  const [limit, setLimit] = useState("50");
  const [industry, setIndustry] = useState("");
  const [result, setResult] = useState<ScreenerResult | null>(null);
  const [filters, setFilters] = useState<Record<string, unknown>>({});
  const [saved, setSaved] = useState<UniverseSummary[]>([]);
  const [saveId, setSaveId] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");

  const refresh = useCallback(async () => {
    try { setSaved((await listUniverses()).filter((u) => u.market === market)); }
    catch (e) { setMessage(e instanceof Error ? e.message : "유니버스 목록을 불러오지 못했습니다."); }
  }, [market]);
  useEffect(() => { void refresh(); }, [refresh]);

  const guard = async (work: () => Promise<void>) => {
    setBusy(true); setMessage("");
    try { await work(); } catch (e) { setMessage(e instanceof Error ? e.message : "요청에 실패했습니다."); }
    finally { setBusy(false); }
  };

  const run = () => guard(async () => {
    const request: ScreenerRequest = {
      mode, market, preset: preset ? "collection-targets" : undefined,
      as_of: mode === "pit" ? asOf : undefined,
      min_price: num(minPrice), max_price: num(maxPrice),
      adv_days: num(minAdv) !== undefined || rankBy === "adv" ? num(advDays) : undefined, min_adv: num(minAdv),
      return_days: num(minReturn) !== undefined || rankBy === "return_pct" ? num(returnDays) : undefined, min_return_pct: num(minReturn),
      volatility_days: num(maxVol) !== undefined || rankBy === "volatility_pct" ? 20 : undefined, max_volatility_pct: num(maxVol),
      rank_by: rankBy || undefined, rank_order: "desc", limit: num(limit),
      industry_code: mode === "current_snapshot" && industry.trim() ? industry.trim() : undefined,
    };
    const clean = Object.fromEntries(Object.entries(request).filter(([, v]) => v !== undefined));
    setFilters(clean);
    setResult(await runScreener(clean as unknown as ScreenerRequest));
  });

  const download = (id: string, format: "json" | "csv") => guard(async () => {
    const url = URL.createObjectURL(await exportUniverse(id, format));
    const link = document.createElement("a");
    link.href = url; link.download = `${id}.${format}`; link.click();
    URL.revokeObjectURL(url);
  });

  return (
    <section className="ds-stack" aria-label="유니버스 스크리너" data-testid="universe-screener">
      <p className="ds-eyebrow">유니버스 스크리너 ({market === "kr" ? "국장" : "미장"})</p>
      <div className="ds-row ds-screener-fields">
        <label className="ds-field"><span className="ds-label">모드</span>
          <select className="ds-select" value={mode} onChange={(e) => setMode(e.target.value as ScreenerMode)}>
            <option value="pit">백테스트용 PIT (기준일 시점)</option>
            <option value="current_snapshot">현재 종목 추출 전용</option>
          </select>
        </label>
        {mode === "pit"
          ? <label className="ds-field"><span className="ds-label">기준일</span><input className="ds-input" type="date" value={asOf} onChange={(e) => setAsOf(e.target.value)} /></label>
          : <span className="ds-badge ds-badge--muted">현재 종목 추출 전용 — 백테스트 PIT 불가</span>}
        <label className="ds-field" style={{ flexDirection: "row", alignItems: "center", gap: 8 }}><input type="checkbox" checked={preset} onChange={(e) => setPreset(e.target.checked)} /> <span className="ds-label">수집 대상 종목만</span></label>
      </div>
      <div className="ds-row ds-screener-fields">
        <label className="ds-field"><span className="ds-label">최소 종가</span><input className="ds-input" aria-label="최소 종가" placeholder="최소 종가" value={minPrice} onChange={(e) => setMinPrice(e.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">최대 종가</span><input className="ds-input" aria-label="최대 종가" placeholder="최대 종가" value={maxPrice} onChange={(e) => setMaxPrice(e.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">ADV 일수 (평균 거래대금 일수)</span><input className="ds-input" aria-label="ADV 일수" placeholder="ADV 일수" value={advDays} onChange={(e) => setAdvDays(e.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">최소 평균 거래대금</span><input className="ds-input" aria-label="최소 평균 거래대금" placeholder="최소 평균 거래대금" value={minAdv} onChange={(e) => setMinAdv(e.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">수익률 일수</span><input className="ds-input" aria-label="수익률 일수" placeholder="수익률 일수" value={returnDays} onChange={(e) => setReturnDays(e.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">최소 수익률 (%)</span><input className="ds-input" aria-label="최소 수익률(%)" placeholder="최소 수익률(%)" value={minReturn} onChange={(e) => setMinReturn(e.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">최대 변동성 (%, 20일)</span><input className="ds-input" aria-label="최대 변동성(%)" placeholder="최대 변동성(%, 20일)" value={maxVol} onChange={(e) => setMaxVol(e.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">정렬 기준</span><select className="ds-select" aria-label="정렬 기준" value={rankBy} onChange={(e) => setRankBy(e.target.value as typeof rankBy)}>
          <option value="">정렬 없음(코드순)</option>
          <option value="adv">평균 거래대금</option><option value="return_pct">수익률</option>
          <option value="volatility_pct">변동성</option><option value="close">종가</option>
        </select></label>
        <label className="ds-field"><span className="ds-label">상위 N</span><input className="ds-input" aria-label="상위 N" placeholder="상위 N" value={limit} onChange={(e) => setLimit(e.target.value)} /></label>
        {mode === "current_snapshot" && market === "us" && (
          <label className="ds-field"><span className="ds-label">업종 코드(현재값)</span><input className="ds-input" aria-label="업종 코드(현재값)" placeholder="업종 코드(현재값)" value={industry} onChange={(e) => setIndustry(e.target.value)} /></label>
        )}
        <button className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy || (mode === "pit" && !asOf)} onClick={run}>종목 추출</button>
      </div>
      {message && <p role="alert">{message}</p>}
      {result && (
        <div className="ds-stack" data-testid="screener-result">
          <p>
            <span className="ds-badge">{result.kind === "static_pit" ? `PIT ${result.as_of}` : "현재 종목 추출 전용 — 백테스트 PIT 불가"}</span>{" "}
            {result.matched_count}종목 (표시 {result.symbols.length})
          </p>
          {result.warnings.map((w) => <p key={w} className="ds-eyebrow">{w}</p>)}
          <div className="ds-row ds-backtest-wrap">
            <button className="ds-btn ds-btn--utility ds-btn--sm" disabled={result.symbols.length === 0}
              onClick={() => onApply(result.symbols.map((s) => s.code))}>
              백테스트 종목에 반영{isBacktestSafe(result.kind) ? "" : " (PIT 아님)"}
            </button>
            <input className="ds-input" aria-label="저장 id" placeholder="저장 id (영문·숫자·._-)" value={saveId} onChange={(e) => setSaveId(e.target.value)} />
            <button className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy || !saveId || result.symbols.length === 0}
              onClick={() => guard(async () => { await saveUniverse(buildSnapshot(saveId, saveId, result, filters)); await refresh(); })}>
              유니버스 저장
            </button>
          </div>
        </div>
      )}
      {saved.length > 0 && (
        <ul className="ds-stack" aria-label="저장된 유니버스">
          {saved.map((u) => (
            <li key={u.id} className="ds-row ds-backtest-wrap">
              <span className="ds-num">{u.id}</span>
              <span className="ds-badge ds-badge--muted">{u.kind === "static_pit" ? `PIT ${u.as_of ?? ""}` : "현재 종목 전용"}</span>
              <span>{u.symbol_count}종목</span>
              <button className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy}
                onClick={() => guard(async () => { onApply((await getUniverse(u.id)).symbols.map((s) => s.code)); })}>불러오기</button>
              <button className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy} onClick={() => download(u.id, "json")}>JSON</button>
              <button className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy} onClick={() => download(u.id, "csv")}>CSV</button>
              <button className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy}
                onClick={() => guard(async () => { await deleteUniverse(u.id); await refresh(); })}>삭제</button>
            </li>
          ))}
        </ul>
      )}
      <p className="ds-eyebrow">현재 선택 {stocks.length}종목</p>
    </section>
  );
}

export default UniverseScreenerPanel;
