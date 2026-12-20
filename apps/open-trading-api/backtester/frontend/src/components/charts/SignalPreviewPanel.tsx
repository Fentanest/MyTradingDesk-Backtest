"use client";
import { useEffect, useRef, useState } from "react";
import { ApiError } from "@/lib/api/client";
import { previewStrategySignals, type PreviewMarket, type SignalPreviewResponse } from "@/lib/api/signal-preview";
import {
  applySignalPreviewInitial,
  resolveSignalPreviewInitial,
  signalPreviewSyncSignature,
} from "@/lib/strategy-editor/signal-preview-sync";
import { PriceSignalChart } from "./PriceSignalChart";

const TIMEFRAMES = ["1d", "60m", "30m", "15m", "5m", "1m"] as const;

interface Props {
  yaml: string;
  disabled?: boolean;
  initial?: { market?: PreviewMarket; symbol?: string; timeframe?: string; startDate?: string; endDate?: string };
  symbols?: string[];
}

/** 전략 편집기·백테스트 결과 공용 "차트 신호 미리보기" 패널. */
export function SignalPreviewPanel({ yaml, disabled, initial, symbols }: Props) {
  const initialValues = resolveSignalPreviewInitial(initial, symbols);
  const initialKey = signalPreviewSyncSignature(initialValues);
  const latestInitialRef = useRef(initialValues);
  latestInitialRef.current = initialValues;
  const appliedInitialKeyRef = useRef(initialKey);
  const [market, setMarket] = useState<PreviewMarket>(initialValues.market);
  const [symbol, setSymbol] = useState(initialValues.symbol);
  const [timeframe, setTimeframe] = useState(initialValues.timeframe);
  const [start, setStart] = useState(initialValues.startDate);
  const [end, setEnd] = useState(initialValues.endDate);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [data, setData] = useState<SignalPreviewResponse | null>(null);
  const seq = useRef(0);

  useEffect(() => {
    if (appliedInitialKeyRef.current === initialKey) return;
    appliedInitialKeyRef.current = initialKey;
    const applied = applySignalPreviewInitial(
      { market, symbol, timeframe, startDate: start, endDate: end },
      latestInitialRef.current,
    );
    if (!applied.resetResult) return;
    setMarket(applied.state.market);
    setSymbol(applied.state.symbol);
    setTimeframe(applied.state.timeframe);
    setStart(applied.state.startDate);
    setEnd(applied.state.endDate);
    // 이전 결과·오류·진행 중 요청이 새 결과의 입력에 붙지 않게 무효화한다.
    seq.current += 1;
    setData(null);
    setError("");
    setBusy(false);
  }, [initialKey, market, symbol, timeframe, start, end]);

  async function run() {
    const mine = ++seq.current;
    setBusy(true); setError("");
    try {
      const response = await previewStrategySignals({ strategy_yaml: yaml, market, symbol: symbol.trim(), timeframe, start_date: start, end_date: end });
      if (mine === seq.current) setData(response);
    } catch (e) {
      if (mine !== seq.current) return;
      setData(null);
      setError(e instanceof ApiError || e instanceof Error ? e.message : "미리보기를 만들지 못했습니다.");
    } finally { if (mine === seq.current) setBusy(false); }
  }

  const ready = Boolean(symbol.trim() && start && end && yaml);
  return <section className="se-stack ds-signal-preview" aria-label="차트 신호 미리보기">
    <h2>차트 신호 미리보기</h2>
    <div className="ds-row ds-signal-preview-fields">
      <label className="ds-field"><span className="ds-label">시장</span><select className="ds-select" value={market} onChange={e => setMarket(e.target.value as PreviewMarket)}><option value="kr">국장</option><option value="us">미장</option></select></label>
      <label className="ds-field"><span className="ds-label">종목</span><input className="ds-input" list="signal-preview-symbols" value={symbol} onChange={e => setSymbol(e.target.value)} /></label>
      {symbols && <datalist id="signal-preview-symbols">{symbols.map(s => <option key={s} value={s} />)}</datalist>}
      <label className="ds-field"><span className="ds-label">주기</span><select className="ds-select" value={timeframe} onChange={e => setTimeframe(e.target.value)}>{TIMEFRAMES.map(t => <option key={t} value={t}>{t}</option>)}</select></label>
      <label className="ds-field"><span className="ds-label">시작일</span><input className="ds-input" type="date" value={start} onChange={e => setStart(e.target.value)} /></label>
      <label className="ds-field"><span className="ds-label">종료일</span><input className="ds-input" type="date" value={end} onChange={e => setEnd(e.target.value)} /></label>
      <button type="button" className="ds-btn ds-btn--secondary" disabled={disabled || busy || !ready} onClick={() => void run()}>{busy ? "계산 중…" : "미리보기 실행"}</button>
    </div>
    {error && <p role="alert" className="se-error">{error}</p>}
    {data && <PriceSignalChart data={data} />}
  </section>;
}
