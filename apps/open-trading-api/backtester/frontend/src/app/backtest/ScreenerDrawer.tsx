"use client";

import { useState } from "react";
import {
  isBacktestSafe,
  runScreener,
  type ScreenerMode,
  type ScreenerRequest,
  type ScreenerResult,
} from "@/lib/api/universes";

interface Props {
  market: "kr" | "us";
  stocks: string[];
  onApply: (codes: string[]) => void;
}

const num = (raw: string) => (raw.trim() === "" || Number.isNaN(Number(raw)) ? undefined : Number(raw));

/** 종목 검색 아래 접이식 서랍에 들어가는 경량 유니버스 스크리너. */
export function ScreenerDrawer({ market, stocks, onApply }: Props) {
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
  const [result, setResult] = useState<ScreenerResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");

  const run = async () => {
    setBusy(true);
    setMessage("");
    try {
      const request: ScreenerRequest = {
        mode,
        market,
        preset: preset ? "collection-targets" : undefined,
        as_of: mode === "pit" ? asOf : undefined,
        min_price: num(minPrice),
        max_price: num(maxPrice),
        adv_days: num(minAdv) !== undefined || rankBy === "adv" ? num(advDays) : undefined,
        min_adv: num(minAdv),
        return_days: num(minReturn) !== undefined || rankBy === "return_pct" ? num(returnDays) : undefined,
        min_return_pct: num(minReturn),
        volatility_days: num(maxVol) !== undefined || rankBy === "volatility_pct" ? 20 : undefined,
        max_volatility_pct: num(maxVol),
        rank_by: rankBy || undefined,
        rank_order: "desc",
        limit: num(limit),
      };
      const clean = Object.fromEntries(Object.entries(request).filter(([, value]) => value !== undefined));
      setResult(await runScreener(clean as unknown as ScreenerRequest));
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "종목을 추출하지 못했습니다.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="ds-stack se-screener-drawer" aria-label="유니버스 스크리너" data-testid="backtest-screener-drawer">
      <div className="ds-row ds-screener-fields">
        <label className="ds-field">
          <span className="ds-label">모드</span>
          <select className="ds-select" value={mode} onChange={(event) => setMode(event.target.value as ScreenerMode)}>
            <option value="pit">당시 상장 종목 기준 (생존편향 방지)</option>
            <option value="current_snapshot">현재 종목 추출 전용</option>
          </select>
        </label>
        {mode === "pit"
          ? <label className="ds-field"><span className="ds-label">기준일</span><input className="ds-input" type="date" value={asOf} onChange={(event) => setAsOf(event.target.value)} /></label>
          : <span className="ds-badge ds-badge--muted">현재 종목 추출 전용 · 백테스트 생존편향 검증 불가</span>}
        <label className="ds-field" style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
          <input type="checkbox" checked={preset} onChange={(event) => setPreset(event.target.checked)} />
          <span className="ds-label">수집 대상 종목만</span>
        </label>
      </div>
      <div className="ds-row ds-screener-fields">
        <label className="ds-field"><span className="ds-label">최소 종가</span><input className="ds-input" aria-label="최소 종가" placeholder="최소 종가" value={minPrice} onChange={(event) => setMinPrice(event.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">최대 종가</span><input className="ds-input" aria-label="최대 종가" placeholder="최대 종가" value={maxPrice} onChange={(event) => setMaxPrice(event.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">ADV 일수</span><input className="ds-input" aria-label="ADV 일수" placeholder="ADV 일수" value={advDays} onChange={(event) => setAdvDays(event.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">최소 평균 거래대금</span><input className="ds-input" aria-label="최소 평균 거래대금" placeholder="최소 평균 거래대금" value={minAdv} onChange={(event) => setMinAdv(event.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">수익률 일수</span><input className="ds-input" aria-label="수익률 일수" placeholder="수익률 일수" value={returnDays} onChange={(event) => setReturnDays(event.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">최소 수익률 (%)</span><input className="ds-input" aria-label="최소 수익률(%)" placeholder="최소 수익률(%)" value={minReturn} onChange={(event) => setMinReturn(event.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">최대 변동성 (%, 20일)</span><input className="ds-input" aria-label="최대 변동성(%)" placeholder="최대 변동성(%, 20일)" value={maxVol} onChange={(event) => setMaxVol(event.target.value)} /></label>
        <label className="ds-field">
          <span className="ds-label">정렬 기준</span>
          <select className="ds-select" aria-label="정렬 기준" value={rankBy} onChange={(event) => setRankBy(event.target.value as typeof rankBy)}>
            <option value="">정렬 없음(코드순)</option>
            <option value="adv">평균 거래대금</option>
            <option value="return_pct">수익률</option>
            <option value="volatility_pct">변동성</option>
            <option value="close">종가</option>
          </select>
        </label>
        <label className="ds-field"><span className="ds-label">상위 N</span><input className="ds-input" aria-label="상위 N" placeholder="상위 N" value={limit} onChange={(event) => setLimit(event.target.value)} /></label>
        <button type="button" className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy || (mode === "pit" && !asOf)} onClick={() => void run()}>
          {busy ? "추출 중…" : "종목 추출"}
        </button>
      </div>
      {message && <p role="alert">{message}</p>}
      {result && (
        <div className="ds-stack" data-testid="screener-result">
          <p>
            <span className="ds-badge">{result.kind === "static_pit" ? `기준일 ${result.as_of} 상장 종목` : "현재 종목 추출 전용"}</span>{" "}
            {result.matched_count}종목 (표시 {result.symbols.length})
          </p>
          {result.warnings.map((warning) => <p key={warning} className="ds-eyebrow">{warning}</p>)}
          <div className="ds-row ds-backtest-wrap">
            <button
              type="button"
              className="ds-btn ds-btn--utility ds-btn--sm"
              disabled={result.symbols.length === 0}
              onClick={() => onApply(result.symbols.map((symbol) => symbol.code))}
            >
              백테스트 종목에 반영{isBacktestSafe(result.kind) ? "" : " (생존편향 검증 불가)"}
            </button>
          </div>
        </div>
      )}
      <p className="ds-eyebrow">현재 선택 {stocks.length}종목</p>
    </section>
  );
}
