"use client";

/**
 * Backtest workbench result navigation.
 *
 * W5 keeps the existing result/trade anchors, but owns their interaction here:
 * hash navigation moves immediately, focuses without another scroll, and briefly
 * highlights the destination. F-2 makes the backtester main element the explicit
 * scroll owner; a smooth anchor animation was rejected because it could keep
 * competing with the user's immediate upward wheel gesture after navigation.
 * The trade anchor is always materialized (including zero-result states), and
 * the empty result offers a direct settings CTA. A conditional trade anchor was
 * rejected because the persistent sidebar otherwise pointed at dead DOM.
 * LIVE2-FIX-B-UI-F2 shares run feedback beside the desktop button and mobile
 * card. Completion never takes the user's scroll/focus; details use the existing
 * immediate anchor action only when requested.
 */

import { consumeHandoff, sourceHash } from "@/lib/strategy-editor/handoff";
import { parseYamlToBuilderState } from "@/lib/strategy-editor/document";
import { normalizeStrategyTimeframe } from "@/generated/frontend-shared/strategy/strategy-timeframes";
import { formatKstIsoDate } from "@/generated/frontend-shared/utils/desk-format";
import { formatSessionLabel } from "@/generated/frontend-shared/utils/market-sessions";
import { useDsTheme } from "@/generated/frontend-shared/hooks/use-ds-theme";
import { StrategyCheckDetails, strategyCheckErrorSummary } from "@/components/backtest/StrategyCheckDetails";
import { StrategyEditor } from "@/components/strategy-editor/StrategyEditor";
import { useWorkbenchSync, workbenchStore, type WorkbenchTab } from "@/lib/strategy-editor/workbench-store";
import type { ActiveStrategyContext, StrategyFlowEditorProps } from "@/generated/frontend-shared/strategy-editor/types";
import { RuntimeParamInputs, runtimeParamLabel } from "@/components/strategy-editor/RuntimeParamInputs";
import { getStrategyYaml } from "@/lib/api/strategies";
import { checkBacktest } from "@/lib/api/backtest";
import {
  DEFAULT_FILL_MODEL,
  FILL_MODEL_OPTIONS,
  FILL_MODEL_RUST_ROUTING_NOTICE,
  fillModelForRequest,
  fillModelResultLabel,
  restoreFillModel,
  routesToRust,
} from "@/lib/api/backtest-fill-model";
import { DEFAULT_INITIAL_CAPITAL, canSubmitBacktest, isValidInitialCapital, safeReturnPct } from "@/lib/api/bt99-guards";
import type { BacktestFillModel, BacktestRequest, PortfolioAllocation } from "@/types/backtest";
import {
  PORTFOLIO_ALLOCATION_OPTIONS,
  effectivePortfolioAllocation,
  portfolioAllocationResultLabel,
  portfolioRiskSummaryRows,
  restoredPortfolioAllocation,
} from "@/lib/api/backtest-portfolio";
import type { StrategyCheckResult } from "@/types/file";
import { benchmarkSeriesForResult, resultMarketDisplay } from "@/lib/api/backtest-benchmark";
import { US_CHRONOLOGICAL_MINUTE_LABEL, BACKTEST_INTERVAL_OPTIONS as INTERVAL_OPTIONS, backtestIntervalSupport } from "@/lib/api/backtest-intervals";
import { candlePeriodLabel } from "@/lib/api/ingestion-observability";
import { buildGapPreviewParams, resolveBacktestSession, resolveBacktestVenue } from "@/lib/api/backtest-run-check";
import Link from "next/link";
import { providerGapMessages } from "@/types/backtest";
import { formatAvgHolding, formatMarketMoney, formatTradeHolding, resultMarket } from "@/lib/api/backtest-report";
import { resultEngine, totalFeesRecorded, trackingErrorPercent, volatilityPercent } from "@/lib/api/backtest-display";
import { buildBacktestVerdictSummary, humanizePrerollDiagnostic, parsePrerollRequiredBars, parsePrerollSpan } from "@/lib/api/backtest-verdict";
import { summarizeStrategyIntent } from "@/lib/strategy-editor/intent-summary";
import { RunPopover } from "@/components/backtest/RunPopover";
import { ScreenerDrawer } from "./ScreenerDrawer";
import { useSymbolNames } from "@/lib/use-symbol-names";
import { apiGet } from "@/lib/api/client";
import { OptimizationControls } from "@/components/backtest/OptimizationControls";
import { WalkForwardTable } from "@/components/backtest/WalkForwardTable";
import { buildParameterGrid, buildWalkForward, countCandidates, MAX_GRID_CANDIDATES, yamlParamNames, type WalkForwardDraft } from "@/lib/api/backtest-optimization";
import type { OptimizationObjective } from "@/types/backtest";
import { fetchConfirmedEndDateChunked, paginateTrades, resolveGridParamLabel, TRADES_PAGE_SIZE } from "@/lib/api/backtest-workbench-helpers";
import { useState, useEffect, useCallback, useMemo, useRef } from "react";
import {
  Loader2,
  Play,
  TrendingUp,
  Target,
  Shield,
  AlertTriangle,
  BarChart3,
  Zap,
  Repeat,
  Activity,
  DollarSign,
  Download,
  ChevronDown,
  Wallet,
} from "@/generated/frontend-shared/ui/icons";
import { cn, formatCurrency as compactCurrency, formatPercent as rawPercent } from "@/lib/utils";
import {
  getBacktestJobResult,
  getBacktestJobStatus,
  compareBacktests,
  downloadBacktestFactsheet,
  listStrategies,
  listBacktestJobs,
  runBacktest,
  runCustomBacktest,
  waitForBacktestJobResult,
  cancelBacktestJob,
} from "@/lib/api";
import { ApiError } from "@/lib/api/client";
import { userMessage } from "@/lib/api/user-message";
import { strategyText } from "@/lib/display";
import { FileDropZone } from "@/components/file";
import { RecentBacktests } from "@/components/backtest/RecentBacktests";
import { StockInput } from "@/components/symbols";
import { CHART_COLORS, DynamicUniverseSettings, EquityChart, MonthlyReturnsHeatmap, OpenPositionsTable, RebalanceHistoryTable } from "@/components/backtest";
import { DEFAULT_DYNAMIC_UNIVERSE_DRAFT, dynamicUniverseDraftFrom, type DynamicUniverseDraft } from "@/lib/api/backtest-dynamic-universe";
import {
  compareBacktestChartKeys,
  formatTradeTimestamp,
  isDailyBacktestInterval,
  normalizeTradeMarkerDate,
  shiftMonthsYmd,
} from "@/lib/backtest-time";
import { SignalPreviewPanel } from "@/components/charts/SignalPreviewPanel";
import { buildBacktestCheckRequest, buildBacktestSettingsKey } from "./check-request";
import type {
  ChartDataPoint,
  SymbolCurveSeries,
  TradeMarker,
} from "@/components/backtest";
import type {
  Strategy,
  BacktestResult,
  BacktestJobStatus,
  BacktestComparison,
  ParamDefinition,
  UsOrderWindow,
} from "@/types";

const fixed = (value: number | null | undefined, digits: number) => Number.isFinite(value) ? value!.toFixed(digits) : "미제공";
const formatPercent = (value: number, sign = true) => Number.isFinite(value) ? rawPercent(value, sign) : "미제공";
const dateInput = (date: Date) => formatKstIsoDate(date);
const sessionLabel = (session: string) => formatSessionLabel(session, { variant: "formal", fallback: "거래 시간대 미확인" });

// The engine marks daily-or-longer bars "UTC-date-label": boundaries are the candle date itself, with no clock time.
const boundaryTimezoneLabel = (zone: string) => ({ "America/New_York": "미국 동부시간", "Asia/Seoul": "한국시간", "UTC-date-label": "캔들 날짜 기준" }[zone] ?? "시간대 미확인");

const ACTIVE_BACKTEST_JOB_STORAGE_KEY = "backtest:active-job:v1";
const ACTIVE_BACKTEST_JOB_TTL_MS = 12 * 60 * 60 * 1000;

type ActiveBacktestJobSnapshot = {
  jobId: string;
  savedAt: number;
};

