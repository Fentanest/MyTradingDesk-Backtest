"use client";

import type { ScreenerMode, UniverseMarket } from "@/lib/api/universes";
import type { ScreenerForm } from "./useScreenerForm";

export interface ScreenerCriteriaCopy {
  modePitLabel: string;
  snapshotNotice: string;
  advDaysLabel: string;
  submitLabel: string;
}

export function ScreenerCriteriaFields({
  form,
  market,
  busy,
  copy,
  onRun,
}: {
  form: ScreenerForm;
  market: UniverseMarket;
  busy: boolean;
  copy: ScreenerCriteriaCopy;
  onRun: () => void | Promise<void>;
}) {
  const {
    mode, setMode, asOf, setAsOf, preset, setPreset,
    minPrice, setMinPrice, maxPrice, setMaxPrice,
    advDays, setAdvDays, minAdv, setMinAdv,
    returnDays, setReturnDays, minReturn, setMinReturn,
    maxVol, setMaxVol, rankBy, setRankBy, limit, setLimit,
    industry, setIndustry,
  } = form;

  return (
    <>
      <div className="ds-row ds-screener-fields">
        <label className="ds-field">
          <span className="ds-label">모드</span>
          <select className="ds-select" value={mode} onChange={(event) => setMode(event.target.value as ScreenerMode)}>
            <option value="pit">{copy.modePitLabel}</option>
            <option value="current_snapshot">현재 종목 추출 전용</option>
          </select>
        </label>
        {mode === "pit"
          ? <label className="ds-field"><span className="ds-label">기준일</span><input className="ds-input" type="date" value={asOf} onChange={(event) => setAsOf(event.target.value)} /></label>
          : <span className="ds-badge ds-badge--muted">{copy.snapshotNotice}</span>}
        <label className="ds-field" style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
          <input type="checkbox" checked={preset} onChange={(event) => setPreset(event.target.checked)} />
          <span className="ds-label">수집 대상 종목만</span>
        </label>
      </div>
      <div className="ds-row ds-screener-fields">
        <label className="ds-field"><span className="ds-label">최소 종가</span><input className="ds-input" aria-label="최소 종가" placeholder="최소 종가" value={minPrice} onChange={(event) => setMinPrice(event.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">최대 종가</span><input className="ds-input" aria-label="최대 종가" placeholder="최대 종가" value={maxPrice} onChange={(event) => setMaxPrice(event.target.value)} /></label>
        <label className="ds-field"><span className="ds-label">{copy.advDaysLabel}</span><input className="ds-input" aria-label="ADV 일수" placeholder="ADV 일수" value={advDays} onChange={(event) => setAdvDays(event.target.value)} /></label>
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
        {mode === "current_snapshot" && market === "us" && (
          <label className="ds-field"><span className="ds-label">업종 코드(현재값)</span><input className="ds-input" aria-label="업종 코드(현재값)" placeholder="업종 코드(현재값)" value={industry} onChange={(event) => setIndustry(event.target.value)} /></label>
        )}
        <button type="button" className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy || (mode === "pit" && !asOf)} onClick={() => void onRun()}>
          {copy.submitLabel}
        </button>
      </div>
    </>
  );
}
