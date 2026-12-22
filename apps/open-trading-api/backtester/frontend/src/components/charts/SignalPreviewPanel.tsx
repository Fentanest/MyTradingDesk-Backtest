"use client";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ApiError } from "@/lib/api/client";
import { previewStrategySignals, type PreviewMarket, type SignalPreviewResponse } from "@/lib/api/signal-preview";
import {
  SIGNAL_PREVIEW_KR_VENUES,
  SIGNAL_PREVIEW_US_SESSIONS,
  applySignalPreviewInitial,
  buildSignalPreviewRequest,
  getYamlExternalSeriesPreviewNotice,
  resolveSignalPreviewInitial,
  resolveSignalPreviewSessionContext,
  shouldAutoRunSignalPreview,
  signalPreviewSyncSignature,
  type SignalPreviewKrVenue,
  type SignalPreviewUsSession,
} from "@/lib/strategy-editor/signal-preview-sync";
import { BACKTEST_INTERVAL_OPTIONS } from "@/lib/api/backtest-intervals";
import { formatKstYmd } from "@/lib/markets/shared/desk-format";
import { PriceSignalChart, type SignalChartFocusRange } from "./PriceSignalChart";

export interface SignalPreviewQuickSymbol {
  code: string;
  name: string;
  market: PreviewMarket;
}

export const SIGNAL_PREVIEW_QUICK_SYMBOLS: readonly SignalPreviewQuickSymbol[] = [
  { code: "005930", name: "삼성전자", market: "kr" },
  { code: "000660", name: "SK하이닉스", market: "kr" },
  { code: "AAPL", name: "AAPL", market: "us" },
  { code: "NVDA", name: "NVDA", market: "us" },
];

const PERIOD_PRESETS = [
  { id: "3m", label: "3개월", months: 3 },
  { id: "6m", label: "6개월", months: 6 },
  { id: "1y", label: "1년", months: 12 },
] as const;

interface Props {
  yaml: string;
  disabled?: boolean;
  initial?: {
    market?: PreviewMarket;
    symbol?: string;
    timeframe?: string;
    startDate?: string;
    endDate?: string;
    venue?: string;
    session?: string;
  };
  symbols?: string[];
  /** true면 yaml·종목·기간이 바뀔 때 디바운스 후 자동으로 타점 미리보기를 다시 조회한다. */
  autoRun?: boolean;
  autoDebounceMs?: number;
  onAutoRunChange?: (value: boolean) => void;
  /** 편집기용 대표 종목 빠른 선택 칩. */
  showQuickPicks?: boolean;
  /** 편집기용 기간 프리셋(3개월/6개월/1년). */
  showPeriodPresets?: boolean;
  /** 백테스트 거래 행 클릭 시 차트 구간 포커스. */
  focusRange?: SignalChartFocusRange | null;
  /** 조건이 갖춰져 미리보기 요청을 보낼 수 있는지. false면 자동·수동 조회를 막고 안내만 보여준다. */
  previewable?: boolean;
  /** 미리보기 불가 시 보여줄 안내 문구. */
  emptyMessage?: string;
}

const DEFAULT_EMPTY_PREVIEW_MESSAGE = "매수·매도 조건을 추가하면 여기에서 바로 차트 타점을 미리볼 수 있습니다.";

function dateToYmd(date: Date): string {
  const raw = formatKstYmd(date);
  return `${raw.slice(0, 4)}-${raw.slice(4, 6)}-${raw.slice(6, 8)}`;
}

