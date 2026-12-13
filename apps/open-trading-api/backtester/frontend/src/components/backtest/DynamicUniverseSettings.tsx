import {
  DEFAULT_DYNAMIC_UNIVERSE_DRAFT, MAX_DYNAMIC_CANDIDATES, MAX_DYNAMIC_TOP_N, RANK_BY_LABEL,
  dynamicUniverseProblem, type DynamicUniverseDraft,
} from "@/lib/api/backtest-dynamic-universe";
import type { DynamicUniverseRankBy } from "@/types/backtest";

const RANK_OPTIONS: DynamicUniverseRankBy[] = ["return_pct", "adv", "volatility_pct", "rsi", "close"];

/**
 * 동적 유니버스(주기 재스크리닝) 설정. 국장·미장 공용이며, 후보군은 위에서 고른 종목이다.
 * 매 리밸런싱 시점에는 그 시점까지의 확정 봉과 당시 상장 증거만 쓴다.
 */
export function DynamicUniverseSettings({ draft, onChange, candidateCount }: {
  draft: DynamicUniverseDraft;
  onChange: (next: DynamicUniverseDraft) => void;
  candidateCount: number;
}) {
  const set = <K extends keyof DynamicUniverseDraft>(key: K, value: DynamicUniverseDraft[K]) => onChange({ ...draft, [key]: value });
  const text = (key: keyof DynamicUniverseDraft, label: string, unit?: string) => (
    <div className="ds-field">
      <label className="ds-label">{label}{unit ? ` (${unit})` : ""}</label>
      <input type="number" value={draft[key]} onChange={e => set(key, e.target.value as never)} className="ds-input ds-num" />
    </div>
  );
  const problem = dynamicUniverseProblem(draft, candidateCount);
  return (
    <div className="ds-stack" data-testid="backtest-dynamic-universe">
      <div className="ds-grid-2">
        <div className="ds-field">
          <label className="ds-label">리밸런싱 주기</label>
          <select value={draft.schedule} onChange={e => set("schedule", e.target.value as DynamicUniverseDraft["schedule"])} className="ds-select">
            <option value="monthly">매월 첫 거래봉</option>
            <option value="weekly">매주 첫 거래봉</option>
            <option value="every_n_bars">N봉마다</option>
          </select>
        </div>
        {draft.schedule === "every_n_bars" ? text("everyNBars", "봉 간격") : null}
        {text("topN", `편입 종목 수 (최대 ${MAX_DYNAMIC_TOP_N})`)}
        <div className="ds-field">
          <label className="ds-label">순위 기준</label>
          <select value={draft.rankBy} onChange={e => set("rankBy", e.target.value as DynamicUniverseRankBy)} className="ds-select">
            {RANK_OPTIONS.map(key => <option key={key} value={key}>{RANK_BY_LABEL[key]}</option>)}
          </select>
        </div>
        <div className="ds-field">
          <label className="ds-label">순위 방향</label>
          <select value={draft.rankOrder} onChange={e => set("rankOrder", e.target.value as "desc" | "asc")} className="ds-select">
            <option value="desc">높은 순</option>
            <option value="asc">낮은 순</option>
          </select>
        </div>
        {text("returnDays", "수익률 계산 기간", "봉")}
        {text("minReturnPct", "최소 수익률", "%")}
        {text("advDays", "거래대금 평균 기간", "봉")}
        {text("minAdv", "최소 평균 거래대금")}
        {text("volatilityDays", "변동성 계산 기간", "봉")}
        {text("minVolatilityPct", "최소 변동성", "%")}
        {text("maxVolatilityPct", "최대 변동성", "%")}
        {text("rsiDays", "RSI 기간", "봉")}
        {text("minRsi", "최소 RSI")}
        {text("maxRsi", "최대 RSI")}
        {text("minPrice", "최소 종가")}
        {text("maxPrice", "최대 종가")}
      </div>
      <p className="ds-hint">
        후보군은 위에서 선택한 종목입니다(최대 {MAX_DYNAMIC_CANDIDATES}개, 현재 {candidateCount}개). 일봉에서만 실행되며, 업종처럼 현재 시점 값만 있는 조건은 쓸 수 없습니다.
      </p>
      {problem ? <p role="alert" className="ds-hint ds-backtest-danger-text">{problem}</p> : null}
      <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => onChange(DEFAULT_DYNAMIC_UNIVERSE_DRAFT)}>기본값으로 되돌리기</button>
    </div>
  );
}