function readActiveBacktestJob(): ActiveBacktestJobSnapshot | null {
  if (typeof window === "undefined") return null;
  try {
    const raw = window.sessionStorage.getItem(ACTIVE_BACKTEST_JOB_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as ActiveBacktestJobSnapshot;
    if (!parsed?.jobId || typeof parsed.savedAt !== "number") {
      window.sessionStorage.removeItem(ACTIVE_BACKTEST_JOB_STORAGE_KEY);
      return null;
    }
    if (Date.now() - parsed.savedAt > ACTIVE_BACKTEST_JOB_TTL_MS) {
      window.sessionStorage.removeItem(ACTIVE_BACKTEST_JOB_STORAGE_KEY);
      return null;
    }
    return parsed;
  } catch {
    return null;
  }
}

function writeActiveBacktestJob(jobId: string) {
  if (typeof window === "undefined") return;
  const url = new URL(window.location.href);
  url.searchParams.set("run", jobId);
  window.history.replaceState(null, "", url);
  try {
    window.sessionStorage.setItem(
      ACTIVE_BACKTEST_JOB_STORAGE_KEY,
      JSON.stringify({
        jobId,
        savedAt: Date.now(),
      } satisfies ActiveBacktestJobSnapshot),
    );
  } catch {
    // Ignore storage failures and fall back to in-memory state.
  }
}

function clearActiveBacktestJob() {
  if (typeof window === "undefined") return;
  const url = new URL(window.location.href);
  url.searchParams.delete("run");
  window.history.replaceState(null, "", url);
  try {
    window.sessionStorage.removeItem(ACTIVE_BACKTEST_JOB_STORAGE_KEY);
  } catch {
    // Ignore storage failures.
  }
}

function getJobStatusMessage(status: BacktestJobStatus): string {
  const lastLog = status.logs?.[status.logs.length - 1];
  if (lastLog && /[가-힣]/.test(lastLog)) return lastLog;
  if (status.state === "queued" || status.state === "pending") return "백테스트 작업을 대기열에 넣는 중...";
  if (status.state === "running") return "백테스트를 실행하는 중...";
  if (status.state === "completed") return "백테스트가 완료되었습니다.";
  if (status.state === "failed") return "백테스트가 실패했습니다.";
  if (status.state === "cancelled") return "백테스트가 취소되었습니다.";
  return "백테스트를 준비하는 중...";
}

function buildSymbolCurveDataKey(symbol: string): string {
  return `symbol_curve_${symbol.replace(/[^A-Za-z0-9]+/g, "_")}`;
}

function buildBacktestChartData(
  result: BacktestResult,
  initialCapital: number,
): ChartDataPoint[] {
  const market = result.assumptions?.market;
  const equityCurve = result.equity_curve || {};
  const benchmarkEntries = benchmarkSeriesForResult(result)?.curve ?? {};
  const symbolCurves = result.symbol_curves || {};
  if (Object.keys(equityCurve).length === 0) return [];

  const dateKeys = new Set<string>(Object.keys(equityCurve));
  Object.keys(benchmarkEntries).forEach((date) => dateKeys.add(date));
  Object.values(symbolCurves).forEach((curve) => {
    Object.keys(curve).forEach((date) => dateKeys.add(date));
  });

  let peak = -Infinity;
  let lastEquity = initialCapital;
  const lastSymbolValues: Record<string, number | null> = {};

  return Array.from(dateKeys)
    .sort((a, b) => compareBacktestChartKeys(a, b, market))
    .map((date) => {
      const equityValue = equityCurve[date];
      if (typeof equityValue === "number") {
        lastEquity = equityValue;
      }

      peak = Math.max(peak, lastEquity);
      const benchmarkPct = benchmarkEntries[date] ?? null;
      const benchmarkValue =
        benchmarkPct != null ? initialCapital * (1 + benchmarkPct / 100) : null;

      const point: ChartDataPoint = {
        date,
        value: lastEquity,
        returnPct: safeReturnPct(lastEquity, initialCapital),
        benchmarkPct,
        benchmark: benchmarkValue,
        drawdown: peak > 0 ? ((lastEquity - peak) / peak) * 100 : 0,
      };

      Object.entries(symbolCurves).forEach(([symbol, curve]) => {
        const curveValue = curve[date];
        if (typeof curveValue === "number") {
          lastSymbolValues[symbol] = curveValue;
        }
        point[buildSymbolCurveDataKey(symbol)] =
          lastSymbolValues[symbol] ?? null;
      });

      return point;
    });
}

// 통계 카드 컴포넌트
function StatCard({
  label,
  value,
  subValue,
  caption,
  title,
  icon: Icon,
  positive,
  iconColor,
}: {
  label: string;
  value: string;
  subValue?: string;
  caption?: string;
  title?: string;
  icon: React.ElementType;
  positive?: boolean | null;
  iconColor?: string;
}) {
  return (
    <div className="ds-card ds-backtest-stat-card" title={title}>
      <div className="ds-row">
        <Icon className={cn("ds-icon ds-icon--sm", iconColor)} />
        <span className="ds-stat-label">{label}</span>
      </div>
      <div
        className={cn(
          "ds-stat-value ds-num",
          positive === true && "ds-up",
          positive === false && "ds-down",
        )}
      >
        {value}
      </div>
      {subValue && <div className="ds-caption ds-num">{subValue}</div>}
      {caption && <div className="ds-caption ds-backtest-kpi-caption">{caption}</div>}
    </div>
  );
}

// 파라미터 슬라이더 컴포넌트
function ParamSlider({
  name,
  definition,
  value,
  onChange,
}: {
  name: string;
  definition: ParamDefinition;
  value: number;
  onChange: (value: number) => void;
}) {
  const step = definition.step ?? (definition.type === "int" ? 1 : 0.1);
  const label =
    definition.label ||
    name.replace(/_/g, " ").replace(/\b\w/g, (c) => c.toUpperCase());

  return (
    <div className="ds-field">
      <div className="ds-row ds-backtest-between">
        <span className="ds-label">{label}</span>
        <span className="ds-data-lg ds-num">{value}</span>
      </div>
      <input
        type="range"
        aria-label={label}
        min={definition.min}
        max={definition.max}
        step={step}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        className="ds-backtest-range"
      />
      <div className="ds-backtest-range-labels ds-data-sm">
        <span>{definition.min}</span>
        <span>{definition.max}</span>
      </div>
    </div>
  );
}

// 메트릭 그룹 컴포넌트
function MetricsGroup({
  title,
  icon: Icon,
  metrics,
  badge,
}: {
  title: string;
  icon: React.ElementType;
  metrics: {
    label: string;
    value: string;
    highlight?: boolean;
    positive?: boolean | null;
    title?: string;
  }[];
  badge?: string;
}) {
  return (
    <div className="ds-card ds-stack ds-backtest-metrics-card">
      <h3 className="ds-row ds-prose-title">
        <Icon className="ds-icon ds-icon--sm ds-primary-icon" />
        {title}
        {badge && (
          <span className="ds-badge ds-badge--muted ds-backtest-push">
            {badge}
          </span>
        )}
      </h3>
      <div className="ds-backtest-metric-list">
        {metrics.map((m, i) => (
          <div key={i} className="ds-backtest-metric-row">
            <span className="ds-data-lg" title={m.title}>{m.label}</span>
            <span
              className={cn(
                "ds-data-lg ds-num",
                m.highlight && "ds-primary-value",
                m.positive === true && "ds-up",
                m.positive === false && "ds-down",
              )}
              title={m.title}
            >
              {m.value}
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}

function MetricComparison({ label, value }: { label: string; value: string }) {
  return (
    <div className="ds-stat">
      <span className="ds-stat-label">{label}</span>
      <strong className="ds-data-md ds-num">{value}</strong>
    </div>
  );
}

/** 비용 입력(%) → 요청 값. 빈칸은 생략(서버 기본표), 숫자는 소수로. */
function costRateInput(label: string, text: string): number | undefined {
  if (text.trim() === "") return undefined;
  const value = Number(text);
  if (!Number.isFinite(value) || value < 0 || value >= 100) {
    throw new Error(`${label}는 0 이상 100 미만 숫자(%)로 입력하세요`);
  }
  return value / 100;
}

function formatRatePct(rate: number): string {
  return `${Number((rate * 100).toFixed(5))}%`;
}

/** 비용 기본표(backtest_cost_defaults.json brokers[].id)의 증권사. */
const BROKER_OPTIONS = [
  { id: "kiwoom", label: "키움증권" },
  { id: "toss", label: "토스증권" },
  { id: "ls", label: "LS증권" },
  { id: "kis_bankis", label: "한국투자증권 뱅키스" },
  { id: "kis_branch", label: "한국투자증권 영업점 관리 계좌" },
] as const;
const DEFAULT_BACKTEST_BROKER = "kis_bankis";

/** 결과에 적용된 비용: 증권사 · 수수료 · 매도세(또는 SEC·TAF) · 슬리피지 · 요율 기준일. */
function formatAppliedCosts(assumptions: NonNullable<BacktestResult["assumptions"]>): string {
  const parts: string[] = [];
  const broker = BROKER_OPTIONS.find((option) => option.id === assumptions.broker);
  if (broker) parts.push(broker.label);
  const commissions = [...new Set(Object.values(assumptions.commission_rates ?? {}))];
  if (commissions.length > 0) {
    parts.push(`수수료 ${commissions.map(formatRatePct).join("/")}`);
  } else if (assumptions.commission_rate != null) {
    parts.push(`수수료 ${formatRatePct(assumptions.commission_rate)}`);
  }
  if (assumptions.us_sell_fees) {
    const unknown = Object.entries(assumptions.us_sell_fees.status ?? {})
      .filter(([, status]) => status === "unknown")
      .map(([symbol]) => symbol);
    parts.push(
      unknown.length > 0
        ? `매도 SEC·TAF 체결일 요율(예상 비용: ${unknown.join(", ")})`
        : "매도 SEC·TAF 체결일 요율",
    );
  } else if (assumptions.tax_rate != null) {
    parts.push(`매도세 ${formatRatePct(assumptions.tax_rate)}`);
  } else if (assumptions.sell_tax_schedule) {
    parts.push("매도세 체결일 법정 세율");
  }
  parts.push(`슬리피지 ${formatRatePct(assumptions.slippage)}`);
  const basis = assumptions.fee_schedule?.match(/^official_basic_(\d{4}-\d{2}-\d{2})$/);
  if (basis) parts.push(`요율 기준 ${basis[1]}`);
  return parts.join(" · ");
}

export default function BacktestPage() {
  const [theme] = useDsTheme();
  // 데이터 (templates + strategies 합쳐서 중복 제거)
  const [allStrategies, setAllStrategies] = useState<Strategy[]>([]);
  const strategiesRef = useRef<Strategy[]>([]);
  strategiesRef.current = allStrategies;
  const [isLoading, setIsLoading] = useState(true);
  const [backendDown, setBackendDown] = useState(false);

  // 설정
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [importedYaml, setImportedYaml] = useState<string | null>(null);
  const [selectedStocks, setSelectedStocks] = useState<string[]>([]);
  const [startDate, setStartDate] = useState("");
  useEffect(() => {
    setStartDate((previous) => previous || shiftMonthsYmd(dateInput(new Date()), -6));
  }, []);
  const [endDate, setEndDate] = useState("");
  const endDateEdited = useRef(false);
  const restoredEndDatePending = useRef(false);
  const [endDateHint, setEndDateHint] = useState("종목 선택 후 마지막 확정 봉 날짜를 확인합니다.");
  const [interval, setSelectedInterval] = useState("1d");
  const [market, setMarket] = useState<"kr" | "us">("kr");
  // 비교 지수. "auto" 는 요청에 싣지 않아 서버가 시장·종목으로 고른다.
  const [benchmarkTarget, setBenchmarkTarget] = useState("auto");
  const benchmarkOption = benchmarkTarget === "auto" ? {} : { benchmark_target: benchmarkTarget };
  const [usOrderWindow, setUsOrderWindow] = useState<UsOrderWindow | "">("regular");
  const usMinuteInput = market === "us" && !isDailyBacktestInterval(interval);
  const usSession = usOrderWindow || (usMinuteInput ? undefined : "regular");
  // 거래소: 과거 봉을 어느 시장 기준으로 받을지 (KRX 정규장 / NXT / 통합).
  const [venue, setVenue] = useState("krx");
  const intervalSupport = backtestIntervalSupport(
    market,
    resolveBacktestSession(market, venue, usSession) ?? "",
  );
  useEffect(() => {
    if (!intervalSupport.options.some(option => option.value === interval)) {
      setSelectedInterval(intervalSupport.options.find(option => option.value === "15m")?.value ?? intervalSupport.options[0]?.value ?? "");
    }
  }, [intervalSupport, interval]);
  const intervalSupportOptionsRef = useRef(intervalSupport.options);
  intervalSupportOptionsRef.current = intervalSupport.options;
  const applyStrategyTimeframe = useCallback((yaml: string) => {
    try {
      const timeframe = parseYamlToBuilderState(yaml).state.signalTimeframe;
      if (!timeframe) return;
      const normalized = normalizeStrategyTimeframe(timeframe);
      if (intervalSupportOptionsRef.current.some((option) => option.value === normalized)) {
        setSelectedInterval(normalized);
      }
    } catch {
      // Unparseable YAML keeps the current interval selection unchanged.
    }
  }, []);
  const [initialCapital, setInitialCapital] = useState(100_000_000);

  // 거래 비용. 증권사는 필수 — 빈 수수료 칸은 그 증권사의 공식 기본 요율, 매도세는
  // 체결일 법정 세율(서버 비용 기본표). 숫자(0 포함)는 직접 입력. 슬리피지는 입력할 때만.
  const [broker, setBroker] = useState<string>(DEFAULT_BACKTEST_BROKER);
  const [commissionRate, setCommissionRate] = useState("");
  const [taxRate, setTaxRate] = useState("");
  const [slippage, setSlippage] = useState("");
  // 마지막으로 고른 증권사를 기억해 매번 빈값 경고에 막히지 않게 한다(비민감 UI 설정).
  useEffect(() => {
    try {
      const saved = window.localStorage.getItem("mtd:last-broker");
      if (saved && BROKER_OPTIONS.some((option) => option.id === saved)) {
        setBroker(saved);
      }
    } catch {
      // 저장소 접근이 막힌 환경은 증권사 선택을 직접 받는다.
    }
  }, []);
  useEffect(() => {
    if (!broker) return;
    try {
      window.localStorage.setItem("mtd:last-broker", broker);
    } catch {
      // Ignore storage failures.
    }
  }, [broker]);
  const [oosFractionPct, setOosFractionPct] = useState(30);
  const [bootstrapSamples, setBootstrapSamples] = useState(1000);
  const [validationSeed, setValidationSeed] = useState(42);
  const [volumeParticipationPct, setVolumeParticipationPct] = useState(10);
  const [membershipMode, setMembershipMode] = useState<"off" | "warn" | "strict">("warn");
  const [parameterGridText, setParameterGridText] = useState("");
  const [optimizationObjective, setOptimizationObjective] = useState<OptimizationObjective>("sharpe");
  const [walkForwardDraft, setWalkForwardDraft] = useState<WalkForwardDraft>({ mode: "off", folds: 3, oosRatioPct: 20 });
  // null = 사용자가 아직 고르지 않음 → 종목 수에 따른 기본값(다중 종목은 공유 현금). 명시 선택·저장 복원값은 그대로 둔다.
  const [portfolioAllocationChoice, setPortfolioAllocation] = useState<PortfolioAllocation | null>(null);
  const portfolioAllocation = effectivePortfolioAllocation(portfolioAllocationChoice, selectedStocks.length);
  const [dynamicUniverseDraft, setDynamicUniverseDraft] = useState<DynamicUniverseDraft>(DEFAULT_DYNAMIC_UNIVERSE_DRAFT);
  const [rebalanceEveryBars, setRebalanceEveryBars] = useState(20);
  const [fillModel, setFillModel] = useState<BacktestFillModel>(DEFAULT_FILL_MODEL);

  // 파라미터 오버라이드 (전략 파라미터 조정용)
  const [paramOverrides, setParamOverrides] = useState<Record<string, number | string | boolean>>(
    {},
  );
  const [runPopover, setRunPopover] = useState<"strategy" | "stock" | "period" | "settings" | "history" | null>(null);
  const [executionDetailsOpen, setExecutionDetailsOpen] = useState(false);
  const pendingRerunRef = useRef(false);

  const [restoredWithoutInputs, setRestoredWithoutInputs] = useState(false);
  // 선택된 전략 객체
  const selectedStrategy = useMemo(() => {
    if (!selectedId) return null;
    return allStrategies.find((s) => s.id === selectedId) || null;
  }, [selectedId, allStrategies]);

  const [savedYaml, setSavedYaml] = useState<string | null>(null);
  const editorProvidedIdYamlRef = useRef<{ id: string; yaml: string } | null>(null);
  const selectedIdRef = useRef<string | null>(selectedId);
  selectedIdRef.current = selectedId;
  const restoringJobSyncRef = useRef<{
    runId: string;
    targetStrategyId: string | null;
    isInline: boolean;
    pageYamlDone: boolean;
    editorSyncDone: boolean;
  } | null>(null);
  const [handoffName, setHandoffName] = useState("");
  const handoffRequested = useRef(false);
  const [support, setSupport] = useState<StrategyCheckResult | null>(null);
  const activeYaml = importedYaml ?? savedYaml;
  const executionParams = useMemo(() => { try { return activeYaml ? parseYamlToBuilderState(activeYaml).state.algorithm.runtimeParams : []; } catch { return []; } }, [activeYaml]);
  const activeStrategySummary = useMemo(() => {
    if (!activeYaml) return "";
    try {
      const summary = summarizeStrategyIntent(parseYamlToBuilderState(activeYaml).state, null);
      return summary.clauses.map((clause) => `${clause.title}: ${clause.text}`).join(" · ");
    } catch {
      return "";
    }
  }, [activeYaml]);
  useEffect(() => {
    let active = true;
    if (!selectedId) {
      setSavedYaml(null);
      return () => { active = false; };
    }
    const provided = editorProvidedIdYamlRef.current;
    if (provided && provided.id === selectedId) {
      setSavedYaml(provided.yaml);
      if (restoringJobSyncRef.current?.targetStrategyId === selectedId) {
        restoringJobSyncRef.current.pageYamlDone = true;
      }
      return () => { active = false; };
    }
    setSavedYaml(null);
    void getStrategyYaml(selectedId)
      .then((r) => {
        if (active) {
          setSavedYaml(r.data.yaml);
          if (restoringJobSyncRef.current?.targetStrategyId === selectedId) {
            restoringJobSyncRef.current.pageYamlDone = true;
          } else {
            applyStrategyTimeframe(r.data.yaml);
          }
        }
      })
      .catch(() => {
        if (active) {
          if (restoringJobSyncRef.current?.targetStrategyId === selectedId) {
            restoringJobSyncRef.current.pageYamlDone = true;
          }
          setError("전략 내용을 불러오지 못했습니다. 다시 선택해 주세요.");
        }
      });
    return () => { active = false; };
  }, [selectedId, applyStrategyTimeframe]);
  useEffect(() => {
    const url = new URL(window.location.href);
    const queryMarket = url.searchParams.get("market");
    const querySymbol = url.searchParams.get("symbol")?.trim();
    const queryRun = url.searchParams.get("run")?.trim();
    if ((queryMarket === "kr" || queryMarket === "us" || querySymbol) && !queryRun) {
      handoffRequested.current = true;
    }
    if (queryMarket === "kr" || queryMarket === "us") {
      setMarket(queryMarket);
      setInitialCapital(DEFAULT_INITIAL_CAPITAL[queryMarket]);
      setBenchmarkTarget("auto");
      endDateEdited.current = false;
    }
    if (querySymbol) {
      const symbols = [...new Set(querySymbol.split(",").map((value) => value.trim()).filter(Boolean))];
      if (symbols.length > 0) setSelectedStocks(symbols);
    }
  }, []);
  useEffect(() => {
    const url = new URL(window.location.href);
    if (!url.searchParams.has("strategy_handoff")) return;
    handoffRequested.current = true;
    clearActiveBacktestJob();
    setResultCollapsed(true);
    url.searchParams.delete("strategy_handoff"); url.searchParams.delete("run"); window.history.replaceState(null, "", url);
    void consumeHandoff(sessionStorage).then(value => { setImportedYaml(value.yaml); setSelectedId(null); setHandoffName(`${value.name}${value.unsaved ? " · 저장하지 않은 전략" : ""}`); setParamOverrides({}); applyStrategyTimeframe(value.yaml); }).catch(e => setError(e.message));
  }, [applyStrategyTimeframe]);
  const checkRequest: BacktestRequest = buildBacktestCheckRequest({
    importedYaml,
    selectedId,
    savedYaml,
    selectedStocks,
    startDate,
    endDate,
    interval,
    market,
    benchmarkOption,
    venue,
    usSession,
    initialCapital,
    paramOverrides,
    portfolioAllocation,
    rebalanceEveryBars,
    dynamicUniverseDraft,
    fillModel,
    parameterGridText,
    walkForwardDraft,
    optimizationObjective,
  });
  const checkKey = JSON.stringify(checkRequest);
  const settingsKey = buildBacktestSettingsKey({
    checkKey,
    parameterGridText,
    broker,
    commissionRate,
    taxRate,
    slippage,
    fillModel,
    oosFractionPct,
    bootstrapSamples,
    validationSeed,
    volumeParticipationPct,
    membershipMode,
    optimizationObjective,
    walkForwardDraft,
    portfolioAllocation,
    rebalanceEveryBars,
    dynamicUniverseDraft,
  });
  const latestCheckKey = useRef(settingsKey); latestCheckKey.current = settingsKey;
  const checkSequence = useRef(0);
  useEffect(() => {
    const sequence = ++checkSequence.current;
    setSupport(null);
    if (!activeYaml || !selectedStocks.length || !startDate || !endDate) return;
    const controller = new AbortController();
    const isCurrent = () => !controller.signal.aborted &&
      checkSequence.current === sequence && latestCheckKey.current === settingsKey;
    const timer = setTimeout(async () => {
      try {
        const result = await checkBacktest(JSON.parse(checkKey), controller.signal);
        const [source, context] = await Promise.all([sourceHash(activeYaml), sourceHash(checkKey)]);
        if (!isCurrent()) return;
        if (result.source_hash !== source || result.context_hash !== context) {
          throw new Error("사전 점검 응답이 요청한 전략 및 설정과 일치하지 않습니다.");
        }
        setSupport(result);
      } catch (err) {
        if (!isCurrent()) return;
        const reason = err instanceof ApiError
          ? userMessage(err, `사전 점검 요청이 HTTP ${err.statusCode} 응답으로 실패했습니다.`)
          : err instanceof Error ? err.message : typeof err === "string" ? err : "";
        const message = reason.trim() || "사전 점검 오류의 상세 사유가 제공되지 않았습니다.";
        setSupport({
          source_hash: "", context_hash: "", document: null,
          execution: {
            target: "rust", status: "unavailable",
            first_error: { code: err instanceof ApiError ? `HTTP_${err.statusCode}` : "CHECK_FAILED", path: "", message },
          },
        });
      }
    }, 300);
    return () => { controller.abort(); clearTimeout(timer); };
  }, [checkKey, settingsKey, activeYaml, selectedStocks.length, startDate, endDate]);

  // The API keeps its grid object; the form edits labelled candidate lists.
  const parameterGridDraft: Record<string, string | Array<number | string | boolean>> = (() => {
    if (!parameterGridText) return {};
    try {
      const parsed: unknown = JSON.parse(parameterGridText);
      return parsed && typeof parsed === "object" && !Array.isArray(parsed)
        ? (parsed as Record<string, string | Array<number | string | boolean>>)
        : {};
    } catch {
      return {};
    }
  })();

  // Explicit selection clears overrides; result restoration sets its own values.
  // Keeping this in the user event avoids a late effect replacing restored inputs.
  // 파라미터 변경 핸들러
  const handleParamChange = useCallback((name: string, value: number | string | boolean) => {
    setParamOverrides((prev) => ({ ...prev, [name]: value }));
  }, []);

  useEffect(() => {
    // Result restoration also changes these dependencies. Keep its stored date
    // on that pass, including older results with no recorded symbols.
    if (restoredEndDatePending.current) {
      restoredEndDatePending.current = false;
      return;
    }
    if (!selectedStocks.length) {
      endDateEdited.current = false;
      setEndDate("");
      setEndDateHint("종목 선택 후 마지막 확정 봉 날짜를 확인합니다.");
      return;
    }
    if (endDateEdited.current) return;
    const controller = new AbortController();
    if (!isDailyBacktestInterval(interval)) {
      setEndDate((previous) => previous || formatKstIsoDate());
      setEndDateHint("선택한 시장·주기의 종료일을 직접 선택하세요.");
      return;
    }
    setEndDate("");
    setEndDateHint("마지막 확정 봉 날짜를 확인하고 있습니다.");
    void fetchConfirmedEndDateChunked(selectedStocks, chunk =>
      apiGet<{ data: { end_date: string | null } }>(
        `/api/backtest/confirmed-end-date?${new URLSearchParams({ symbols: chunk.join(","), interval, market, venue: market === "us" ? "us" : venue })}`,
        { signal: controller.signal },
      ),
    )
      .then(confirmedEndDate => {
        if (controller.signal.aborted || endDateEdited.current) return;
        setEndDate(confirmedEndDate ?? "");
        setEndDateHint(confirmedEndDate ? "선택 종목 모두에 확정 근거가 있는 마지막 봉 날짜입니다. 기간을 늘리면 확정 대기로 실패할 수 있습니다." : "확정 봉을 확인할 수 없습니다. 수집 현황을 확인하고 종료일을 직접 선택하세요.");
      }).catch(() => {
        if (!controller.signal.aborted) setEndDateHint("확정 날짜 조회 실패. 수집 현황을 확인하고 종료일을 직접 선택하세요.");
      });
    return () => controller.abort();
  }, [selectedStocks, market, venue, interval]);

  // 결과
  const [gapPreview, setGapPreview] = useState("증권사 데이터 오류 영향: 종목과 기간을 선택하세요.");
  useEffect(() => {
    const controller = new AbortController();
    if (!selectedStocks.length || !startDate || !endDate || startDate > endDate) {
      setGapPreview("증권사 데이터 오류 영향: 종목과 기간을 선택하세요.");
      return () => controller.abort();
    }
    setGapPreview("증권사 데이터 오류 영향을 확인하고 있습니다.");
    const period = ({ "1d": "D", "1w": "W", "1mo": "M", "1y": "Y" } as Record<string, string>)[interval];
    const periods = period && period !== "D" ? ["D", period] : [period ?? (market === "us" ? interval : "1m")];
    const timer = setTimeout(async () => {
      try {
        const totals = await Promise.all(periods.map(async (physical) => {
          const rows = await Promise.all(selectedStocks.map(symbol => {
            const query = buildGapPreviewParams({ market, venue, usSession, symbol, period: physical, dateFrom: startDate, dateTo: endDate });
            return apiGet<{ schema_version: number; unhandled_gap_count: number; approved_excluded_gap_count: number }>(
              `/api/candles/provider-bad-rows/summary?${query}`, { signal: controller.signal });
          }));
          if (rows.some(r => r.schema_version !== 2 || !Number.isInteger(r.unhandled_gap_count) || !Number.isInteger(r.approved_excluded_gap_count))) throw new Error("unavailable");
          return `${candlePeriodLabel(physical)}: 미처리 ${rows.reduce((n, r) => n + r.unhandled_gap_count, 0)}개 · 제외 확정 ${rows.reduce((n, r) => n + r.approved_excluded_gap_count, 0)}개`;
        }));
        if (!controller.signal.aborted) setGapPreview(`입력 후보 증권사 데이터 오류 빈칸 — ${totals.join(" / ")}. 실제 입력 영향은 실행 결과에 고정합니다.`);
      } catch {
        if (!controller.signal.aborted) setGapPreview("증권사 데이터 오류 영향 조회 실패. 실행 시 상태를 다시 확인합니다.");
      }
    }, 250);
    return () => { clearTimeout(timer); controller.abort(); };
  }, [selectedStocks, startDate, endDate, interval, market, venue, usSession]);

  const [isRunning, setIsRunning] = useState(false);
  const [jobProgress, setJobProgress] = useState(0);
  const [jobStatusMessage, setJobStatusMessage] =
    useState("백테스트를 준비하는 중...");
  const [result, setResult] = useState<BacktestResult | null>(null);
  const resultRef = useRef<BacktestResult | null>(null);
  resultRef.current = result;
  const [resultCollapsed, setResultCollapsed] = useState(false);
  const [resultTab, setResultTab] = useState<"equity" | "signals" | "monthly">("equity");
  const [equityWindowRange, setEquityWindowRange] = useState<[number, number] | null>(null);
  useEffect(() => {
    setEquityWindowRange(null);
  }, [result?.run_id]);
  const workbenchSync = useWorkbenchSync();
  const [workbenchTab, setWorkbenchTab] = useState<WorkbenchTab>("design");
  const [hostSelection, setHostSelection] = useState<{ id: string | null; key: number }>({ id: null, key: 0 });
  const hostSelectionSeqRef = useRef(0);
  const lastWorkbenchSelKeyRef = useRef(0);
  const [editorBuildError, setEditorBuildError] = useState<string | null>(null);
  const [restoreStrategyWarning, setRestoreStrategyWarning] = useState<string | null>(null);
  const [unlinkedResultStrategy, setUnlinkedResultStrategy] = useState<{
    runId: string;
    kind: "missing" | "fetch_failed";
  } | null>(null);
  const restoreStrategyWarningRef = useRef<string | null>(null);
  const unlinkedResultStrategyRef = useRef<{
    runId: string;
    kind: "missing" | "fetch_failed";
  } | null>(null);
  const initialUrlStrategyIdRef = useRef<string | null>(null);
  const activeUnlinkedKind =
    result && unlinkedResultStrategy?.runId === result.run_id
      ? unlinkedResultStrategy.kind
      : restoreStrategyWarning
        ? "fetch_failed"
        : null;
  const isResultStrategyUnlinked = activeUnlinkedKind !== null;
  const [editorExternalOpen, setEditorExternalOpen] = useState<{
    key: number;
    yaml: string;
    notice?: string;
    asNewCopy?: boolean;
    preserveClean?: boolean;
  } | null>(null);
  const [editorStrategyOpenRequest, setEditorStrategyOpenRequest] = useState<StrategyFlowEditorProps["strategyOpenRequest"]>(null);
  const editorOpenReqSeqRef = useRef(0);
  const pendingRunUrlJobIdRef = useRef<string | null>(null);
  const liveEditorCtxRef = useRef<ActiveStrategyContext | null>(null);
  const lastEditorIdentityRef = useRef<{ id: string | null; tf: string; sessionKey: number } | null>(null);
  const lastTabReqKeyRef = useRef<number>(workbenchSync.tabRequestKey);
  useEffect(() => {
    workbenchStore.setActiveTab(workbenchTab);
  }, [workbenchTab]);
  useEffect(() => {
    const url = new URL(window.location.href);
    const qpTab = url.searchParams.get("tab");
    const qpId = url.searchParams.get("id")?.trim();
    if (qpId && url.searchParams.has("run")) initialUrlStrategyIdRef.current = qpId;
    if (qpId) setHostSelection({ id: qpId, key: ++hostSelectionSeqRef.current });
    if (qpTab === "design" || qpTab === "results" || qpTab === "trades") {
      setWorkbenchTab(qpTab);
    } else if (url.hash === "#backtest-trades") {
      setWorkbenchTab("trades");
      setTradesOpen(true);
    } else if (url.searchParams.has("run") || url.hash === "#backtest-results") {
      setWorkbenchTab("results");
    }
  }, []);
  useEffect(() => {
    if (workbenchSync.tabRequestKey === lastTabReqKeyRef.current) return;
    lastTabReqKeyRef.current = workbenchSync.tabRequestKey;
    if (workbenchSync.requestedTab) {
      setWorkbenchTab(workbenchSync.requestedTab);
      if (workbenchSync.requestedTab === "trades") setTradesOpen(true);
    }
  }, [workbenchSync.requestedTab, workbenchSync.tabRequestKey]);
  useEffect(() => {
    if (
      workbenchSync.selectedStrategyId &&
      workbenchSync.selectionRequestKey > 0 &&
      workbenchSync.selectionRequestKey !== lastWorkbenchSelKeyRef.current
    ) {
      lastWorkbenchSelKeyRef.current = workbenchSync.selectionRequestKey;
      initialUrlStrategyIdRef.current = null;
      setHostSelection({
        id: workbenchSync.selectedStrategyId,
        key: ++hostSelectionSeqRef.current,
      });
    }
  }, [workbenchSync.selectedStrategyId, workbenchSync.selectionRequestKey]);
  const matchesTargetId = useCallback(
    (ctx: ActiveStrategyContext, targetId: string) =>
      !ctx.dirty && ((ctx.persisted && ctx.id === targetId) || (ctx.template && ctx.artifactId === targetId)),
    [],
  );
  const handleEditorStrategyChange = useCallback((ctx: ActiveStrategyContext) => {
    liveEditorCtxRef.current = ctx;
    setEditorBuildError(ctx.buildError ?? null);
    workbenchStore.setActiveStrategyId(ctx.id);
    workbenchStore.setEditorDirty(ctx.dirty);
    const prev = lastEditorIdentityRef.current;
    const sync = restoringJobSyncRef.current;
    const matchesRestoring = Boolean(
      sync &&
        !ctx.dirty &&
        ((sync.targetStrategyId && matchesTargetId(ctx, sync.targetStrategyId)) ||
          (sync.isInline && !ctx.persisted && ctx.id === null)),
    );
    if (
      sync &&
      !sync.editorSyncDone &&
      !matchesRestoring &&
      prev &&
      prev.sessionKey === ctx.sessionKey &&
      prev.id === ctx.id &&
      prev.tf === ctx.effectiveTimeframe &&
      !ctx.dirty
    ) {
      return;
    }
    if (matchesRestoring && sync) {
      sync.editorSyncDone = true;
      if (sync.targetStrategyId && matchesTargetId(ctx, sync.targetStrategyId)) {
        sync.pageYamlDone = true;
      }
    } else {
      const isInitialUrlStrategyArrival = Boolean(
        initialUrlStrategyIdRef.current && ctx.id === initialUrlStrategyIdRef.current,
      );
      if (isInitialUrlStrategyArrival) {
        initialUrlStrategyIdRef.current = null;
        if (
          resultRef.current &&
          unlinkedResultStrategyRef.current?.runId === resultRef.current.run_id &&
          (!prev || prev.sessionKey !== ctx.sessionKey || selectedIdRef.current !== ctx.id)
        ) {
          previousResult.current = null;
        }
      }
      if (prev && prev.sessionKey !== ctx.sessionKey) {
        setParamOverrides({});
        setParameterGridText("");
        if (!isInitialUrlStrategyArrival) {
          initialUrlStrategyIdRef.current = null;
          setRestoreStrategyWarning(null);
          restoreStrategyWarningRef.current = null;
        }
      }
      const hasRunParam = typeof window !== "undefined" && new URL(window.location.href).searchParams.has("run");
      const restoredIntervalApplies =
        isInitialUrlStrategyArrival &&
        unlinkedResultStrategyRef.current?.kind === "missing" &&
        unlinkedResultStrategyRef.current.runId === resultRef.current?.run_id;
      const shouldSyncTimeframe = restoredIntervalApplies
        ? false
        : prev
          ? prev.sessionKey !== ctx.sessionKey || prev.tf !== ctx.effectiveTimeframe
          : Boolean(ctx.id && !hasRunParam);
      if (
        shouldSyncTimeframe &&
        ctx.effectiveTimeframe &&
        intervalSupportOptionsRef.current.some((option) => option.value === ctx.effectiveTimeframe)
      ) {
        setSelectedInterval((curr) => (curr === ctx.effectiveTimeframe ? curr : ctx.effectiveTimeframe));
      }
    }
    lastEditorIdentityRef.current = { id: ctx.id, tf: ctx.effectiveTimeframe, sessionKey: ctx.sessionKey };
    if (!ctx.persisted || ctx.dirty || !ctx.id || ctx.template) {
      editorProvidedIdYamlRef.current = null;
      setImportedYaml(ctx.yaml);
      setHandoffName(ctx.name);
      setSelectedId(null);
      setSavedYaml(null);
    } else {
      editorProvidedIdYamlRef.current = { id: ctx.id, yaml: ctx.yaml };
      setImportedYaml(null);
      setSelectedId(ctx.id);
      setSavedYaml(ctx.yaml);
    }
  }, [matchesTargetId]);
  const switchWorkbenchTab = useCallback((next: WorkbenchTab) => {
    setWorkbenchTab(next);
    if (next === "trades") setTradesOpen(true);
    if (typeof window !== "undefined") {
      const url = new URL(window.location.href);
      url.searchParams.set("tab", next);
      window.history.replaceState(null, "", url);
    }
  }, []);
  const [focusedTrade, setFocusedTrade] = useState<{ from: string; to: string; symbol?: string; label: string } | null>(null);
  const [recentJobs, setRecentJobs] = useState<BacktestJobStatus[]>([]);
  useEffect(() => {
    let cancelled = false;
    const controller = new AbortController();
    void listBacktestJobs(undefined, { signal: controller.signal }).then((response) => {
      if (cancelled || !response.success) return;
      setRecentJobs(
        [...response.data]
          .filter((job) => job.state === "completed")
          .sort((a, b) => b.created_at.localeCompare(a.created_at))
          .slice(0, 15),
      );
    }).catch(() => { /* 최근 실행 목록은 보조 수단이다. */ });
    return () => { cancelled = true; controller.abort(); };
  }, [result?.run_id]);
  useEffect(() => {
    if (!result) return;
    setFocusedTrade(null);
    setResultTab(
      !unlinkedResultStrategyRef.current &&
        !restoreStrategyWarningRef.current &&
        (result.trades_count ?? 0) === 0
        ? "signals"
        : "equity",
    );
    setWorkbenchTab("results");
  }, [result]);
  const previousResult = useRef<BacktestResult | null>(null);
  useEffect(() => {
    // Keep completed results available, but separate them from edited settings.
    if (restoringJobSyncRef.current && result?.run_id === restoringJobSyncRef.current.runId) {
      previousResult.current = result;
      if (restoringJobSyncRef.current.pageYamlDone && restoringJobSyncRef.current.editorSyncDone) {
        restoringJobSyncRef.current = null;
      }
      return;
    }
    if (result && result === previousResult.current) setResultCollapsed(true);
    previousResult.current = result;
  }, [settingsKey, result]);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (error && !result && !isRunning) {
      setWorkbenchTab("results");
    }
  }, [error, result, isRunning]);
  const [tradesOpen, setTradesOpen] = useState(false);
  const [tradesPage, setTradesPage] = useState(0);
  const [compareJobId, setCompareJobId] = useState("");
  const [comparison, setComparison] = useState<BacktestComparison | null>(null);
  const [comparisonError, setComparisonError] = useState<string | null>(null);
  const [comparisonLoading, setComparisonLoading] = useState(false);
  const settingsSectionRef = useRef<HTMLDivElement | null>(null);
  const resultSectionRef = useRef<HTMLDivElement | null>(null);
  const resultHeaderRef = useRef<HTMLDivElement | null>(null);
  const tradesSectionRef = useRef<HTMLDivElement | null>(null);
  const anchorHighlightTimerRef = useRef<number | null>(null);
  const [highlightedAnchor, setHighlightedAnchor] = useState<string | null>(null);
  const resumedJobRef = useRef(false);
  const pendingResultScrollRef = useRef(false);

  // 데이터 로드 (strategies API가 14개 전체 포함)
  useEffect(() => {
    const loadData = async () => {
      try {
        const res = await listStrategies();
        setAllStrategies(res.data || []);
        setBackendDown(false);
      } catch {
        setAllStrategies([]);
        setBackendDown(true);
      } finally {
        setIsLoading(false);
      }
    };
    loadData();
  }, []);

  const restoreResult = useCallback((saved: BacktestResult, options?: { syncEditor?: boolean }) => {
    const syncEditor = options?.syncEditor ?? false;
    const input = saved.input_settings;
    const a = saved.assumptions;
    if (!syncEditor) {
      restoredEndDatePending.current = true;
      endDateEdited.current = true;
      restoringJobSyncRef.current = null;
      setRestoreStrategyWarning(null);
      restoreStrategyWarningRef.current = null;
      setUnlinkedResultStrategy(null);
      unlinkedResultStrategyRef.current = null;
      setRestoredWithoutInputs(!input);
      previousResult.current = null;
      setResultCollapsed(false);
      resultRef.current = saved;
      setResult(saved);
      writeActiveBacktestJob(saved.run_id);
      return;
    }
    const inputStrategyId = typeof input?.strategy_id === "string" && input.strategy_id && input.strategy_id !== "custom_yaml" ? input.strategy_id : null;
    const resultStrategyId = typeof saved.strategy_id === "string" && saved.strategy_id && saved.strategy_id !== "custom_yaml" && !saved.strategy_id.startsWith("inline:") ? saved.strategy_id : null;
    const strategyId = inputStrategyId ?? resultStrategyId;
    const knownStrategyId = strategyId && strategiesRef.current.some(strategy => strategy.id === strategyId) ? strategyId : null;
    const inlineYaml = input?.yaml_content ?? null;
    const targetStrategyId = knownStrategyId ?? (strategyId && !inlineYaml ? strategyId : null);
    const isInline = Boolean(!targetStrategyId && inlineYaml);

    const commitRestoredState = (
      loadedYaml?: string,
      loadedArtifact?: { id: string; name: string; template: boolean; readonly: boolean } | null,
    ) => {
      restoredEndDatePending.current = true;
      endDateEdited.current = true;
      setEndDateHint("저장 결과의 종료일입니다. 현재 선택 종목의 확정 여부를 뜻하지 않습니다.");
      const live = liveEditorCtxRef.current;
      const isResolvedTemplate = Boolean(
        targetStrategyId &&
          ((loadedArtifact && (loadedArtifact.template || loadedArtifact.readonly)) ||
            (live && live.template && live.artifactId === targetStrategyId)),
      );
      const editorAlreadyMatches =
        (!targetStrategyId && !isInline) ||
        Boolean(
          live &&
            !live.dirty &&
            ((targetStrategyId && matchesTargetId(live, targetStrategyId)) ||
              (isInline && !live.persisted && live.id === null)),
        );
      const resolvedSavedYaml =
        targetStrategyId
          ? (loadedYaml ?? (live && matchesTargetId(live, targetStrategyId) ? live.yaml : undefined))
          : undefined;
      const pageYamlAlreadyMatches =
        !targetStrategyId || isResolvedTemplate || selectedIdRef.current === targetStrategyId || resolvedSavedYaml !== undefined;
      restoringJobSyncRef.current = {
        runId: saved.run_id,
        targetStrategyId,
        isInline,
        pageYamlDone: pageYamlAlreadyMatches,
        editorSyncDone: editorAlreadyMatches,
      };
      if (targetStrategyId && isResolvedTemplate) {
        setRestoreStrategyWarning(null);
        restoreStrategyWarningRef.current = null;
        setUnlinkedResultStrategy(null);
        unlinkedResultStrategyRef.current = null;
        editorProvidedIdYamlRef.current = null;
        setSelectedId(null);
        setSavedYaml(null);
        setImportedYaml(loadedYaml ?? live?.yaml ?? null);
        setHandoffName(loadedArtifact?.name ?? live?.name ?? strategyText(saved.strategy_name) ?? "");
        restoringJobSyncRef.current.pageYamlDone = true;
        restoringJobSyncRef.current.editorSyncDone = true;
      } else if (targetStrategyId) {
        setRestoreStrategyWarning(null);
        restoreStrategyWarningRef.current = null;
        setUnlinkedResultStrategy(null);
        unlinkedResultStrategyRef.current = null;
        if (resolvedSavedYaml !== undefined) {
          editorProvidedIdYamlRef.current = { id: targetStrategyId, yaml: resolvedSavedYaml };
          setSavedYaml(resolvedSavedYaml);
          restoringJobSyncRef.current.pageYamlDone = true;
        } else {
          editorProvidedIdYamlRef.current = null;
        }
        setSelectedId(targetStrategyId);
        setImportedYaml(null);
        setHandoffName("");
      } else if (isInline && inlineYaml) {
        setRestoreStrategyWarning(null);
        restoreStrategyWarningRef.current = null;
        setUnlinkedResultStrategy(null);
        unlinkedResultStrategyRef.current = null;
        // 최근 실행에서 되살린 인라인 YAML 을 파일 업로드로 오인시키지 않는다.
        editorProvidedIdYamlRef.current = null;
        setSelectedId(null);
        setImportedYaml(loadedYaml ?? inlineYaml);
        setHandoffName(`최근 실행 전략: ${strategyText(saved.strategy_name) || "이름 미확인"}`);
      } else {
        if (!live) {
          editorProvidedIdYamlRef.current = null;
          setSelectedId(strategyId);
          setImportedYaml(null);
          setHandoffName("");
        }
        const legacyWarning = "전략 정보가 없는 이전 실행 결과이므로 현재 편집기 전략을 그대로 유지합니다.";
        const unlinked = { runId: saved.run_id, kind: "missing" as const };
        setUnlinkedResultStrategy(unlinked);
        unlinkedResultStrategyRef.current = unlinked;
        setRestoreStrategyWarning(legacyWarning);
        restoreStrategyWarningRef.current = legacyWarning;
      }
      setMarket(a?.market ?? "kr");
      setBenchmarkTarget(a?.benchmark_target ?? "auto");
      setVenue(a?.venue ?? "krx");
      if (a?.market === "us") {
        setUsOrderWindow(a.input_minute_mode ? a.order_window ?? "" : a.session as UsOrderWindow);
      }
      setSelectedStocks(input?.symbols ?? a?.symbols ?? [...new Set(saved.trades?.map(t => t.symbol) ?? [])]);
      setStartDate(saved.start_date); setEndDate(saved.end_date);
      setSelectedInterval(saved.interval); setInitialCapital(saved.initial_capital);
      setBroker(input?.broker ?? a?.broker ?? DEFAULT_BACKTEST_BROKER);
      const pct = (v: number | null | undefined) => v == null ? "" : String(v * 100);
      setCommissionRate(pct(input ? input.commission_rate : a?.commission_rate));
      setTaxRate(pct(input ? input.tax_rate : a?.tax_rate));
      setSlippage(pct(input?.slippage ?? a?.slippage));
      setFillModel(restoreFillModel(input?.fill_model ?? a?.fill_model));
      if (input) {
        setParamOverrides(input.param_overrides ?? {});
        setOosFractionPct((input.oos_fraction ?? 0.3) * 100);
        setBootstrapSamples(input.bootstrap_samples ?? 1000);
        setValidationSeed(input.validation_seed ?? 42);
        setVolumeParticipationPct(input.max_volume_participation_pct ?? 10);
        setMembershipMode(input.membership_mode ?? "warn");
        setPortfolioAllocation(restoredPortfolioAllocation(input));
        setDynamicUniverseDraft(dynamicUniverseDraftFrom(input.dynamic_universe));
        setRebalanceEveryBars(input.rebalance_every_bars ?? 20);
        setParameterGridText(input.parameter_grid ? JSON.stringify(input.parameter_grid) : "");
        setOptimizationObjective(input.optimization_objective ?? "sharpe");
        setWalkForwardDraft(input.walk_forward
          ? { mode: input.walk_forward.mode, folds: input.walk_forward.folds, oosRatioPct: (input.walk_forward.oos_ratio ?? 0.2) * 100 }
          : { mode: "off", folds: 3, oosRatioPct: 20 });
      }
      setRestoredWithoutInputs(!input);
      previousResult.current = saved;
      setResultCollapsed(false);
      resultRef.current = saved;
      setResult(saved);
      writeActiveBacktestJob(saved.run_id);
      if (pendingRunUrlJobIdRef.current) {
        const url = new URL(window.location.href);
        url.searchParams.set("run", saved.run_id || pendingRunUrlJobIdRef.current);
        window.history.replaceState(null, "", url);
        pendingRunUrlJobIdRef.current = null;
      }
    };

    const showResultOnlyOnFetchFailure = (errorMessage?: string) => {
      restoredEndDatePending.current = true;
      endDateEdited.current = true;
      restoringJobSyncRef.current = null;
      setRestoredWithoutInputs(!input);
      previousResult.current = null;
      setResultCollapsed(false);
      const fetchWarning = `이전 실행 결과는 불러왔지만 전략 원문을 열지 못했습니다(${errorMessage || "조회 실패"}). 현재 편집기 전략은 그대로 유지됩니다.`;
      const unlinked = { runId: saved.run_id, kind: "fetch_failed" as const };
      setUnlinkedResultStrategy(unlinked);
      unlinkedResultStrategyRef.current = unlinked;
      setRestoreStrategyWarning(fetchWarning);
      restoreStrategyWarningRef.current = fetchWarning;
      resultRef.current = saved;
      setResult(saved);
      writeActiveBacktestJob(saved.run_id);
      if (pendingRunUrlJobIdRef.current) {
        const url = new URL(window.location.href);
        url.searchParams.set("run", saved.run_id || pendingRunUrlJobIdRef.current);
        window.history.replaceState(null, "", url);
        pendingRunUrlJobIdRef.current = null;
      }
    };

    const handleOpenSettled = (
      outcome: "applied" | "cancelled" | "failed",
      loadedYaml?: string,
      errorMessage?: string,
      loadedArtifact?: { id: string; name: string; template: boolean; readonly: boolean } | null,
    ) => {
      if (outcome === "applied") {
        commitRestoredState(loadedYaml, loadedArtifact);
      } else if (outcome === "failed") {
        showResultOnlyOnFetchFailure(errorMessage);
      } else {
        pendingRunUrlJobIdRef.current = null;
        pendingResultScrollRef.current = false;
      }
    };

    const live = liveEditorCtxRef.current;
    if (targetStrategyId) {
      if (live && matchesTargetId(live, targetStrategyId)) {
        commitRestoredState();
        return;
      }
      setEditorStrategyOpenRequest({
        key: ++editorOpenReqSeqRef.current,
        kind: "saved",
        strategyId: targetStrategyId,
        onSettled: handleOpenSettled,
      });
      return;
    }
    if (isInline && inlineYaml) {
      setEditorStrategyOpenRequest({
        key: ++editorOpenReqSeqRef.current,
        kind: "inline",
        yaml: inlineYaml,
        notice: `최근 실행 전략('${strategyText(saved.strategy_name) || "복원 전략"}')을 편집기에 불러왔습니다.`,
        asNewCopy: true,
        preserveClean: true,
        onSettled: handleOpenSettled,
      });
      return;
    }
    commitRestoredState();
  }, [matchesTargetId]);

  useEffect(() => {
    if (!pendingResultScrollRef.current || isRunning) return;
    if (result) {
      pendingResultScrollRef.current = false;
      window.requestAnimationFrame(() => {
        (resultHeaderRef.current ?? resultSectionRef.current)?.scrollIntoView({ behavior: "smooth", block: "start" });
      });
    } else if (error) {
      pendingResultScrollRef.current = false;
      pendingRunUrlJobIdRef.current = null;
    }
  }, [result, error, isRunning]);

  const jobAbortRef = useRef<AbortController | null>(null);
  const [activeJobId, setActiveJobId] = useState<string | null>(null);
  const [cancelling, setCancelling] = useState(false);
  const jobSeqRef = useRef(0);
  useEffect(() => () => { jobAbortRef.current?.abort(); }, []);

  const resolveBacktestJob = useCallback(
    async (jobId: string, options?: { restoring?: boolean }) => {
      const restoring = options?.restoring ?? false;
      let shouldClearStoredJob = false;
      jobAbortRef.current?.abort();
      const controller = new AbortController();
      jobAbortRef.current = controller;
      const signal = controller.signal;
      const seq = ++jobSeqRef.current;
      const stale = () => signal.aborted || seq !== jobSeqRef.current;
      setActiveJobId(jobId);

      setIsRunning(true);
      setJobProgress(5);
      setJobStatusMessage(
        restoring
          ? "마지막 백테스트 작업을 다시 불러오는 중..."
          : "백테스트 작업을 시작하는 중...",
      );

      try {
        const statusResponse = await getBacktestJobStatus(jobId, { signal });
        if (stale()) return;
        if (!statusResponse.success || !statusResponse.data) {
          throw new Error(
            userMessage(statusResponse, "백테스트 상태를 확인할 수 없습니다."),
          );
        }

        const initialStatus = statusResponse.data;
        setJobProgress(Math.min(Math.max(initialStatus.progress || 5, 5), 100));
        setJobStatusMessage(getJobStatusMessage(initialStatus));

        if (initialStatus.state === "completed") {
          const finalResponse = await getBacktestJobResult(jobId, { signal });
          if (stale()) return;
          if (finalResponse.success && finalResponse.data) {
            // Keep the completed job id: returning to this page reopens its result.
            restoreResult(finalResponse.data, { syncEditor: restoring });
            setError(null);
            return;
          }
          shouldClearStoredJob = true;
          throw new Error(
            userMessage(finalResponse, "백테스트 결과 데이터가 비어 있습니다"),
          );
        }

        if (initialStatus.state === "failed") {
          shouldClearStoredJob = true;
          throw new Error(initialStatus.error || "백테스트가 실패했습니다.");
        }

        if (initialStatus.state === "cancelled") {
          shouldClearStoredJob = true;
          throw new Error("백테스트가 취소되었습니다.");
        }

        const finalResponse = await waitForBacktestJobResult(jobId, {
          signal,
          onStatus: (status) => {
            if (stale()) return;
            setJobProgress(Math.min(Math.max(status.progress || 5, 5), 100));
            setJobStatusMessage(getJobStatusMessage(status));
          },
        });
        if (stale()) return;
        if (finalResponse.success && finalResponse.data) {
          restoreResult(finalResponse.data, { syncEditor: restoring });
          setError(null);
          return;
        }
        shouldClearStoredJob = true;
        throw new Error(
          userMessage(finalResponse, "백테스트 결과 데이터가 비어 있습니다"),
        );
      } catch (e) {
        if (stale() || (e instanceof DOMException && e.name === "AbortError")) return;
        if (e instanceof ApiError && [404, 410].includes(e.statusCode)) shouldClearStoredJob = true;
        setError(userMessage(e, "백테스트를 완료하지 못했습니다."));
      } finally {
        if (stale()) return;
        if (shouldClearStoredJob) {
          clearActiveBacktestJob();
        }
        setActiveJobId(null);
        setIsRunning(false);
        setJobProgress(0);
      }
    },
    [restoreResult],
  );

  // 실행 취소: pending/running 작업만 서버가 받아들인다. 완료 이력은 서버가 보존한다.
  const handleCancel = useCallback(async () => {
    const jobId = activeJobId;
    if (!jobId || cancelling) return;
    setCancelling(true);
    try {
      await cancelBacktestJob(jobId);
      jobAbortRef.current?.abort();
      jobSeqRef.current += 1;
      clearActiveBacktestJob();
      setActiveJobId(null);
      setIsRunning(false);
      setJobProgress(0);
      setError("백테스트가 취소되었습니다.");
    } catch (e) {
      // 409: 이미 끝난 작업(완료/실패/취소). 폴링이 최종 상태를 이어서 보여 준다.
      setError(userMessage(e, "백테스트를 취소하지 못했습니다."));
    } finally {
      setCancelling(false);
    }
  }, [activeJobId, cancelling]);

  useEffect(() => {
    if (isLoading || resumedJobRef.current || handoffRequested.current) return;
    resumedJobRef.current = true;
    const jobId = new URL(window.location.href).searchParams.get("run") || readActiveBacktestJob()?.jobId;
    if (!jobId) return;
    void resolveBacktestJob(jobId, { restoring: true });
  }, [isLoading, resolveBacktestJob]);

  // Import 핸들러
  const handleImport = useCallback((file: File, content: string) => {
    setEditorExternalOpen({
      key: Date.now(),
      yaml: content,
      notice: `'${file.name}' 파일을 편집기에 열었습니다.`,
      asNewCopy: true,
    });
    if (!workbenchStore.getState().editorDirty) {
      setImportedYaml(content);
      setSelectedId(null);
      setHandoffName("");
      setParamOverrides({});
    }
    setRunPopover(null);
    switchWorkbenchTab("design");
    applyStrategyTimeframe(content);
  }, [applyStrategyTimeframe, switchWorkbenchTab]);
  const handleImportReset = useCallback(() => {
    setImportedYaml(null);
    setSelectedId(null);
    setHandoffName(""); setParamOverrides({});
  }, []);

  // 백테스트 실행
  const handleRun = useCallback(async () => {
    if (typeof editorBuildError === "string" && editorBuildError) { setError(editorBuildError); return; }
    const invalid = !selectedId && !importedYaml ? "전략을 선택하세요." : !selectedStocks.length ? "종목을 선택하세요." : !broker ? "거래 비용 기준(증권사)을 선택하세요." : !isValidInitialCapital(initialCapital) ? "초기 자본은 0보다 큰 숫자여야 합니다." : !startDate || !endDate ? "시작일과 종료일을 선택하세요." : startDate > endDate ? "시작일은 종료일보다 늦을 수 없습니다." : null;
    if (invalid) { setError(invalid); return; }
    jobAbortRef.current?.abort(); jobSeqRef.current += 1;
    setActiveJobId(null);

    setIsRunning(true);
    setJobProgress(5);
    setJobStatusMessage("백테스트 작업을 시작하는 중...");
    setError(null);
    if (typeof setRestoreStrategyWarning === "function") setRestoreStrategyWarning(null);
    setResult(null);
    setComparison(null);
    setComparisonError(null);

    try {
      if (!broker) throw new Error("거래 비용 기준(증권사)을 선택하세요.");
      const commission = costRateInput("수수료", commissionRate);
      // 미장 매도에는 거래세가 없다(서버가 SEC 를 적용).
      const tax = market === "kr" ? costRateInput("거래세", taxRate) : undefined;
      const slip = costRateInput("슬리피지", slippage);
      let response;
      let parameterGrid: Record<string, Array<number | string | boolean>> | undefined;
      if (parameterGridText.trim()) {
        const parsed = JSON.parse(parameterGridText) as unknown;
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
          throw new Error("설정값 탐색 범위를 다시 입력해 주세요.");
        }
        parameterGrid = buildParameterGrid(parsed as Record<string, unknown>);
      }
      if (countCandidates(parameterGrid) > MAX_GRID_CANDIDATES) {
        throw new Error(`탐색 조합이 최대 ${MAX_GRID_CANDIDATES}개를 넘습니다. 범위를 줄여 주세요.`);
      }
      const walkForward = buildWalkForward(walkForwardDraft);
      const searchOptions = parameterGrid || walkForward
        ? {
            parameter_grid: parameterGrid,
            walk_forward: walkForward,
            optimization_objective: optimizationObjective,
            max_grid_candidates: MAX_GRID_CANDIDATES,
            max_grid_parallelism: 2,
          }
        : {};

      const snapshotKey = checkKey, snapshotSettings = settingsKey;
      const dynamicUniverse = JSON.parse(snapshotKey).dynamic_universe;
      if (!activeYaml) throw new Error("전략 내용을 불러오는 중입니다. 잠시 후 다시 실행해 주세요.");
      const checked = await checkBacktest(JSON.parse(snapshotKey));
      if (checked.context_hash !== await sourceHash(snapshotKey) ||
          checked.source_hash !== await sourceHash(activeYaml) ||
          latestCheckKey.current !== snapshotSettings) {
        throw new Error("실행 설정이 바뀌었습니다. 다시 확인해 주세요.");
      }
      setSupport(checked);
      if (checked.document?.valid !== true) {
        const firstError = checked.document?.first_error ?? checked.execution?.first_error;
        throw new Error(firstError?.code && !/[가-힣]/.test(firstError.message ?? "") ? strategyCheckErrorSummary(firstError, firstError === checked.document?.first_error) : firstError?.message ??
          "전략 사전 확인 결과를 받지 못했습니다. 연결 상태를 확인해 주세요.");
      }
      if (checked.execution?.status !== "supported") {
        const executionError = checked.execution?.first_error;
        throw new Error(executionError?.code && !/[가-힣]/.test(executionError.message ?? "") ? strategyCheckErrorSummary(executionError, false) : executionError?.message ??
          "실행 가능 여부를 확인하지 못했습니다. 설정과 연결을 확인해 주세요.");
      }

      // The previous completed job is no longer the latest run: forget it before
      // submitting, so a reload while this request is pending cannot reopen it.
      clearActiveBacktestJob();

      // 1. Import된 YAML이 있으면 커스텀 백테스트
      if (importedYaml) {
        response = await runCustomBacktest(
          importedYaml,
          selectedStocks,
          startDate,
          endDate,
          interval,
          initialCapital,
          commission,
          tax,
          slip,
          resolveBacktestVenue(market, venue),
          market,
          resolveBacktestSession(market, venue, usSession),
          {
            ...searchOptions,
            param_overrides: paramOverrides,
            oos_fraction: oosFractionPct / 100,
            bootstrap_samples: bootstrapSamples,
            validation_seed: validationSeed,
            ruin_fraction: 0.5,
            max_volume_participation_pct: volumeParticipationPct,
            broker,
            ...benchmarkOption,
            membership_mode: membershipMode,
            fill_model: fillModelForRequest(fillModel),
            portfolio_allocation: portfolioAllocation,
            rebalance_every_bars:
              portfolioAllocation === "equal_rebalance" ? rebalanceEveryBars : undefined,
            dynamic_universe: dynamicUniverse,
          },
        );
      }
      // 2. 전략 선택 시 프리셋 백테스트
      else if (selectedId) {
        response = await runBacktest({
          strategy_id: selectedId,
          yaml_content: savedYaml ?? undefined,
          symbols: selectedStocks,
          start_date: startDate,
          end_date: endDate,
          interval,
          market,
          session:
            resolveBacktestSession(market, venue, usSession),
          venue: resolveBacktestVenue(market, venue),
          initial_capital: initialCapital,
          commission_rate: commission,
          tax_rate: tax,
          slippage: slip,
          oos_fraction: oosFractionPct / 100,
          bootstrap_samples: bootstrapSamples,
          validation_seed: validationSeed,
          ruin_fraction: 0.5,
          max_volume_participation_pct: volumeParticipationPct,
          broker,
          ...benchmarkOption,
          membership_mode: membershipMode,
          fill_model: fillModelForRequest(fillModel),
          ...searchOptions,
          portfolio_allocation: portfolioAllocation,
          rebalance_every_bars:
            portfolioAllocation === "equal_rebalance" ? rebalanceEveryBars : undefined,
          dynamic_universe: dynamicUniverse,
          param_overrides:
            Object.keys(paramOverrides).length > 0 ? paramOverrides : undefined,
        });
      } else {
        throw new Error("전략을 선택하거나 전략 파일을 올려 주세요");
      }

      if (response.success && response.job_id) {
        writeActiveBacktestJob(response.job_id);
        await resolveBacktestJob(response.job_id);
      } else if (response.success && response.data) {
        clearActiveBacktestJob();
        restoreResult(response.data, { syncEditor: false });
      } else if (response.success) {
        clearActiveBacktestJob();
        setError("백테스트 작업 ID가 비어 있습니다");
      } else {
        clearActiveBacktestJob();
        setError(userMessage(response, "백테스트를 완료하지 못했습니다."));
      }
    } catch (e) {
      clearActiveBacktestJob();
      setError(userMessage(e, "백테스트를 완료하지 못했습니다."));
    } finally {
      setIsRunning(false);
      setJobProgress(0);
    }
  }, [
    editorBuildError,
    selectedId,
    importedYaml,
    savedYaml, activeYaml, checkKey, settingsKey,
    selectedStocks,
    startDate,
    endDate,
    interval,
    market,
    benchmarkTarget,
    usSession,
    venue,
    initialCapital,
    broker,
    commissionRate,
    taxRate,
    slippage,
    oosFractionPct,
    bootstrapSamples,
    validationSeed,
    volumeParticipationPct,
    membershipMode,
    fillModel,
    parameterGridText,
    optimizationObjective,
    walkForwardDraft,
    portfolioAllocation,
    rebalanceEveryBars,
    paramOverrides,
    resolveBacktestJob,
    restoreResult,
  ]);

  useEffect(() => {
    if (!pendingRerunRef.current) return;
    pendingRerunRef.current = false;
    void handleRun();
  }, [startDate, paramOverrides, handleRun]);
  useEffect(() => {
    setExecutionDetailsOpen(false);
  }, [result]);

  const resultDisplay = resultMarketDisplay(result);
  const resultBenchmark = benchmarkSeriesForResult(result);
  const formatCurrency = (value: number) => formatMarketMoney(
    value,
    resultDisplay.currency === "USD" ? "us" : "kr",
    {
      suffix: resultDisplay.currency === "USD",
      compact: resultDisplay.currency !== "USD",
      invalid: "미제공",
    },
  );
  const hasBenchmark = resultBenchmark !== null;
  // 분봉 결과에는 일봉 지수를 대신 쓰지 않는다. 값은 "-", 사유는 화면에 밝힌다.
  const intradayNoBenchmark = Boolean(result) && !isDailyBacktestInterval(result?.interval) && !hasBenchmark;
  const benchmarkMetric = (value: number | null | undefined, digits: number) =>
    hasBenchmark && typeof value === "number" ? fixed(value, digits) : "-";

  // Y축 범위 계산 (15% 패딩)
  const yAxisDomain = useMemo((): [number, number] => {
    if (!result?.equity_curve) return [0, 100_000_000];
    const values = Object.values(result.equity_curve);
    const benchmarkValues = benchmarkSeriesForResult(result)?.curve;
    const benchmarkCapital = benchmarkValues
      ? Object.values(benchmarkValues).map(
          (pct) => result.initial_capital * (1 + pct / 100),
        )
      : [];
    const symbolCurveValues = result.symbol_curves
      ? Object.values(result.symbol_curves).flatMap((curve) =>
          Object.values(curve),
        )
      : [];
    const allValues = [
      ...values,
      ...benchmarkCapital,
      ...symbolCurveValues,
      result.initial_capital,
    ];
    const min = Math.min(...allValues);
    const max = Math.max(...allValues);
    const padding = (max - min) * 0.15;
    return [Math.max(0, min - padding), max + padding];
  }, [result]);

  const symbolName = useSymbolNames(Object.keys(result?.symbol_curves ?? {}).concat(result?.trades?.map(t => t.symbol) ?? []).map(code => ({ market: result?.assumptions?.market ?? "kr", code })));
  const singleCurveSymbols = Object.keys(result?.symbol_curves ?? {});
  const singleSymbolLabel = singleCurveSymbols.length === 1
    ? symbolName(result?.assumptions?.market ?? "kr", singleCurveSymbols[0]) || singleCurveSymbols[0]
    : undefined;
  const verdictSummary = useMemo(
    () => buildBacktestVerdictSummary(result, {
      benchmarkLabel: resultBenchmark?.label,
      formatMoney: formatCurrency,
      symbolLabel: singleSymbolLabel,
      activeYaml: isResultStrategyUnlinked ? null : activeYaml,
    }),
    // formatCurrency follows resultDisplay(currency), which changes together with result.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [result, resultBenchmark, singleSymbolLabel, activeYaml, isResultStrategyUnlinked],
  );
  const relaxSuggestion = useMemo(() => {
    const runtime = executionParams.find((param) =>
      ["int", "float", "number"].includes(param.type ?? "number") &&
      typeof param.defaultValue === "number" &&
      Number.isFinite(param.defaultValue),
    );
    if (runtime) {
      const current = typeof paramOverrides[runtime.name] === "number"
        ? paramOverrides[runtime.name] as number
        : runtime.defaultValue as number;
      const next = /period|lookback|fast|slow/i.test(runtime.name)
        ? Math.max(/fast/i.test(runtime.name) ? 2 : 3, Math.floor(current - Math.max(1, Math.min(2, Math.floor(current / 3)))))
        : Math.round(current * 0.9 * 100) / 100;
      if (next === current) return null;
      return {
        name: runtime.name,
        next,
        text: `${runtimeParamLabel(runtime)} ${current} → ${next}으로 다시 실행`,
      };
    }
    const entry = Object.entries(selectedStrategy?.params ?? {}).find(([, definition]) =>
      ["int", "float", "number"].includes(definition.type ?? "number") && typeof definition.default === "number",
    );
    if (!entry) return null;
    const [name, definition] = entry;
    const current = typeof paramOverrides[name] === "number" ? paramOverrides[name] as number : definition.default;
    const next = /period|lookback|fast|slow/i.test(name)
      ? Math.max(/fast/i.test(name) ? 2 : 3, Math.floor(current - Math.max(1, Math.min(2, Math.floor(current / 3)))))
      : Math.round(current * 0.9 * 100) / 100;
    if (next === current) return null;
    return {
      name,
      next,
      text: `${runtimeParamLabel({ name, label: definition.label })} ${current} → ${next}으로 다시 실행`,
    };
  }, [executionParams, selectedStrategy, paramOverrides]);
  const tradesRunId = result?.run_id;
  useEffect(() => { setTradesPage(0); }, [tradesRunId]);
  const tradesView = paginateTrades(result?.trades ?? [], tradesPage, TRADES_PAGE_SIZE);
  const symbolSeries: SymbolCurveSeries[] = useMemo(() => {
    if (!result?.symbol_curves) return [];
    return Object.keys(result.symbol_curves).map((symbol, index) => ({
      symbol,
      label: symbolName(result.assumptions?.market ?? "kr", symbol) || symbol,
      dataKey: buildSymbolCurveDataKey(symbol),
      color: CHART_COLORS.symbols[index % CHART_COLORS.symbols.length],
    }));
  }, [result, symbolName]);

  // 차트 데이터 (비교 지수는 초기자본 기준 절대값으로 변환, drawdown 포함)
  const chartData: ChartDataPoint[] = useMemo(() => {
    if (!result?.equity_curve) return [];
    return buildBacktestChartData(result, result.initial_capital);
  }, [result]);

  // 거래 내역 (Buy/Sell 마커용)
  const tradeMarkers: TradeMarker[] = useMemo(() => {
    if (!result?.trades || result.trades.length === 0) return [];

    return result.trades.map((trade) => ({
      date: normalizeTradeMarkerDate(trade.time, result.interval, chartData, result.assumptions?.market),
      type: trade.direction.toLowerCase() as "buy" | "sell",
      price: trade.price,
    }));
  }, [chartData, result]);

  const canRun = canSubmitBacktest({ activeYaml, selectedId, importedYaml, selectedStocks, startDate, endDate, broker, initialCapital }) && !(typeof editorBuildError === "string" && editorBuildError);
  const usesRequestWindow = Boolean(result && resultEngine(result) === "rust");
  const handleCompare = useCallback(async () => {
    if (!result || !compareJobId.trim()) return;
    setComparisonLoading(true);
    setComparisonError(null);
    try {
      const response = await compareBacktests(result.run_id, compareJobId.trim());
      if (!response.success || !response.data) {
        throw new Error(userMessage(response, "비교 결과가 비어 있습니다."));
      }
      setComparison(response.data);
    } catch (reason) {
      setComparison(null);
      setComparisonError(userMessage(reason, "백테스트 비교에 실패했습니다."));
    } finally {
      setComparisonLoading(false);
    }
  }, [compareJobId, result]);
  const handleFactsheetDownload = useCallback(async () => {
    if (!result) return;
    setComparisonError(null);
    try {
      const blob = await downloadBacktestFactsheet(result.run_id);
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement("a");
      anchor.href = url;
      anchor.download = `${result.run_id}-factsheet.pdf`;
      anchor.click();
      URL.revokeObjectURL(url);
    } catch (reason) {
      setComparisonError(userMessage(reason, "보고서를 내려받지 못했습니다."));
    }
  }, [result]);
  const mobileSelectionLabel = importedYaml
    ? "커스텀 YAML"
    : selectedStrategy?.name || "전략 선택 필요";
  const resultActionLabel = result
    ? "결과 보기"
    : error
      ? "오류 보기"
      : "결과 없음";
  const isLowConfidence = Boolean(
    result?.data_warnings?.length ||
      result?.membership_evidence?.some(evidence => evidence.status === "ledger_unavailable"),
  );
  const nextRequiredStepCopy = !selectedId && !importedYaml
    ? "1단계: 위 [전략] 버튼을 눌러 시험할 전략을 선택하세요."
    : !selectedStocks.length
      ? "2단계: [종목] 버튼을 눌러 시험할 종목을 선택하세요."
      : !broker
        ? "3단계: [⚙ 매개변수·비용]에서 거래 비용 기준(증권사)을 선택하세요."
        : !startDate || !endDate
          ? "4단계: [기간]에서 시작일과 종료일을 확인하세요."
          : "설정 완료 · 오른쪽 [실행]을 눌러 백테스트를 시작하세요.";
  const runStatusCopy = isRunning
    ? `${jobStatusMessage} · ${jobProgress}%`
    : typeof editorBuildError === "string" && editorBuildError
      ? editorBuildError
      : result
      ? `마지막 실행 완료 · ${result.provider_gaps?.determinate ? `데이터 빈칸 미처리 ${result.provider_gaps.unhandled_count}개 · 제외 확정 ${result.provider_gaps.approved_excluded_count}개` : "이 실행은 빈 봉 영향을 측정하지 않았어요"} · 수익률 ${formatPercent(result.net_profit_percent)} · ${strategyText(result.strategy_name)}${
          isLowConfidence ? " · ⚠ 신뢰 낮음" : ""
        }`
      : error
        ? `마지막 실행 오류: ${error}`
        : nextRequiredStepCopy;

  const scrollToSection = useCallback((target: HTMLDivElement | null) => {
    target?.scrollIntoView({ behavior: "smooth", block: "start" });
  }, []);

  const focusBacktestAnchor = useCallback(
    (anchor: string) => {
      if (anchor !== "backtest-results" && anchor !== "backtest-trades") return;
      switchWorkbenchTab(anchor === "backtest-trades" ? "trades" : "results");
      setResultCollapsed(false);
      window.requestAnimationFrame(() => {
        const target =
          anchor === "backtest-results"
            ? resultHeaderRef.current ?? resultSectionRef.current
            : anchor === "backtest-trades"
              ? tradesSectionRef.current
              : null;
        if (!target) return;
        target.scrollIntoView({ behavior: "auto", block: "start" });
        target.focus({ preventScroll: true });
        setHighlightedAnchor(anchor);
        if (anchorHighlightTimerRef.current !== null) {
          window.clearTimeout(anchorHighlightTimerRef.current);
        }
        anchorHighlightTimerRef.current = window.setTimeout(() => {
          setHighlightedAnchor(null);
          anchorHighlightTimerRef.current = null;
        }, 1200);
      });
    },
    [switchWorkbenchTab],
  );

  useEffect(() => {
    const fromLocation = () => focusBacktestAnchor(window.location.hash.slice(1));
    const fromNavigationEvent = (event: Event) => {
      const anchor = (event as CustomEvent<{ anchor?: string }>).detail?.anchor;
      if (anchor) focusBacktestAnchor(anchor);
    };
    fromLocation();
    window.addEventListener("hashchange", fromLocation);
    window.addEventListener("popstate", fromLocation);
    window.addEventListener("backtester:anchor-navigate", fromNavigationEvent);
    return () => {
      window.removeEventListener("hashchange", fromLocation);
      window.removeEventListener("popstate", fromLocation);
      window.removeEventListener("backtester:anchor-navigate", fromNavigationEvent);
      if (anchorHighlightTimerRef.current !== null) {
        window.clearTimeout(anchorHighlightTimerRef.current);
      }
    };
  }, [focusBacktestAnchor]);

  useEffect(() => {
    if (result && window.location.hash === "#backtest-results") {
      focusBacktestAnchor("backtest-results");
    }
  }, [focusBacktestAnchor, result]);

  const applyPeriodPreset = (months: number) => {
    const anchorText = endDate || dateInput(new Date());
    endDateEdited.current = true;
    if (!endDate) setEndDate(anchorText);
    setStartDate(shiftMonthsYmd(anchorText, -months));
  };

  const focusTradeOnChart = useCallback((trade: NonNullable<BacktestResult["trades"]>[number]) => {
    const from = trade.entry_time || trade.time;
    const to = trade.time;
    setFocusedTrade({
      from,
      to,
      symbol: trade.symbol,
      label: `${trade.symbol} ${trade.direction === "Buy" ? "매수" : "매도"} · ${from.slice(0, 10)} ~ ${to.slice(0, 10)}`,
    });
    setResultTab("signals");
    window.requestAnimationFrame(() => {
      document.getElementById("backtest-signal-preview")?.scrollIntoView({ behavior: "smooth", block: "center" });
    });
  }, []);

  const mobileRunBarRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const bar = mobileRunBarRef.current;
    const main = bar?.closest<HTMLElement>(".ds-backtester-main");
    if (!bar || !main) return;
    // Reserve the actual card height in the scroll viewport, also for wrapped errors.
    const resize = new ResizeObserver(() => {
      main.style.setProperty("--backtest-run-bar-height", `${bar.getBoundingClientRect().height}px`);
    });
    resize.observe(bar);
    return () => {
      resize.disconnect();
      main.style.removeProperty("--backtest-run-bar-height");
    };
  }, []);

  return (
    <div className="ds-backtest-workbench" data-market={market === "us" ? "us" : "kr"}>
      {/* 로딩 오버레이 */}
      {isRunning && (
        <div
          data-testid="backtest-loading-overlay"
          className="ds-backtest-loading-overlay"
          role="dialog"
          aria-modal="true"
          aria-label="백테스트 실행 상태"
        >
          <div className="ds-card ds-card--raised ds-backtest-loading-card">
            <div className="ds-backtest-spinner" aria-hidden="true" />
            <p data-testid="backtest-job-status-message" className="ds-prose-title">
              {jobStatusMessage}
            </p>
            <div className="ds-backtest-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={jobProgress}>
              <span style={{ width: `${jobProgress}%` }} />
            </div>
            <p className="ds-data-md ds-num">{jobProgress}% 완료</p>
            <p className="ds-caption">처음 실행 시 데이터 다운로드로 시간이 걸릴 수 있습니다.</p>
            {activeJobId && (
              <button type="button" data-testid="backtest-cancel-button" className="ds-btn ds-btn--secondary" disabled={cancelling} onClick={() => { void handleCancel(); }}>
                {cancelling ? "취소하는 중..." : "실행 취소"}
              </button>
            )}
          </div>
        </div>
      )}

      {backendDown && (
        <div className="ds-backtest-alert ds-backtest-alert--danger">
          <div className="ds-row ds-backtest-align-start">
            <AlertTriangle className="ds-icon ds-icon--md" />
            <div>
              <p className="ds-prose-sm"><strong>API 서버에 연결할 수 없습니다.</strong></p>
              <p className="ds-caption">백테스트 서버에 연결하지 못했습니다. 잠시 후 다시 시도해 주세요.</p>
            </div>
          </div>
        </div>
      )}

      <div className="ds-backtest-page-head se-bt-page-head">
        <div>
          <h1 className="ds-prose-h2">백테스트 · 전략 워크벤치</h1>
        </div>
        <div className="ds-backtest-page-meta">
          <span className={`ds-badge ${backendDown ? "ds-badge--muted" : "ds-backtest-status-success"}`}>
            <span className={`ds-dot ${backendDown ? "ds-dot--danger" : "ds-dot--live"}`} />
            {backendDown ? "서버 연결 필요" : "통합 워크벤치"}
          </span>
        </div>
      </div>

      {error && <div role="alert" data-testid="backtest-input-error" className="ds-backtest-alert ds-backtest-alert--danger ds-backtest-input-alert">{error}</div>}

      <div
        ref={settingsSectionRef}
        id="backtest-settings"
        tabIndex={-1}
        data-testid="backtest-run-bar"
        className="ds-card ds-backtest-sticky-run se-bt-runbar"
        aria-label="백테스트 실행 설정"
      >
        <div className="se-bt-runbar-row">
          <RunPopover
            id="strategy"
            dialogLabel="전략 선택"
            open={runPopover === "strategy"}
            onOpenChange={(next) => setRunPopover(next ? "strategy" : null)}
            label={<><span className="se-bt-runbar-key">전략</span><span className="se-bt-runbar-value">{importedYaml ? (handoffName || "업로드한 전략") : selectedStrategy?.name || "전략 선택"}</span></>}
          >
            {isLoading ? (
              <div className="ds-row"><Loader2 className="ds-icon ds-icon--sm ds-backtest-spin" /><span className="ds-caption">전략 목록을 불러오는 중입니다.</span></div>
            ) : (
              <label className="ds-field">
                <span className="ds-label">전략</span>
                <select
                  data-testid="backtest-strategy-select"
                  value={selectedId || ""}
                  onChange={(e) => {
                    const nextId = e.target.value;
                    if (nextId) {
                      workbenchStore.selectStrategy(nextId);
                    } else {
                      setSelectedId(null);
                      setParamOverrides({});
                      setParameterGridText("");
                      setImportedYaml(null);
                      setHandoffName("");
                    }
                  }}
                  className="ds-select"
                >
                  <option value="">전략을 선택하세요 ({allStrategies.length}개)</option>
                  {allStrategies.map((t) => <option key={t.id} value={t.id}>{t.name}</option>)}
                </select>
              </label>
            )}
            {importedYaml && (
              <div className="ds-backtest-alert ds-backtest-alert--warning ds-data-md">{handoffName || "업로드한 전략 파일을 사용합니다."}</div>
            )}
            {selectedStrategy && <p className="ds-caption">{selectedStrategy.description}</p>}
            {activeStrategySummary && (
              <p className="ds-caption se-strategy-oneline" data-testid="backtest-strategy-summary" title={activeStrategySummary}>{activeStrategySummary}</p>
            )}
            {activeYaml && (
              <div className="ds-card ds-stack ds-backtest-support-line">
                <p role="status" className="ds-caption">
                  {editorBuildError ? editorBuildError : !support ? "종목과 기간을 확인하면 실행 가능 여부를 확인합니다." : !support.document ? support.execution?.first_error?.message ?? "실행 가능 여부를 확인하지 못했습니다. 연결을 확인해 주세요." : !support.document.valid ? "전략 내용을 확인해 주세요." : support.execution?.status === "supported" ? "이 설정으로 백테스트할 수 있습니다." : support.execution?.status === "unsupported" ? "이 조건은 과거 데이터로 시험할 수 없습니다." : support.execution?.status === "needs_context" ? "종목·기간·실행 값을 입력해 주세요." : "실행 가능 여부를 확인하지 못했습니다. 연결을 확인해 주세요."}
                </p>
                <StrategyCheckDetails documentError={support?.document?.first_error} executionError={support?.execution?.first_error} />
              </div>
            )}
            <div className="ds-row ds-backtest-wrap">
              <button
                type="button"
                className="ds-link"
                onClick={() => {
                  setRunPopover(null);
                  switchWorkbenchTab("design");
                }}
              >
                전략 편집기에서 열기 ↗
              </button>
            </div>
            <div className="ds-backtest-yaml-import se-bt-yaml-import">
              <FileDropZone
                onFileSelect={handleImport}
                onImportReset={handleImportReset}
                isImportActive={Boolean(importedYaml)}
                className="ds-backtest-file-drop ds-backtest-file-drop--compact"
              />
              <span className="ds-backtest-yaml-import-label" aria-hidden="true">YAML 파일 불러오기</span>
            </div>
          </RunPopover>

          <RunPopover
            id="stock"
            dialogLabel="종목 선택"
            open={runPopover === "stock"}
            onOpenChange={(next) => setRunPopover(next ? "stock" : null)}
            label={<><span className="se-bt-runbar-key">종목</span><span className="se-bt-runbar-value">{selectedStocks.length > 0 ? `${symbolName(market, selectedStocks[0]) || selectedStocks[0]}${selectedStocks.length > 1 ? ` 외 ${selectedStocks.length - 1}` : ""}` : "종목 선택"}</span></>}
          >
            <div className="ds-grid-2">
              <div className="ds-field">
                <label className="ds-label" htmlFor="backtest-market">시장</label>
                <select
                  id="backtest-market"
                  value={market}
                  onChange={(event) => {
                    const next = event.target.value as "kr" | "us";
                    setSelectedStocks([]);
                    setMarket(next);
                    setBenchmarkTarget("auto");
                    setInitialCapital(DEFAULT_INITIAL_CAPITAL[next]);
                    endDateEdited.current = false;
                  }}
                  className="ds-select"
                >
                  <option value="kr">국내 주식</option>
                  <option value="us">미국 주식</option>
                </select>
              </div>
              {market === "kr" ? (
                <div className="ds-field">
                  <label className="ds-label" htmlFor="backtest-venue">거래소</label>
                  <select id="backtest-venue" value={venue} onChange={(e) => setVenue(e.target.value)} className="ds-select">
                    <option value="krx">KRX (정규장)</option>
                    <option value="nxt">NXT (넥스트레이드)</option>
                    <option value="unified">통합 (KRX+NXT)</option>
                  </select>
                </div>
              ) : (
                <div className="ds-field">
                  <label className="ds-label" htmlFor="backtest-us-session">{usMinuteInput ? "주문·진입 허용 시간대" : "미국 거래 시간대"} (미국 동부시간)</label>
                  <select
                    id="backtest-us-session"
                    value={usSession ?? ""}
                    onChange={(event) => {
                      const next = event.target.value as typeof usOrderWindow;
                      setUsOrderWindow(next);
                    }}
                    className="ds-select"
                  >
                    {usMinuteInput && <option value="">미지정</option>}
                    <option value="daytime">주간거래 (20:00~04:00)</option>
                    <option value="premarket">프리마켓 (04:00~09:30)</option>
                    <option value="regular">정규장 (09:30~16:00)</option>
                    <option value="after">애프터마켓 (16:00~20:00)</option>
                  </select>
                </div>
              )}
            </div>
            <div className="ds-backtest-stock-embed">
              <StockInput key={market} market={market} stocks={selectedStocks} onChange={setSelectedStocks} />
            </div>
            <details className="ds-backtest-screener-drawer">
              <summary>조건으로 종목 찾기 (스크리너)</summary>
              <ScreenerDrawer market={market} stocks={selectedStocks} onApply={setSelectedStocks} />
            </details>
          </RunPopover>

          <RunPopover
            id="period"
            align="right"
            dialogLabel="기간과 봉 주기"
            open={runPopover === "period"}
            onOpenChange={(next) => setRunPopover(next ? "period" : null)}
            label={<><span className="se-bt-runbar-key">기간</span><span className="se-bt-runbar-value">{INTERVAL_OPTIONS.find((option) => option.value === interval)?.label ?? interval} · {startDate ? `${startDate} ~ ${endDate || "자동"}` : "최근 6개월"}</span></>}
          >
            <div className="ds-field">
              <span className="ds-label">기간 프리셋</span>
              <div className="ds-row ds-backtest-wrap">
                {([["3개월", 3], ["6개월", 6], ["1년", 12], ["3년", 36]] as const).map(([label, months]) => (
                  <button key={label} type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => applyPeriodPreset(months)}>{label}</button>
                ))}
              </div>
            </div>
            <div className="ds-grid-2">
              <label className="ds-field">
                <span className="ds-label">시작일</span>
                <input type="date" aria-label="시작일" value={startDate} onChange={(e) => setStartDate(e.target.value)} className="ds-input" />
              </label>
              <label className="ds-field">
                <span className="ds-label">종료일</span>
                <input type="date" aria-label="종료일" value={endDate} onChange={(e) => { endDateEdited.current = true; setEndDate(e.target.value); }} data-testid="backtest-end-date" className="ds-input" />
              </label>
            </div>
            <p className="ds-hint" role="status">{endDateHint}</p>
            {startDate && endDate && startDate > endDate && <p role="alert" className="ds-hint ds-backtest-danger-text">시작일은 종료일보다 늦을 수 없습니다.</p>}
            <div className="ds-grid-2">
              <label className="ds-field" htmlFor="backtest-interval">
                <span className="ds-label">캔들 간격</span>
                <select id="backtest-interval" value={interval} onChange={(e) => setSelectedInterval(e.target.value)} className="ds-select">
                  {intervalSupport.options.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
                </select>
              </label>
              <label className="ds-field" htmlFor="backtest-benchmark-target">
                <span className="ds-label">비교 지수</span>
                <select id="backtest-benchmark-target" value={benchmarkTarget} onChange={(e) => setBenchmarkTarget(e.target.value)} className="ds-select">
                  <option value="auto">자동 (시장 기본)</option>
                  {market === "kr" ? (
                    <>
                      <option value="kospi">KOSPI</option>
                      <option value="kospi200">KOSPI 200</option>
                      <option value="kosdaq">KOSDAQ</option>
                    </>
                  ) : <option value="comp">NASDAQ Composite</option>}
                </select>
              </label>
            </div>
            <p className="ds-hint">{intervalSupport.hint}</p>
            <p className="ds-hint">
              {market === "us" ? "미국 분봉의 S&P 500 지수는 제공하지 않아 NASDAQ Composite를 직접 고를 때만 비교합니다." : "비교 곡선과 알파·베타 계산에 쓸 지수입니다. 거래소별 과거 봉 기준을 따릅니다."}
            </p>
          </RunPopover>

          <RunPopover
            id="settings"
            align="right"
            dialogLabel="매개변수와 비용 설정"
            open={runPopover === "settings"}
            onOpenChange={(next) => setRunPopover(next ? "settings" : null)}
            label={<><span className="se-bt-runbar-key">⚙ 매개변수·비용</span><span className="se-bt-runbar-value">{broker ? BROKER_OPTIONS.find((option) => option.id === broker)?.label ?? broker : "증권사 선택"}</span></>}
          >
            <div className="ds-field">
              <label className="ds-field">
                <span className="ds-label">초기 자본 ({market === "us" ? "USD" : "원"})</span>
                <input type="number" value={initialCapital} onChange={(e) => setInitialCapital(Number(e.target.value))} className="ds-input ds-num" />
              </label>
              <div className="ds-row ds-backtest-wrap">
                {(market === "us"
                  ? ([["1만 달러", 10_000], ["5만 달러", 50_000], ["10만 달러", 100_000]] as const)
                  : ([["1천만원", 10_000_000], ["5천만원", 50_000_000], ["1억원", 100_000_000]] as const)
                ).map(([label, value]) => (
                  <button key={label} type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setInitialCapital(value)}>{label}</button>
                ))}
              </div>
            </div>
            <div className="ds-field">
              <label className="ds-label">거래 비용 기준 증권사</label>
              <select aria-label="증권사" value={broker} onChange={(e) => setBroker(e.target.value)} className="ds-select" required>
                <option value="">선택</option>
                {BROKER_OPTIONS.map((option) => <option key={option.id} value={option.id}>{option.label}</option>)}
              </select>
            </div>
            {!broker && <p className="ds-hint ds-backtest-danger-text">실행 전에 거래 비용 기준(증권사)을 선택하세요.</p>}
            <p className="ds-caption">
              {broker ? `${BROKER_OPTIONS.find((option) => option.id === broker)?.label ?? broker} · ` : ""}
              기본 수수료 {commissionRate.trim() ? `${commissionRate}%` : "공식 기본 요율"} · {market === "kr" ? "법정 매도세 자동" : "매도 SEC·TAF 자동"} · 슬리피지 {slippage.trim() ? `${slippage}%` : "0%"}
            </p>
            <details className="ds-backtest-cost-details">
              <summary>우대 요율·슬리피지 직접 입력</summary>
              <div className="ds-stack">
                <div className="ds-grid-2">
                  <div className="ds-field">
                    <label className="ds-label">수수료 (%)</label>
                    <input type="number" min="0" step="0.001" value={commissionRate} placeholder="기본 요율" onChange={(e) => setCommissionRate(e.target.value)} className="ds-input ds-num" />
                  </div>
                  {market === "kr" ? (
                    <div className="ds-field">
                      <label className="ds-label">거래세 (%)</label>
                      <input type="number" min="0" step="0.01" value={taxRate} placeholder="기본 요율" onChange={(e) => setTaxRate(e.target.value)} className="ds-input ds-num" />
                    </div>
                  ) : null}
                </div>
                <div className="ds-field">
                  <label className="ds-label">슬리피지 (%)</label>
                  <input type="number" min="0" step="0.01" value={slippage} placeholder="0" onChange={(e) => setSlippage(e.target.value)} className="ds-input ds-num" />
                </div>
                <p className="ds-hint">
                  {market === "kr"
                    ? "수수료 빈칸은 선택한 증권사의 공식 기본 요율, 거래세 빈칸은 체결일의 법정 세율(ETF·ETN 없음)입니다. 우대 요율은 직접 입력하세요."
                    : "수수료 빈칸은 선택한 증권사의 공식 기본 요율입니다. 매도에는 체결일의 SEC·TAF 요율이 붙습니다. 우대 요율은 직접 입력하세요."}
                </p>
              </div>
            </details>
            {executionParams.length > 0 ? (
              <RuntimeParamInputs params={executionParams} values={paramOverrides} onChange={handleParamChange} />
            ) : !activeYaml && selectedStrategy?.params && Object.keys(selectedStrategy.params).length > 0 ? (
              <div className="ds-card ds-stack">
                <h3 className="ds-row ds-prose-title">
                  <Activity className="ds-icon ds-icon--sm ds-primary-icon" />
                  파라미터 설정
                </h3>
                <div className="ds-stack">
                  {Object.entries(selectedStrategy.params).map(([name, def]) => (
                    <ParamSlider
                      key={name}
                      name={name}
                      definition={def}
                      value={typeof paramOverrides[name] === "number" ? paramOverrides[name] as number : def.default}
                      onChange={(value) => handleParamChange(name, value)}
                    />
                  ))}
                </div>
              </div>
            ) : null}
            <details className="ds-card ds-stack ds-backtest-advanced-settings">
              <summary>고급 검증·체결·최적화 설정</summary>
              <div className="ds-stack">
                <div className="ds-field">
                  <span className="ds-label">설정값 탐색 · 워크포워드</span>
                  <OptimizationControls
                    params={importedYaml
                      ? yamlParamNames(importedYaml).map(name => ({ name, label: runtimeParamLabel({ name }) }))
                      : Object.entries(selectedStrategy?.params ?? {}).map(([name, definition]) => ({ name, label: runtimeParamLabel({ name, label: definition.label }) }))}
                    drafts={parameterGridDraft}
                    onDraftsChange={next => setParameterGridText(Object.keys(next).length ? JSON.stringify(next) : "")}
                    objective={optimizationObjective}
                    onObjectiveChange={setOptimizationObjective}
                    walk={walkForwardDraft}
                    onWalkChange={setWalkForwardDraft}
                  />
                </div>
                <div className="ds-grid-2">
                  <div className="ds-field">
                    <label className="ds-label" title="과최적화 검증을 위해 기간 후반부를 검증 전용으로 떼어 둡니다">과최적화 검증 · 후반 검증 구간 (%)</label>
                    <input type="number" min="5" max="90" value={oosFractionPct} onChange={(e) => setOosFractionPct(Number(e.target.value))} className="ds-input ds-num" />
                  </div>
                  <div className="ds-field">
                    <label className="ds-label" title="무작위 거래 순서 복원력 시뮬레이션 횟수">무작위 복원력 시뮬레이션 횟수</label>
                    <input type="number" min="0" max="100000" value={bootstrapSamples} onChange={(e) => setBootstrapSamples(Number(e.target.value))} className="ds-input ds-num" />
                  </div>
                  <div className="ds-field">
                    <label className="ds-label">결과 재현 기준값(시드)</label>
                    <input type="number" min="1" value={validationSeed} onChange={(e) => setValidationSeed(Number(e.target.value))} className="ds-input ds-num" />
                  </div>
                  <div className="ds-field">
                    <label className="ds-label">봉 거래량 참여 상한 (%)</label>
                    <input type="number" min="0.01" max="100" step="0.01" value={volumeParticipationPct} onChange={(e) => setVolumeParticipationPct(Number(e.target.value))} className="ds-input ds-num" />
                  </div>
                  <div className="ds-field ds-backtest-wide-field">
                    <label className="ds-label">거래 당시 상장 여부 확인</label>
                    <select value={membershipMode} onChange={(e) => setMembershipMode(e.target.value as "off" | "warn" | "strict")} className="ds-select">
                      <option value="warn">증거 부족 경고</option>
                      <option value="strict">기존 설정 호환 (경고)</option>
                      <option value="off">검증 끄기</option>
                    </select>
                  </div>
                  <div className="ds-field ds-backtest-wide-field">
                    <label className="ds-label" htmlFor="backtest-fill-model">체결 모델</label>
                    <select id="backtest-fill-model" value={fillModel} onChange={(e) => setFillModel(restoreFillModel(e.target.value))} className="ds-select">
                      {FILL_MODEL_OPTIONS.map((option) => (
                        <option key={option.value} value={option.value} disabled={!!option.disabledReason}>
                          {option.label}{option.disabledReason ? ` — ${option.disabledReason}` : ""}
                        </option>
                      ))}
                    </select>
                    <p className="ds-hint">{FILL_MODEL_OPTIONS.find((option) => option.value === fillModel)?.hint}</p>
                    {routesToRust(fillModel, activeYaml) ? (
                      <span className="ds-badge ds-badge--muted" data-testid="backtest-rust-routing-notice">{FILL_MODEL_RUST_ROUTING_NOTICE}</span>
                    ) : null}
                  </div>
                  <div className="ds-field ds-backtest-wide-field">
                    <label className="ds-label">다종목 자본배분</label>
                    <select value={portfolioAllocation} onChange={(e) => setPortfolioAllocation(e.target.value as PortfolioAllocation)} className="ds-select">
                      {PORTFOLIO_ALLOCATION_OPTIONS.map((option) => (
                        <option key={option.value} value={option.value}>{option.label}</option>
                      ))}
                    </select>
                    <p className="ds-hint">{PORTFOLIO_ALLOCATION_OPTIONS.find((option) => option.value === portfolioAllocation)?.hint}</p>
                  </div>
                  {portfolioAllocation === "dynamic_universe" ? (
                    <div className="ds-field ds-backtest-wide-field">
                      <DynamicUniverseSettings draft={dynamicUniverseDraft} onChange={setDynamicUniverseDraft} candidateCount={selectedStocks.length} />
                    </div>
                  ) : null}
                  {portfolioAllocation === "equal_rebalance" ? (
                    <div className="ds-field">
                      <label className="ds-label">리밸런싱 봉 간격</label>
                      <input type="number" min="1" value={rebalanceEveryBars} onChange={(e) => setRebalanceEveryBars(Math.max(1, Number(e.target.value)))} className="ds-input ds-num" />
                    </div>
                  ) : null}
                </div>
                <p className="ds-hint">훈련·검증 구간을 나누어 기록합니다. 같은 기준값으로 거래 순서를 재추출합니다. 주문 수량은 설정한 봉 거래량 비율을 넘지 않습니다.</p>
              </div>
            </details>
            <div className="ds-caption ds-backtest-gap-line" role="status">{gapPreview} <Link className="ds-link" href="/provider-bad-rows">잘못된 봉 처리</Link></div>
          </RunPopover>

          <RecentBacktests
            currentRun={result?.run_id}
            busy={isRunning}
            open={runPopover === "history"}
            onOpenChange={(next) => setRunPopover(next ? "history" : null)}
            onOpen={jobId => {
              pendingRunUrlJobIdRef.current = jobId;
              pendingResultScrollRef.current = true;
              void resolveBacktestJob(jobId, { restoring: true });
            }}
          />

          <button
            data-testid="backtest-run-button"
            onClick={handleRun}
            disabled={!canRun || isRunning}
            className="ds-btn ds-btn--primary ds-btn--sm se-bt-run-button"
          >
            {isRunning ? (
              <>
                <Loader2 className="ds-icon ds-icon--md ds-backtest-spin" />
                실행 중...
              </>
            ) : (
              <>
                <Play className="ds-icon ds-icon--md" />
                실행
              </>
            )}
          </button>
        </div>

        <div data-testid="backtest-desktop-run-feedback" className="ds-row ds-backtest-wrap ds-backtest-desktop-run-feedback se-bt-feedback">
          <p role="status" title={runStatusCopy} className={cn("ds-caption ds-backtest-grow ds-backtest-min-width", error && !isRunning && "ds-backtest-danger-text")}>
            {error && !isRunning && <span aria-hidden="true">⚠ </span>}
            {runStatusCopy}
          </p>
          <button
            type="button"
            disabled={isRunning || (!result && !error)}
            onClick={() => focusBacktestAnchor("backtest-results")}
            className="ds-btn ds-btn--secondary ds-btn--sm"
          >
            {resultActionLabel}
          </button>
        </div>
      </div>

      <div className="sfe-workbench-tabs" role="tablist" aria-label="워크벤치 영역">
        <button
          type="button"
          role="tab"
          aria-selected={workbenchTab === "design"}
          className={`sfe-workbench-tab${workbenchTab === "design" ? " is-active" : ""}`}
          onClick={() => switchWorkbenchTab("design")}
          data-testid="workbench-tab-design"
        >
          전략 설계 + 실시간 타점
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={workbenchTab === "results"}
          className={`sfe-workbench-tab${workbenchTab === "results" ? " is-active" : ""}`}
          onClick={() => switchWorkbenchTab("results")}
          data-testid="workbench-tab-results"
        >
          성과 요약 · 수익률 곡선{result ? ` (${formatPercent(result.net_profit_percent)})` : ""}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={workbenchTab === "trades"}
          className={`sfe-workbench-tab${workbenchTab === "trades" ? " is-active" : ""}`}
          onClick={() => switchWorkbenchTab("trades")}
          data-testid="workbench-tab-trades"
        >
          전체 거래 내역{result ? ` (${result.trades_count}건)` : ""}
        </button>
      </div>

      <section hidden={workbenchTab !== "design"} aria-label="전략 설계">
        <StrategyEditor
          selectedStrategyId={hostSelection.id}
          selectionRequestKey={hostSelection.key}
          deletedStrategyEvent={workbenchSync.deletedStrategyEvent}
          newStrategyRequestKey={workbenchSync.newStrategyRequestKey}
          onDeletedStrategyEventHandled={workbenchStore.consumeDeletedStrategyEvent}
          onNewStrategyRequestHandled={workbenchStore.consumeNewStrategyRequest}
          externalOpenRequest={editorExternalOpen}
          strategyOpenRequest={editorStrategyOpenRequest}
          previewContext={{
            market: market === "us" ? "us" : "kr",
            symbol: selectedStocks[0] || (market === "us" ? "AAPL" : "005930"),
            venue,
            usSession,
            startDate,
            endDate,
          }}
          onActiveStrategyChange={handleEditorStrategyChange}
          extraToolbarActions={
            <button
              type="button"
              className="ds-btn ds-btn--primary ds-btn--sm"
              disabled={!canRun || isRunning}
              onClick={() => {
                setWorkbenchTab("results");
                void handleRun();
              }}
            >
              <Play className="ds-icon ds-icon--sm" size={14} /> 백테스트 실행
            </button>
          }
        />
      </section>

      <div className="ds-backtest-grid se-bt-main-grid" hidden={workbenchTab === "design"}>
        <div
          ref={resultSectionRef}
          id="backtest-results"
          data-market={result ? (result.assumptions?.market === "us" ? "us" : "kr") : undefined}
          tabIndex={-1}
          aria-label="백테스트 성과 분석"
          className={cn(
            "ds-stack ds-backtest-results se-bt-result-stage",
            highlightedAnchor === "backtest-results" && !result && "ds-backtest-anchor-highlight",
          )}
        >
          <div hidden={workbenchTab !== "results"} className="ds-stack">
          {restoreStrategyWarning && (
            <div role="alert" data-testid="backtest-restore-strategy-warning" className="ds-backtest-alert ds-backtest-alert--warning">
              <div className="ds-row ds-backtest-align-start">
                <AlertTriangle className="ds-icon ds-icon--md" />
                <div className="ds-stack ds-backtest-grow">
                  <p className="ds-prose-sm"><strong>{restoreStrategyWarning}</strong></p>
                </div>
              </div>
            </div>
          )}
          {error && (
            <div role="alert" data-testid="backtest-error-card" className="ds-backtest-alert ds-backtest-alert--danger">
              <div className="ds-row ds-backtest-align-start">
                <AlertTriangle className="ds-icon ds-icon--md" />
                <div className="ds-stack ds-backtest-grow">
                  <p className="ds-prose-sm"><strong>{error}</strong></p>
                  <p className="ds-data-md">종목·기간·전략 설정을 확인한 뒤 다시 시도해 주세요. 연결 오류가 계속되면 관리자에게 문의해 주세요.</p>
                </div>
              </div>
            </div>
          )}

          {result && resultCollapsed ? (
            <button type="button" className="ds-btn ds-btn--secondary" onClick={() => setResultCollapsed(false)}>
              이전 실행 결과 보기 · {strategyText(result.strategy_name)}
            </button>
          ) : result ? (
            <>
              <div
                ref={resultHeaderRef}
                tabIndex={-1}
                data-testid="backtest-result-header"
                className={cn(
                  "ds-card ds-card--sunken ds-backtest-result-head se-bt-result-head",
                  highlightedAnchor === "backtest-results" && "ds-backtest-anchor-highlight",
                )}
              >
                <div className="ds-row ds-backtest-wrap ds-data-lg">
                  <span className="ds-prose-title">{strategyText(result.strategy_name)}</span>
                  {isLowConfidence && (
                    <span className="ds-badge ds-badge--warning" data-testid="backtest-result-low-confidence">⚠ 신뢰 낮음</span>
                  )}
                  <span className="ds-caption">기간 {result.start_date} ~ {result.end_date}</span>
                  <span className="ds-caption">간격 {INTERVAL_OPTIONS.find((option) => option.value === result.interval)?.label ?? result.interval}</span>
                  {restoredWithoutInputs && (
                    <span className="ds-caption">
                      {activeUnlinkedKind === "fetch_failed"
                        ? "이전 결과: 전략 원문을 열지 못해 실행 설정은 복원하지 않았습니다. 현재 편집기 전략을 유지합니다."
                        : activeUnlinkedKind === "missing"
                          ? "이전 결과: 기록된 기간·비용만 복원했습니다. 전략 정보가 없어 현재 편집기 전략을 유지합니다."
                          : "이전 결과: 기록된 전략·기간·비용만 복원했습니다. 미기록 세부 입력은 실행 전 확인하세요."}
                    </span>
                  )}
                </div>
              </div>

              {isLowConfidence ? (
                <div className="ds-backtest-alert ds-backtest-alert--danger ds-stack">
                  <div className="ds-prose-sm">
                    <strong>신뢰 낮음 — 데이터 문제로 이 결과의 수익률을 그대로 신뢰할 수 없습니다.</strong>
                  </div>
                  <ul className="ds-backtest-list ds-data-md">
                    {result.data_warnings && result.data_warnings.map((warning) => {
                      const friendly = ({
                        us_identity_provisional_unverified: "미국 종목 상장·식별 이력이 임시 추정 상태여서 생존 편향이나 구간 오차가 있을 수 있습니다.",
                        us_ticker_lifecycle_clipped: "미국 종목 상장·상폐 이력이 조회 기간 밖으로 잘려 생존 편향이나 구간 오차가 있을 수 있습니다.",
                        us_historical_ticker_lifecycle_selected: "미국 종목의 과거 티커 이력을 기준으로 계산해 상장·상폐 시점에 차이가 있을 수 있습니다.",
                        us_ticker_delisted_before_end_date: "미국 종목이 조회 기간 중 상장폐지되어 이후 구간 자료가 없을 수 있습니다.",
                      } as Record<string, string>)[warning];
                      if (friendly) return <li key={warning}>{friendly}</li>;
                      if (/준비 자료 부족|(?:^|\s)self\s+\S+/.test(warning)) {
                        const needed = parsePrerollRequiredBars(warning);
                        const span = parsePrerollSpan(warning);
                        return <li key={warning}>{`지표 계산에 필요한 앞쪽 데이터 ${needed !== null && needed > 0 ? `${needed}일치` : "일부"}가 없어요${span ? ` (${span.from} ~ ${span.to})` : ""}`}</li>;
                      }
                      return <li key={warning}>{warning}</li>;
                    })}
                    {!result.data_warnings?.length && <li>구성 이력 읽기 실패</li>}
                  </ul>
                </div>
              ) : null}

              <section
                className={`ds-card ds-stack se-verdict-card se-verdict-card--${verdictSummary.tone}`}
                aria-label="한 줄 성과 판정"
                data-testid="backtest-executive-verdict"
                data-tone={verdictSummary.tone}
              >
                <div className="ds-row ds-backtest-between ds-backtest-wrap ds-backtest-align-start">
                  <div className="ds-backtest-min-width">
                    <span className="ds-eyebrow">성과 요약</span>
                    <p className="ds-prose-title se-verdict-headline" data-testid="backtest-verdict-headline">{verdictSummary.headline}</p>
                  </div>
                </div>
                <p className="ds-prose-sm se-verdict-detail" data-testid="backtest-verdict-detail">{verdictSummary.detail}</p>
                {verdictSummary.isZeroTrade && (
                  <div className="ds-backtest-alert ds-backtest-alert--warning ds-stack se-zero-trade" data-testid="backtest-zero-trade-diagnosis">
                    <strong>가능성이 높은 원인부터</strong>
                    <ol className="ds-backtest-list se-zero-causes">
                      {(verdictSummary.zeroTradeCauses ?? []).map((cause) => (
                        <li key={`${cause.rank}-${cause.kind}`} className="se-zero-cause" data-cause-kind={cause.kind}>
                          <span className="se-zero-rank" aria-hidden="true">{cause.rank}</span>
                          <div className="se-zero-body">
                            <strong>{cause.rank}. {cause.title}</strong>
                            <p>{cause.description}</p>
                            <div className="ds-row ds-backtest-wrap">
                              {cause.kind === "warmup_shortage" && cause.suggestedStartDate && (
                                <button
                                  type="button"
                                  className="ds-btn ds-btn--secondary ds-btn--sm"
                                  onClick={() => {
                                    if (cause.suggestedStartDate === startDate) {
                                      void handleRun();
                                    } else {
                                      pendingRerunRef.current = true;
                                      setStartDate(cause.suggestedStartDate!);
                                    }
                                  }}
                                >
                                  기간을 데이터에 맞춰 다시 실행
                                </button>
                              )}
                              {cause.kind === "warmup_shortage" && (
                                <Link
                                  className="ds-link"
                                  href={`/markets/candle-reimport?${new URLSearchParams({ symbol: cause.symbol ?? selectedStocks[0] ?? "", market: cause.market ?? market }).toString()}`}
                                >
                                  과거 데이터 받기
                                </Link>
                              )}
                              {cause.kind === "risk_pct_without_stop_loss" && (
                                <button
                                  type="button"
                                  className="ds-btn ds-btn--secondary ds-btn--sm"
                                  onClick={() => switchWorkbenchTab("design")}
                                >
                                  전략 만들기에서 손절 켜기
                                </button>
                              )}
                              {cause.kind === "minute_data_missing" && (
                                <Link className="ds-btn ds-btn--secondary ds-btn--sm" href="/markets">
                                  내 수집 종목 확인
                                </Link>
                              )}
                              {cause.kind === "no_signal_match" && relaxSuggestion && !isResultStrategyUnlinked && (
                                <button
                                  type="button"
                                  className="ds-btn ds-btn--secondary ds-btn--sm"
                                  onClick={() => {
                                    if (paramOverrides[relaxSuggestion.name] === relaxSuggestion.next) {
                                      void handleRun();
                                    } else {
                                      pendingRerunRef.current = true;
                                      setParamOverrides((previous) => ({ ...previous, [relaxSuggestion.name]: relaxSuggestion.next }));
                                    }
                                  }}
                                >
                                  {relaxSuggestion.text}
                                </button>
                              )}
                              {cause.kind === "no_signal_match" && (
                                <button
                                  type="button"
                                  className="ds-btn ds-btn--secondary ds-btn--sm"
                                  onClick={() => {
                                    setResultTab("signals");
                                    window.requestAnimationFrame(() => {
                                      document.getElementById("backtest-signal-preview")?.scrollIntoView({ behavior: "smooth", block: "center" });
                                    });
                                  }}
                                >
                                  타점 차트에서 보기
                                </button>
                              )}
                            </div>
                          </div>
                        </li>
                      ))}
                    </ol>
                  </div>
                )}
              </section>

              <section className="ds-card se-bt-kpi-strip" data-testid="backtest-kpi-grid" aria-label="핵심 성과 지표">
                <div className="se-bt-kpi-item">
                  <span className="se-bt-kpi-label">수익률</span>
                  <strong className={cn("se-bt-kpi-value ds-num", result.net_profit >= 0 ? "ds-up" : "ds-down")}>{formatPercent(result.net_profit_percent)}</strong>
                  <span className="ds-caption ds-num">{formatCurrency(result.net_profit)}</span>
                </div>
                <div className="se-bt-kpi-item">
                  <span className="se-bt-kpi-label">시장 대비</span>
                  <strong className={cn("se-bt-kpi-value ds-num", verdictSummary.excessReturnPct === null ? undefined : verdictSummary.excessReturnPct >= 0 ? "ds-up" : "ds-down")}>
                    {verdictSummary.excessReturnPct === null ? "-" : `${verdictSummary.excessReturnPct > 0 ? "+" : ""}${fixed(verdictSummary.excessReturnPct, 2)}%p`}
                  </strong>
                  <span className="ds-caption ds-num">
                    {resultBenchmark && verdictSummary.benchmarkReturnPct !== null
                      ? `${resultBenchmark.label} ${formatPercent(verdictSummary.benchmarkReturnPct, false)}`
                      : intradayNoBenchmark ? "분봉 벤치마크 없음" : resultBenchmark?.label ?? "비교 지수 미제공"}
                  </span>
                </div>
                <div className="se-bt-kpi-item">
                  <span className="se-bt-kpi-label">최대 낙폭</span>
                  <strong className="se-bt-kpi-value ds-num ds-down">{formatPercent(-Math.abs(result.metrics.basic.max_drawdown))}</strong>
                  <span className="ds-caption">고점 대비 최대 하락</span>
                </div>
                <div className="se-bt-kpi-item">
                  <span className="se-bt-kpi-label">거래 횟수·승률</span>
                  <strong className="se-bt-kpi-value ds-num">{result.trades_count.toLocaleString("ko-KR")}회 · {formatPercent(result.metrics.trading.win_rate, false)}</strong>
                  <span className="ds-caption">체결 거래와 승률</span>
                </div>
                <div className="se-bt-kpi-actions">
                  <button type="button" className="ds-btn ds-btn--sm ds-btn--secondary" onClick={() => void handleFactsheetDownload()}>
                    <Download className="ds-icon ds-icon--sm" /> PDF
                  </button>
                  <button
                    type="button"
                    className="ds-btn ds-btn--sm ds-btn--secondary se-bt-more-btn"
                    aria-label="결과 더보기"
                    onClick={() => document.querySelector<HTMLElement>('[data-testid="backtest-advanced-analysis"]')?.scrollIntoView({ behavior: "smooth", block: "start" })}
                  >
                    ⋯
                  </button>
                </div>
              </section>

              <div className="ds-card ds-stack se-result-tabs-card se-bt-chart-card">
                <div className="se-bt-underline-tabs" role="tablist" aria-label="결과 차트">
                  <button type="button" role="tab" aria-selected={resultTab === "signals"} aria-controls="se-bt-panel-signals" className={`se-bt-tab${resultTab === "signals" ? " is-active" : ""}`} onClick={() => setResultTab("signals")}>
                    타점 차트
                  </button>
                  <button type="button" role="tab" aria-selected={resultTab === "equity"} aria-controls="se-bt-panel-equity" className={`se-bt-tab${resultTab === "equity" ? " is-active" : ""}`} onClick={() => setResultTab("equity")}>
                    자산 곡선
                  </button>
                  <button type="button" role="tab" aria-selected={resultTab === "monthly"} aria-controls="se-bt-panel-monthly" className={`se-bt-tab${resultTab === "monthly" ? " is-active" : ""}`} onClick={() => setResultTab("monthly")}>
                    월별 수익률
                  </button>
                </div>

                <div role="tabpanel" id="se-bt-panel-equity" hidden={resultTab !== "equity"} className="ds-stack se-bt-chart-stage">
                  {workbenchTab === "results" && resultTab === "equity" && chartData.length > 0 && (
                    <EquityChart
                      key={result.run_id}
                      chartData={chartData}
                      tradeMarkers={tradeMarkers}
                      initialCapital={result.initial_capital}
                      currency={resultDisplay.currency}
                      benchmarkLabel={resultBenchmark?.label}
                      yAxisDomain={yAxisDomain}
                      symbolSeries={symbolSeries}
                      market={result.assumptions?.market}
                      windowRange={equityWindowRange}
                      onWindowRangeChange={setEquityWindowRange}
                    />
                  )}
                </div>

                <div role="tabpanel" id="se-bt-panel-signals" hidden={resultTab !== "signals"} className="ds-stack se-bt-chart-stage">
                  {isResultStrategyUnlinked && (
                    <p className="ds-caption">이전 실행의 전략 원문이 없어 현재 편집기에 열린 전략 기준으로 타점을 미리 봅니다.</p>
                  )}
                  {resultTab === "signals" && activeYaml && (
                    <div className="ds-card ds-backtest-signal-card" data-testid="backtest-signal-preview" id="backtest-signal-preview">
                      <SignalPreviewPanel
                        key={`${result.run_id ?? ""}:${market}:${selectedStocks[0] ?? ""}:${interval}:${startDate}:${endDate}`}
                        yaml={activeYaml}
                        symbols={selectedStocks}
                        initial={{ market, symbol: selectedStocks[0], timeframe: interval, startDate, endDate, venue: resolveBacktestVenue(market, venue), session: resolveBacktestSession(market, venue, usSession) }}
                        autoRun={resultTab === "signals"}
                        focusRange={focusedTrade}
                      />
                    </div>
                  )}
                  <p className="ds-caption">거래 내역 표에서 매수·매도 행을 클릭하면 해당 거래의 진입~청산 구간으로 차트가 자동 확대됩니다.</p>
                </div>

                <div role="tabpanel" id="se-bt-panel-monthly" hidden={resultTab !== "monthly"} className="ds-stack se-bt-chart-stage se-bt-chart-stage--compact">
                  <MonthlyReturnsHeatmap monthly={result.monthly_returns} yearly={result.yearly_returns} />
                  <RebalanceHistoryTable events={result.rebalance_events} symbolName={code => symbolName(result.assumptions?.market ?? "kr", code)} />
                  <OpenPositionsTable positions={result.open_positions} market={resultMarket(result)} symbolName={code => symbolName(result.assumptions?.market ?? "kr", code)} />
                </div>
              </div>

              <details className="ds-card ds-stack ds-backtest-execution-details" onToggle={(event) => setExecutionDetailsOpen(event.currentTarget.open)}>
                <summary>실행 조건 자세히</summary>
                {executionDetailsOpen && (
                  <div className="ds-stack se-bt-execution-body">
                    <p className="ds-caption">실행 번호 {result.run_id}</p>
                    <div className="ds-row ds-backtest-wrap">
                      <span className="ds-badge ds-badge--muted">
                        {result.assumptions
                          ? result.assumptions.input_minute_mode
                            ? `미국 주식 · ${US_CHRONOLOGICAL_MINUTE_LABEL} · 주문·진입 허용 시간대 ${result.assumptions.order_window ? sessionLabel(result.assumptions.order_window) : "미지정"}`
                            : `${result.assumptions.market === "us" ? "미국 주식" : "국내 주식"} · ${sessionLabel(result.assumptions.session)}`
                          : "시장·거래 시간대 미기록"}
                      </span>
                      {result.assumptions ? <span className="ds-badge ds-badge--muted">{formatAppliedCosts(result.assumptions)}</span> : null}
                      {fillModelResultLabel(result.assumptions?.fill_model) ? (
                        <span className="ds-badge ds-badge--muted" data-testid="backtest-result-fill-model">{fillModelResultLabel(result.assumptions?.fill_model)}</span>
                      ) : null}
                      {portfolioAllocationResultLabel(result.assumptions?.portfolio_allocation) ? (
                        <span className="ds-badge ds-badge--muted" data-testid="backtest-result-portfolio-allocation">{portfolioAllocationResultLabel(result.assumptions?.portfolio_allocation)}</span>
                      ) : null}
                    </div>
                    {portfolioRiskSummaryRows(result.portfolio_risk_summary) ? (
                      <div className="ds-stack" data-testid="backtest-portfolio-risk-summary">
                        <strong className="ds-label">포트폴리오 위험 한도 발동 요약</strong>
                        <div className="ds-row ds-backtest-wrap">
                          {portfolioRiskSummaryRows(result.portfolio_risk_summary)?.map((row) => (
                            <span key={row.key} className={cn("ds-badge", row.count > 0 ? "ds-badge--solid" : "ds-badge--muted")} data-testid={`backtest-portfolio-risk-${row.key}`}>
                              {row.label} {row.count.toLocaleString("ko-KR")}회
                            </span>
                          ))}
                        </div>
                        <p className="ds-hint">한도가 발동해도 신규 진입만 막고 보유 종목의 청산은 허용합니다.</p>
                      </div>
                    ) : null}
                    <div className="ds-backtest-alert" role="status">
                      {result.provider_gaps?.schema_version === 1 && result.provider_gaps.determinate ? (
                        <>
                          {providerGapMessages(result.provider_gaps).map(message => <p key={message}>{message}</p>)}
                          <p>실행 시점 기준</p>
                          {result.provider_gaps.items.map(g => (
                            <Link className="ds-link" key={[g.market, g.venue, g.session, g.symbol, g.period, g.bucket].join(":")}
                              href={`/provider-bad-rows?${new URLSearchParams({ market: g.market, venue: g.venue, session: g.session, symbol: g.symbol, period: g.period, ...(g.warmup ? {} : { date_from: result.start_date, date_to: result.end_date }) })}`}>
                              {g.symbol} {g.period} {g.bucket} {g.warmup ? "워밍업" : ""} · 오류 관리
                            </Link>
                          ))}
                        </>
                      ) : <p>이 실행은 빈 봉 영향을 측정하지 않았어요</p>}
                    </div>
                    {result.preroll_diagnostics?.some(item => item.shortfall_bars > 0) && (
                      <div className="ds-stack" aria-label="준비 자료 부족">
                        <strong className="ds-label">지표 계산 준비 자료</strong>
                        <ul className="ds-backtest-list ds-data-md">
                          {result.preroll_diagnostics.filter(item => item.shortfall_bars > 0).map((item, index) => (
                            <li key={`${item.market}:${item.symbol}:${item.timeframe}:${item.session}:${item.target}:${index}`}>{humanizePrerollDiagnostic(item)}</li>
                          ))}
                        </ul>
                      </div>
                    )}
                  </div>
                )}
              </details>

              {result.validation ? (
                <details className="ds-card ds-stack">
                  <summary>구간 분리·거래 순서 검증</summary>
                  {result.validation.rolling_oos ? <p className="ds-data-sm">확장형 {result.validation.rolling_oos.fold_count}회 분할 · 최초 훈련 {result.validation.rolling_oos.train_start}~{result.validation.rolling_oos.train_end}: {formatPercent(result.validation.rolling_oos.train_return_pct)} · 검증 구간 누적 성과 {formatPercent(result.validation.rolling_oos.aggregate_oos_return_pct)} · {boundaryTimezoneLabel(result.validation.rolling_oos.boundary_timezone)}<span className="ds-caption" style={{ display: "block" }}>현재 설정을 검증한 결과입니다. 최적 설정 선택은 설정값 탐색을 실행한 경우에만 표시합니다.</span></p> : null}
                  {result.validation.bootstrap ? <p className="ds-data-sm">재현 기준 {result.validation.seed} · {result.validation.bootstrap.samples.toLocaleString()}회 · 손익 하위 5% / 중앙값 / 상위 5% {formatCurrency(result.validation.bootstrap.p05_profit)} / {formatCurrency(result.validation.bootstrap.median_profit)} / {formatCurrency(result.validation.bootstrap.p95_profit)} · 파산확률 {formatPercent(result.validation.bootstrap.ruin_probability_pct)}</p> : null}
                </details>
              ) : null}

              {result.walk_forward ? (
                <WalkForwardTable
                  summary={result.walk_forward}
                  paramLabel={name => resolveGridParamLabel(allStrategies, result.strategy_id ?? selectedId, strategyText(result.strategy_name), name)}
                />
              ) : null}

              {result.grid_search ? (
                <details className="ds-card ds-stack">
                  <summary>최적 설정 탐색 결과</summary>
                  <p className="ds-data-sm">
                    {result.grid_search.candidate_count}개 후보 · 훈련 구간만으로 후보 #{result.grid_search.selected_candidate} 선택 · 병렬 {result.grid_search.max_parallelism}
                  </p>
                  <p className="ds-caption">
                    선택 설정 {Object.entries(result.grid_search.selected_params).map(([name, value]) => `${resolveGridParamLabel(allStrategies, result.strategy_id ?? selectedId, strategyText(result.strategy_name), name)}: ${value}`).join(" · ")} · 검증 구간은 설정 선택에 사용하지 않았습니다.
                  </p>
                </details>
              ) : null}

              {/* 상세 퀀트·위험 분석 & 다른 실행과 비교 */}
              <details className="ds-card ds-stack ds-backtest-advanced-analysis" data-testid="backtest-advanced-analysis">
                <summary>상세 퀀트·위험 분석 &amp; 다른 실행과 비교 펼치기</summary>
                <p className="ds-caption">각 지표 위에 마우스를 올리면 한국어 설명을 확인할 수 있습니다. 확률적 샤프·알파·베타처럼 학술 지표는 아래에 모아 두었습니다.</p>
                <div data-testid="backtest-report-panel" className="ds-card ds-stack ds-backtest-report-panel">
                  <div className="ds-card-head">
                    <div>
                      <strong>동일 조건 성과 비교</strong>
                      <p className="ds-caption">
                        종목·기간·시장·시간대·비용·체결·상장 여부 조건이 모두 같은 결과를 비교합니다.
                      </p>
                    </div>
                  </div>
                  <div className="ds-row ds-backtest-wrap">
                    <label className="ds-field ds-backtest-compare-select">
                      <span className="ds-label">최근 실행에서 선택</span>
                      <select
                        className="ds-select"
                        aria-label="최근 실행 선택"
                        value={recentJobs.some((job) => job.job_id === compareJobId) ? compareJobId : ""}
                        onChange={(event) => { setCompareJobId(event.target.value); setComparison(null); setComparisonError(null); }}
                      >
                        <option value="">비교할 최근 실행 선택</option>
                        {recentJobs.filter((job) => job.job_id !== result.run_id).map((job) => (
                          <option key={job.job_id} value={job.job_id}>
                            {job.strategy_name || "백테스트"} · {job.symbols.join(", ")} · {job.start_date}~{job.end_date} ({job.job_id})
                          </option>
                        ))}
                      </select>
                    </label>
                    <button
                      type="button"
                      className="ds-btn ds-btn--sm ds-btn--utility"
                      disabled={!compareJobId.trim() || comparisonLoading}
                      onClick={() => void handleCompare()}
                    >
                      {comparisonLoading ? "비교 중" : "동일 조건 확인 후 비교"}
                    </button>
                  </div>
                  <details className="ds-backtest-compare-manual">
                    <summary>또는 실행 번호 직접 입력</summary>
                    <input
                      className="ds-input"
                      style={{ maxWidth: 360 }}
                      value={compareJobId}
                      onChange={(event) => { setCompareJobId(event.target.value); setComparison(null); setComparisonError(null); }}
                      aria-label="비교할 백테스트 실행 번호"
                      placeholder="비교할 실행 번호"
                    />
                  </details>
                  {comparisonError ? <p className="ds-caption ds-down">{comparisonError}</p> : null}
                  {comparison ? (
                    <div className="ds-grid-4">
                      <MetricComparison label="수익률 차이" value={formatPercent(comparison.net_profit_percent_delta)} />
                      <MetricComparison label="최대 낙폭 차이" value={formatPercent(comparison.max_drawdown_pct_delta)} />
                      <MetricComparison label="샤프 비율 차이" value={fixed(comparison.sharpe_delta, 2)} />
                      <MetricComparison label="거래 횟수 차이" value={comparison.trade_count_delta.toLocaleString()} />
                    </div>
                  ) : null}
                </div>

                <div className="ds-backtest-metrics-grid ds-grid-3">
                  <MetricsGroup
                    title="위험 대비 성과"
                    icon={Shield}
                    metrics={[
                      {
                        label: "샤프 비율",
                        value: fixed(result.metrics.risk.sharpe_ratio, 2),
                        highlight: true,
                        title: "변동성 1단위당 초과수익. 높을수록 위험 대비 수익이 좋습니다.",
                      },
                      {
                        label: "소르티노 비율",
                        value: fixed(result.metrics.risk.sortino_ratio, 2),
                        title: "하락 변동성만 기준으로 나눈 위험 대비 수익입니다.",
                      },
                      {
                        label: "칼마 비율",
                        value: fixed(result.metrics.risk.calmar_ratio, 2),
                        title: "연수익률을 최대 낙폭으로 나눈 값입니다.",
                      },
                      {
                        label: "확률적 샤프",
                        value: `${fixed(result.metrics.risk.probabilistic_sharpe, 3)}%`,
                        title: "관측 샤프 비율이 우연이 아니라 실제로 0보다 크다고 볼 확률입니다.",
                      },
                    ]}
                  />
                  <MetricsGroup
                    title="시장 민감도"
                    badge={intradayNoBenchmark ? "분봉 벤치마크 없음" : usesRequestWindow ? "요청 구간 기준" : "수익률 집계 기간 기준"}
                    icon={Activity}
                    metrics={[
                      {
                        label: "알파",
                        value: benchmarkMetric(result.metrics.greeks.alpha, 4),
                        title: "시장 움직임을 제외한 전략 고유의 초과 수익입니다.",
                      },
                      {
                        label: "베타",
                        value: benchmarkMetric(result.metrics.greeks.beta, 4),
                        title: "시장이 1% 움직일 때 전략이 함께 움직이는 민감도입니다.",
                      },
                    ]}
                  />
                  <MetricsGroup
                    title="변동성"
                    icon={BarChart3}
                    metrics={[
                      {
                        label: "연간 표준편차",
                        value: formatPercent(
                          volatilityPercent(result.metrics.volatility.annual_std_dev),
                          false,
                        ),
                        title: "수익률이 연간 기준으로 얼마나 출렁였는지 나타냅니다.",
                      },
                      {
                        label: "연간 분산",
                        value:
                          fixed(result.metrics.volatility.annual_variance, 4),
                        title: "연간 표준편차를 제곱한 분산 값입니다.",
                      },
                    ]}
                  />
                  <MetricsGroup
                    title="시장 대비 성과"
                    icon={Target}
                    badge={resultBenchmark ? `${resultBenchmark.label} 기준` : intradayNoBenchmark ? "분봉 벤치마크 없음" : "비교 지수 미제공"}
                    metrics={[
                      {
                        label: "정보 비율",
                        value: benchmarkMetric(result.metrics.benchmark.information_ratio, 2),
                        title: "시장 대비 초과수익을 추적 오차로 나눈 값입니다.",
                      },
                      {
                        label: "추적 오차",
                        value: hasBenchmark && typeof result.metrics.benchmark.tracking_error === "number" ? formatPercent(trackingErrorPercent(result.metrics.benchmark.tracking_error, result.run_id, result.engine)) : "-",
                        title: "벤치마크와 전략 수익률이 얼마나 다르게 움직였는지 나타냅니다.",
                      },
                      {
                        label: "트레이너 비율",
                        value:
                          hasBenchmark && result.metrics.benchmark.treynor_ratio !== 0
                            ? benchmarkMetric(result.metrics.benchmark.treynor_ratio, 4)
                            : "-",
                        title: "베타 1단위당 초과수익입니다.",
                      },
                    ]}
                  />
                  <MetricsGroup
                    title="거래 분석"
                    icon={Repeat}
                    metrics={[
                      {
                        label: "체결 거래",
                        value: `${result.trades_count}회`,
                        highlight: true,
                      },
                      {
                        label: "승률",
                        value: formatPercent(
                          result.metrics.trading.win_rate,
                          false,
                        ),
                        positive:
                          result.metrics.trading.win_rate > 50
                            ? true
                            : result.metrics.trading.win_rate < 50
                              ? false
                              : null,
                      },
                      {
                        label: "평균 수익",
                        value: formatPercent(result.metrics.trading.avg_win),
                        positive: true,
                      },
                      {
                        label: "평균 손실",
                        value: formatPercent(result.metrics.trading.avg_loss),
                        positive: false,
                      },
                      {
                        label: "손익비",
                        value:
                          fixed(result.metrics.trading.profit_loss_ratio, 2),
                      },
                      {
                        label: "총이익/총손실 비율",
                        value: fixed(result.metrics.trading.profit_factor, 2),
                      },
                      {
                        label: "기대값",
                        value: formatPercent(result.metrics.trading.expectancy),
                      },
                      {
                        label: "평균 보유기간",
                        value: formatAvgHolding(
                          result.metrics.trading.avg_holding_days,
                          result.metrics.trading.avg_holding_bars,
                        ),
                      },
                    ]}
                  />
                  <MetricsGroup
                    title="운용 정보 및 비용"
                    icon={DollarSign}
                    metrics={[
                      {
                        label: "총 수수료·세금",
                        value: totalFeesRecorded(result) ? formatCurrency(result.metrics.other.total_fees) : "당시 비용 미기록",
                      },
                      {
                        label: "추정 수용 규모",
                        value: formatCurrency(result.metrics.other.estimated_capacity),
                      },
                      {
                        label: "회전율",
                        value: formatPercent(
                          result.metrics.other.portfolio_turnover,
                          false,
                        ),
                      },
                      {
                        label: "낙폭 회복",
                        value:
                          result.metrics.other.drawdown_recovery === null
                            ? "미복구"
                            : typeof result.metrics.other.drawdown_recovery !== "number"
                              ? "-"
                            : result.metrics.other.drawdown_recovery > 0
                              ? `${fixed(result.metrics.other.drawdown_recovery, 0)}${
                                  isDailyBacktestInterval(result.interval)
                                    ? "일"
                                    : "봉"
                                }`
                              : `0${isDailyBacktestInterval(result.interval) ? "일" : "봉"}`,
                      },
                    ]}
                  />
                </div>
              </details>
            </>
          ) : (
            <div data-testid="backtest-empty-result" className="ds-card ds-empty ds-backtest-empty-result">
              <BarChart3 className="ds-icon ds-icon--lg" />
              <p className="ds-prose-title">실행 결과가 없습니다.</p>
              <p className="ds-caption">위 실행 바에서 전략과 종목을 고르면 이곳에 성과 곡선과 지표가 표시됩니다.</p>
              {!selectedId && !importedYaml ? (
                <div className="ds-row ds-backtest-wrap">
                  <button
                    type="button"
                    className="ds-btn ds-btn--secondary"
                    onClick={() => setRunPopover("strategy")}
                  >
                    전략 선택 열기
                  </button>
                  <button
                    type="button"
                    className="ds-btn ds-btn--ghost"
                    onClick={() => switchWorkbenchTab("design")}
                  >
                    새 전략 만들기 →
                  </button>
                </div>
              ) : !selectedStocks.length ? (
                <button
                  type="button"
                  className="ds-btn ds-btn--secondary"
                  onClick={() => setRunPopover("stock")}
                >
                  종목 선택 열기
                </button>
              ) : !broker ? (
                <button
                  type="button"
                  className="ds-btn ds-btn--secondary"
                  onClick={() => setRunPopover("settings")}
                >
                  증권사 비용 선택 열기
                </button>
              ) : (
                <button
                  type="button"
                  className="ds-btn ds-btn--primary"
                  disabled={!canRun}
                  onClick={() => { void handleRun(); }}
                >
                  백테스트 실행
                </button>
              )}
            </div>
          )}
          </div>

          {/* 항상 존재하는 W5 거래 anchor: 결과 전에는 준비 상태, 거래 0건은
              명시적 empty state, 거래가 있으면 기존 접이식 표를 유지한다. */}
          <div
            ref={tradesSectionRef}
            hidden={workbenchTab !== "trades"}
            id="backtest-trades"
            tabIndex={-1}
            data-testid="backtest-trades-section"
            aria-disabled={!result}
            className={cn(
              "ds-card ds-card--flush ds-backtest-trades-anchor",
              highlightedAnchor === "backtest-trades" && "ds-backtest-anchor-highlight",
            )}
          >
            {result?.trades && result.trades.length > 0 ? (
              <>
                <button
                  onClick={() => setTradesOpen((o) => !o)}
                  className="ds-card-head ds-backtest-trades-toggle"
                  aria-expanded={tradesOpen}
                >
                  <span className="ds-prose-title">
                    거래 내역 ({result.trades.length}건)
                  </span>
                  <ChevronDown
                    className={cn(
                      "ds-icon ds-icon--sm",
                      tradesOpen && "ds-backtest-rotate",
                    )}
                  />
                </button>
                {tradesOpen && (
                  <div className="ds-table-scroll ds-backtest-table-scroll">
                    <table className="ds-table ds-backtest-trades-table">
                      <thead>
                        <tr>
                          <th>{isDailyBacktestInterval(result.interval) ? "날짜" : "시간"}</th>
                          <th>종목</th>
                          <th>방향</th>
                          <th>진입 시각</th>
                          <th className="ds-t-right">보유기간</th>
                          <th className="ds-t-right">수량</th>
                          <th className="ds-t-right">체결가</th>
                          <th className="ds-t-right">수수료·세금</th>
                          <th className="ds-t-right">청산 순손익</th>
                        </tr>
                      </thead>
                      <tbody>
                        {tradesView.items.map((trade, i) => {
                          const isFocusedTrade = Boolean(
                            focusedTrade &&
                            focusedTrade.from === (trade.entry_time || trade.time) &&
                            focusedTrade.to === trade.time,
                          );
                          return (
                          <tr
                            key={tradesView.startIndex + i}
                            tabIndex={0}
                            title="클릭하면 차트에서 이 거래 구간을 확대합니다"
                            aria-selected={isFocusedTrade}
                            className={cn("ds-backtest-trade-row", isFocusedTrade && "is-selected")}
                            onClick={() => focusTradeOnChart(trade)}
                            onKeyDown={(event) => {
                              if (event.key === "Enter" || event.key === " ") {
                                event.preventDefault();
                                focusTradeOnChart(trade);
                              }
                            }}
                          >
                            <td className="ds-data-md">
                              {formatTradeTimestamp(trade.time, result.interval, result.assumptions?.market)}
                            </td>
                            <td>{symbolName(result.assumptions?.market ?? "kr", trade.symbol) || trade.symbol}<span className="ds-caption"> ({trade.symbol})</span></td>
                            <td>
                              <span
                                className={`ds-badge ${trade.direction === "Buy" ? "ds-badge--up" : "ds-badge--down"}`}
                              >
                                {trade.direction === "Buy" ? "매수" : "매도"}
                              </span>
                            </td>
                            <td className="ds-data-md">
                              {trade.entry_time ? formatTradeTimestamp(trade.entry_time, result.interval, result.assumptions?.market) : "—"}
                            </td>
                            <td className="ds-t-right ds-num">{formatTradeHolding(trade.holding_days, trade.holding_bars)}</td>
                            <td className="ds-t-right ds-num">
                              {trade.quantity.toLocaleString()}주
                            </td>
                            <td className="ds-t-right ds-num">
                              {resultDisplay.currency === "USD" ? formatCurrency(trade.price) : `${Math.round(trade.price).toLocaleString()}원`}
                            </td>
                            <td className="ds-t-right ds-num">{trade.fee == null ? "미기록" : formatCurrency(trade.fee)}</td>
                            <td className="ds-t-right ds-num">{trade.profit == null ? "—" : formatCurrency(trade.profit)}</td>
                          </tr>
                          );
                        })}
                      </tbody>
                    </table>
                    {tradesView.totalPages > 1 && (
                      <div className="ds-card-head" data-testid="backtest-trades-pager">
                        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={tradesView.page === 0} onClick={() => setTradesPage(tradesView.page - 1)}>이전</button>
                        <span className="ds-caption">페이지 {tradesView.page + 1} / {tradesView.totalPages} ({tradesView.startIndex + 1}~{tradesView.endIndex} / {tradesView.total}건)</span>
                        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={tradesView.page >= tradesView.totalPages - 1} onClick={() => setTradesPage(tradesView.page + 1)}>다음</button>
                      </div>
                    )}
                  </div>
                )}
              </>
            ) : (
              <div className="ds-card-head ds-stack">
                <span className="ds-prose-title">
                  거래 내역 ({result ? 0 : "준비 전"})
                </span>
                <span className="ds-caption">
                  {result
                    ? "이 백테스트에서는 체결된 거래가 없습니다."
                    : "백테스트 결과가 생성되면 체결 내역을 확인할 수 있습니다."}
                </span>
              </div>
            )}
          </div>
        </div>
      </div>

      <div
        ref={mobileRunBarRef}
        data-testid="backtest-mobile-run-bar"
        className="ds-card ds-card--raised ds-backtest-mobile-run-bar"
      >
        <div className="ds-row ds-backtest-align-start ds-backtest-between">
          <div className="ds-backtest-min-width">
            <p className="ds-eyebrow">백테스트 실행</p>
            <p className="ds-data-lg ds-backtest-truncate">
              {mobileSelectionLabel}
            </p>
            <p className="ds-data-sm">
              종목 {selectedStocks.length}개 · {runStatusCopy}
            </p>
          </div>
          <button
            data-testid="backtest-mobile-run-button"
            onClick={handleRun}
            disabled={!canRun || isRunning}
            className="ds-btn ds-btn--primary ds-btn--pill"
          >
            {isRunning ? (
              <>
                <Loader2 className="ds-icon ds-icon--sm ds-backtest-spin" />
                실행 중
              </>
            ) : (
              <>
                <Play className="ds-icon ds-icon--sm" />
                실행
              </>
            )}
          </button>
        </div>
        <div className="ds-grid-2 ds-backtest-mobile-actions">
          <button
            type="button"
            data-testid="backtest-mobile-settings-button"
            onClick={() => scrollToSection(settingsSectionRef.current)}
            className="ds-btn ds-btn--secondary ds-btn--sm"
          >
            설정 보기
          </button>
          <button
            type="button"
            data-testid="backtest-mobile-result-button"
            onClick={() => { switchWorkbenchTab("results"); setResultCollapsed(false); window.requestAnimationFrame(() => scrollToSection(resultSectionRef.current)); }}
            disabled={!result && !error}
            className="ds-btn ds-btn--secondary ds-btn--sm"
          >
            {resultActionLabel}
          </button>
        </div>
      </div>
    </div>
  );
}