function shiftMonthsYmd(anchorYmd: string, months: number): string {
  const parsed = /^(\d{4})-(\d{2})-(\d{2})$/.test(anchorYmd)
    ? new Date(Date.UTC(Number(anchorYmd.slice(0, 4)), Number(anchorYmd.slice(5, 7)) - 1, Number(anchorYmd.slice(8, 10))))
    : new Date();
  const year = parsed.getUTCFullYear();
  const month = parsed.getUTCMonth();
  const day = parsed.getUTCDate();
  const target = new Date(Date.UTC(year, month, 1));
  target.setUTCMonth(target.getUTCMonth() + months);
  const lastDay = new Date(Date.UTC(target.getUTCFullYear(), target.getUTCMonth() + 1, 0)).getUTCDate();
  target.setUTCDate(Math.min(day, lastDay));
  return `${target.getUTCFullYear()}-${String(target.getUTCMonth() + 1).padStart(2, "0")}-${String(target.getUTCDate()).padStart(2, "0")}`;
}

/** 전략 편집기·백테스트 결과 공용 "차트 신호 미리보기" 패널. */
export function SignalPreviewPanel({
  yaml,
  disabled,
  initial,
  symbols,
  autoRun = false,
  autoDebounceMs = 800,
  onAutoRunChange,
  showQuickPicks = false,
  showPeriodPresets = false,
  focusRange,
  previewable = true,
  emptyMessage = DEFAULT_EMPTY_PREVIEW_MESSAGE,
}: Props) {
  const initialValues = resolveSignalPreviewInitial(initial, symbols);
  const initialContext = resolveSignalPreviewSessionContext(initialValues.market, initialValues.venue, initialValues.session);
  const initialKey = signalPreviewSyncSignature(initialValues);
  const latestInitialRef = useRef(initialValues);
  latestInitialRef.current = initialValues;
  const appliedInitialKeyRef = useRef(initialKey);
  const [market, setMarket] = useState<PreviewMarket>(initialValues.market);
  const [symbol, setSymbol] = useState(initialValues.symbol);
  const [timeframe, setTimeframe] = useState(initialValues.timeframe);
  const [start, setStart] = useState(initialValues.startDate);
  const [end, setEnd] = useState(initialValues.endDate);
  const [krVenue, setKrVenue] = useState<SignalPreviewKrVenue>(
    initialValues.market === "kr" ? (initialContext.venue as SignalPreviewKrVenue) : "krx",
  );
  const [usSession, setUsSession] = useState<SignalPreviewUsSession>(
    initialValues.market === "us" ? (initialContext.session as SignalPreviewUsSession) : "regular",
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [data, setData] = useState<SignalPreviewResponse | null>(null);
  const seq = useRef(0);

  useEffect(() => {
    if (appliedInitialKeyRef.current === initialKey) return;
    appliedInitialKeyRef.current = initialKey;
    const applied = applySignalPreviewInitial(
      {
        market,
        symbol,
        timeframe,
        startDate: start,
        endDate: end,
        venue: market === "kr" ? krVenue : "us",
        session: market === "kr" ? resolveSignalPreviewSessionContext("kr", krVenue).session : usSession,
      },
      latestInitialRef.current,
    );
    if (!applied.resetResult) return;
    setMarket(applied.state.market);
    setSymbol(applied.state.symbol);
    setTimeframe(applied.state.timeframe);
    setStart(applied.state.startDate);
    setEnd(applied.state.endDate);
    const context = resolveSignalPreviewSessionContext(applied.state.market, applied.state.venue, applied.state.session);
    if (applied.state.market === "kr") setKrVenue(context.venue as SignalPreviewKrVenue);
    else setUsSession(context.session as SignalPreviewUsSession);
    // 이전 결과·오류·진행 중 요청이 새 결과의 입력에 붙지 않게 무효화한다.
    seq.current += 1;
    setData(null);
    setError("");
    setBusy(false);
  }, [initialKey, market, symbol, timeframe, start, end, krVenue, usSession]);

  const ready = Boolean(symbol.trim() && start && end && yaml);
  const externalNotice = useMemo(
    () => (previewable && yaml ? getYamlExternalSeriesPreviewNotice(yaml, timeframe) : null),
    [previewable, yaml, timeframe],
  );
  const effectivePreviewable = previewable && !externalNotice;

  const run = useCallback(async () => {
    if (!previewable || !symbol.trim() || !start || !end || !yaml || Boolean(externalNotice)) return;
    const mine = ++seq.current;
    setBusy(true); setError("");
    try {
      const response = await previewStrategySignals(buildSignalPreviewRequest({
        strategy_yaml: yaml,
        market,
        symbol: symbol.trim(),
        timeframe,
        start_date: start,
        end_date: end,
        venue: krVenue,
        session: usSession,
      }));
      if (mine === seq.current) setData(response);
    } catch (e) {
      if (mine !== seq.current) return;
      setData(null);
      setError(e instanceof ApiError || e instanceof Error ? e.message : "미리보기를 만들지 못했습니다.");
    } finally { if (mine === seq.current) setBusy(false); }
  }, [previewable, externalNotice, yaml, market, symbol, timeframe, start, end, krVenue, usSession]);

  useEffect(() => {
    if (previewable && !externalNotice) return;
    // 미리보기 불가·외부 시리즈 차단으로 전환되면 이전 결과·오류를 지우고 진행 중 응답도 무시한다.
    seq.current += 1;
    setData(null);
    setError("");
    setBusy(false);
  }, [previewable, externalNotice]);

  useEffect(() => {
    const focusSymbol = focusRange?.symbol?.trim();
    if (focusSymbol && focusSymbol !== symbol) {
      setSymbol(focusSymbol);
    }
  }, [focusRange?.symbol, symbol]);

  // 800ms debounce auto refresh while valid YAML changes (toggleable by onAutoRunChange).
  useEffect(() => {
    if (!shouldAutoRunSignalPreview({ autoRun, disabled, ready, previewable })) return;
    if (!effectivePreviewable) return;
    const timer = window.setTimeout(() => { void run(); }, autoDebounceMs);
    return () => window.clearTimeout(timer);
  }, [autoRun, disabled, ready, previewable, effectivePreviewable, run, autoDebounceMs]);

  const signalCounts = useMemo(() => {
    const signals = data?.signals ?? [];
    const buys = signals.filter(signal => signal.action === "BUY" || signal.action === "SCALE_IN").length;
    const sells = signals.filter(signal => signal.action === "SELL" || signal.action === "SCALE_OUT").length;
    return { buys, sells, total: signals.length };
  }, [data]);

  function applyQuickSymbol(item: SignalPreviewQuickSymbol) {
    setMarket(item.market);
    setSymbol(item.code);
    if (!start || !end) {
      const today = dateToYmd(new Date());
      const anchor = end || today;
      setEnd(anchor);
      setStart(shiftMonthsYmd(anchor, -6));
    }
  }

  function applyPeriodMonths(months: number) {
    const anchor = end || dateToYmd(new Date());
    setEnd(anchor);
    setStart(shiftMonthsYmd(anchor, -months));
  }

  return <section className="se-stack ds-signal-preview" aria-label="차트 신호 미리보기">
    <div className="se-row se-signal-head">
      <h2 className="ds-prose-title">실제 차트에서 매수·매도 타점 즉시 확인</h2>
      {data && (
        <span className="ds-badge ds-badge--muted" data-testid="signal-preview-count">
          매수 {signalCounts.buys}회 · 매도 {signalCounts.sells}회
        </span>
      )}
      {onAutoRunChange && (
        <label className="se-signal-auto-toggle">
          <input
            type="checkbox"
            checked={autoRun}
            onChange={event => onAutoRunChange(event.target.checked)}
          />
          <span className="ds-caption">변경 시 자동 갱신 ({autoDebounceMs}ms)</span>
        </label>
      )}
    </div>
    {showQuickPicks && (
      <div className="se-signal-quick-row" role="group" aria-label="대표 종목 빠른 선택">
        <span className="ds-label">빠른 종목</span>
        {SIGNAL_PREVIEW_QUICK_SYMBOLS.map(item => {
          const isSelected = symbol.trim() === item.code && market === item.market;
          return (
            <button
              key={item.code}
              type="button"
              aria-pressed={isSelected}
              className={`ds-btn ds-btn--secondary ds-btn--sm${isSelected ? " is-active" : ""}`}
              data-testid={`signal-preview-quick-${item.code}`}
              onClick={() => applyQuickSymbol(item)}
            >
              {item.name === item.code ? item.code : `${item.name} ${item.code}`}
            </button>
          );
        })}
      </div>
    )}
    {showPeriodPresets && (
      <div className="se-signal-period-row" role="group" aria-label="기간 프리셋">
        <span className="ds-label">기간</span>
        {PERIOD_PRESETS.map(preset => (
          <button
            key={preset.id}
            type="button"
            className="ds-btn ds-btn--secondary ds-btn--sm"
            data-testid={`signal-preview-period-${preset.id}`}
            onClick={() => applyPeriodMonths(preset.months)}
          >
            {preset.label}
          </button>
        ))}
      </div>
    )}
    <div className="ds-row ds-signal-preview-fields">
      <label className="ds-field"><span className="ds-label">시장</span><select className="ds-select" value={market} onChange={e => setMarket(e.target.value as PreviewMarket)}><option value="kr">국장</option><option value="us">미장</option></select></label>
      {market === "kr" ? (
        <label className="ds-field"><span className="ds-label">거래소</span><select className="ds-select" aria-label="국내 거래소" value={krVenue} onChange={e => setKrVenue(e.target.value as SignalPreviewKrVenue)}>{SIGNAL_PREVIEW_KR_VENUES.map(option => <option key={option.value} value={option.value}>{option.label}</option>)}</select></label>
      ) : (
        <label className="ds-field"><span className="ds-label">거래 시간대</span><select className="ds-select" aria-label="미국 거래 시간대" value={usSession} onChange={e => setUsSession(e.target.value as SignalPreviewUsSession)}>{SIGNAL_PREVIEW_US_SESSIONS.map(option => <option key={option.value} value={option.value}>{option.label}</option>)}</select></label>
      )}
      <label className="ds-field"><span className="ds-label">종목</span><input className="ds-input" list="signal-preview-symbols" value={symbol} onChange={e => setSymbol(e.target.value)} /></label>
      {symbols && <datalist id="signal-preview-symbols">{symbols.map(s => <option key={s} value={s} />)}</datalist>}
      <label className="ds-field"><span className="ds-label">주기</span><select className="ds-select" value={timeframe} onChange={e => setTimeframe(e.target.value)}>{BACKTEST_INTERVAL_OPTIONS.map(option => <option key={option.value} value={option.value}>{option.label}</option>)}</select></label>
      <label className="ds-field"><span className="ds-label">시작일</span><input className="ds-input" type="date" value={start} onChange={e => setStart(e.target.value)} /></label>
      <label className="ds-field"><span className="ds-label">종료일</span><input className="ds-input" type="date" value={end} onChange={e => setEnd(e.target.value)} /></label>
      <button type="button" className="ds-btn ds-btn--secondary" disabled={disabled || busy || !ready || !previewable} aria-disabled={Boolean(externalNotice) || undefined} onClick={() => { if (!externalNotice) void run(); }}>{busy ? "계산 중…" : "미리보기 실행"}</button>
    </div>
    {!previewable && <p role="status" className="ds-caption ds-signal-preview-empty" data-testid="signal-preview-empty">{emptyMessage}</p>}
    {previewable && externalNotice && <p role="status" className="ds-caption ds-signal-preview-empty" data-testid="signal-preview-empty">{externalNotice}</p>}
    {effectivePreviewable && busy && !data && <p role="status" className="ds-caption ds-signal-preview-empty" data-testid="signal-preview-loading">{symbol} ({timeframe}) 봉 데이터를 불러와 매수·매도 타점을 계산하고 있어요…</p>}
    {effectivePreviewable && error && <p role="alert" className="se-error">{error}</p>}
    {effectivePreviewable && data && <PriceSignalChart data={data} focusRange={focusRange} />}
  </section>;
}
