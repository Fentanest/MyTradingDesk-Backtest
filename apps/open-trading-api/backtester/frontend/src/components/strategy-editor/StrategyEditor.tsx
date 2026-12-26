"use client";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { writeHandoff } from "@/lib/strategy-editor/handoff";
import { useRouter } from "next/navigation";
import { useStrategyBuilder, INITIAL_STATE } from "@/hooks/useStrategyBuilder";
import { useDsTheme } from "@/generated/frontend-shared/hooks/use-ds-theme";
import { useOutsideClick } from "@/generated/frontend-shared/hooks/use-outside-click";
import { MAX_STRATEGY_HANDOFF_BYTES } from "@/generated/frontend-shared/utils/service-links";
import { applyDefaultStopLoss } from "@/lib/strategy-editor/intent-strip";
import { buildWtsStrategyHandoffUrl } from "@/lib/strategy-editor/wts-handoff";
import { listStrategies, getStrategyYaml, saveStrategyYaml, type StrategyYamlArtifact } from "@/lib/api/strategies";
import { getTemplate, listTemplates, createStrategyValidationSession, downloadBlob } from "@/lib/api/files";
import { editDocument, openDocument } from "@/lib/strategy-editor/edit-document";
import { buildYamlString, builderYamlErrorText, type BuilderState } from "@/lib/strategy-editor/document";
import type { StrategyCheckResult } from "@/types/file";
import { IndicatorSelector } from "./editors/IndicatorSelector";
import { ConditionBuilder } from "./editors/ConditionBuilder";
import { RiskManager } from "./editors/RiskManager";
import { MetadataEditor } from "./editors/MetadataEditor";
import { EvaluationTriggerSelector } from "./editors/EvaluationTriggerSelector";
import { StrategyHistoryPanel } from "./StrategyHistoryPanel";
import { StrategyIntentSummaryCard } from "./StrategyIntentSummaryCard";
import { createAutoChecker } from "@/lib/strategy-editor/auto-check";
import { GraphEditor } from "./GraphEditor";
import { DefinitionEditor } from "./DefinitionEditor";
import { RuntimeParamInputs } from "./RuntimeParamInputs";
import { SignalPreviewPanel } from "@/components/charts/SignalPreviewPanel";
import { canPreviewStrategySignals } from "@/lib/strategy-editor/signal-preview-sync";
import { strategyEditorDirty, strategyEditorStatusText } from "@/lib/strategy-editor/editor-status";
import { strategySaveErrorMessage } from "@/lib/strategy-editor/save-error";
import { useFocusTrap } from "@/lib/strategy-editor/useFocusTrap";
import {
  generateStrategySlug,
  summarizeStrategyIntent,
  type IntentTarget,
} from "@/lib/strategy-editor/intent-summary";
import { STARTER_CARDS, buildStarterState, type StarterKind } from "@/lib/strategy-editor/strategy-starters";
import { formatKstIsoDate } from "@/lib/markets/shared/desk-format";
import { shiftMonthsYmd } from "@/lib/backtest-time";
import { hasAnyCondition } from "@/generated/frontend-shared/strategy/condition-group";
import { getIndicatorById } from "@/generated/frontend-shared/strategy/constants";
import {
  normalizeStrategyTimeframe,
  STRATEGY_TIMEFRAME_OPTIONS,
  type CanonicalStrategyTimeframe,
} from "@/generated/frontend-shared/strategy/strategy-timeframes";
import type { BuilderRuntimeParam } from "@/generated/frontend-shared/strategy/builder-types";
import {
  TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE,
  setAtrField,
  setStopLossBasis,
  setTakeProfitBasis,
  setTrailingBasis,
  takeProfitBasisOf,
  trailingBasisOf,
  type StopLossBasisChoice,
  type TakeProfitBasisChoice,
  type TrailingBasisChoice,
} from "@/lib/strategy-editor/risk-rule-edit";

type Tab = "entry" | "exit" | "trading" | "graph" | "params" | "yaml" | "metadata";
const advancedTabs: readonly [Tab, string][] = [
  ["entry", "평가 시점·지표"],
  ["trading", "보유 중 분할매매"],
  ["graph", "구조도 보기"],
  ["params", "매개변수·상태"],
  ["yaml", "YAML·버전 이력"],
  ["metadata", "전략 정보"],
];
type TemplateFilter = "all" | "trend" | "reversal" | "multi";
const TEMPLATE_FILTERS: readonly { id: TemplateFilter; label: string }[] = [
  { id: "all", label: "전체" },
  { id: "trend", label: "추세·돌파" },
  { id: "reversal", label: "평균회귀·반전" },
  { id: "multi", label: "다중주기·지수레짐" },
];
function templateFilterGroup(category?: string): Exclude<TemplateFilter, "all"> {
  if (category === "mean_reversion") return "reversal";
  if (category === "intraday" || category === "composite") return "multi";
  return "trend";
}
const QUICK_TIMEFRAMES: readonly CanonicalStrategyTimeframe[] = ["1d", "1m", "3m", "5m", "15m", "30m", "60m", "1w"];
function buildPreviewDateRange(): { startDate: string; endDate: string } {
  const endDate = formatKstIsoDate(new Date());
  return { startDate: shiftMonthsYmd(endDate, -6), endDate };
}
function hasAnyStageCondition(state: BuilderState): boolean {
  return hasAnyCondition(state.entry) || hasAnyCondition(state.exit) || hasAnyCondition(state.trading);
}
function advancedRiskCount(state: BuilderState): number {
  const risk = state.risk;
  let count = 0;
  if (risk.breakEven.enabled) count += 1;
  if (risk.timeStop.enabled) count += 1;
  if (risk.entryWindow.enabled) count += 1;
  if (risk.profitProtect.enabled) count += 1;
  if (risk.regimeGuard.enabled) count += 1;
  if (risk.reentryCooldown?.enabled) count += 1;
  if (risk.maxDailyBuysPerSymbol != null) count += 1;
  if (risk.maxScaleInCount != null) count += 1;
  if (risk.maxOpenPositions != null) count += 1;
  if (risk.dailyLossLimitPct != null) count += 1;
  if (risk.maxDrawdownLimitPct != null) count += 1;
  if (risk.minCashReservePct != null) count += 1;
  if (risk.volatilityTarget?.enabled) count += 1;
  if (state.strategyOrder && state.strategyOrder.type && state.strategyOrder.type !== "market") count += 1;
  if (state.maxPositionSize != null) count += 1;
  if (state.watchBot) count += 1;
  return count;
}

export function StrategyEditor() {
  const initialState = useMemo(() => ({
    ...INITIAL_STATE,
    metadata: { ...INITIAL_STATE.metadata, id: generateStrategySlug(INITIAL_STATE.metadata.name) },
  }), []);
  const builder = useStrategyBuilder(initialState), state = builder.state;
  const [theme] = useDsTheme();
  const allConditionGroups = useMemo(
    () => [state.entry, state.exit, ...(state.trading ? [state.trading] : [])],
    [state.entry, state.exit, state.trading],
  );
  const router = useRouter();
  const initialSource = useMemo(() => buildYamlString(initialState), [initialState]);
  const [tab, setTab] = useState<Tab>("entry");
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [idManualOpen, setIdManualOpen] = useState(false);
  const [starterOpen, setStarterOpen] = useState(false);
  const [starterDismissed, setStarterDismissed] = useState(false);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [menuDetailsOpen, setMenuDetailsOpen] = useState(false);
  const [mobilePane, setMobilePane] = useState<"builder" | "chart">("builder");
  const [templateFilter, setTemplateFilter] = useState<TemplateFilter>("all");
  const [templateQuery, setTemplateQuery] = useState("");
  const [base, setBase] = useState<{ source: string; state: BuilderState } | null>(null);
  const [artifact, setArtifact] = useState<StrategyYamlArtifact | null>(null);
  const [savedSource, setSavedSource] = useState(initialSource);
  const [items, setItems] = useState<{ id: string; name: string }[]>([]), [presets, setPresets] = useState<{ id: string; name: string; description?: string; category?: string; tags?: string[] }[]>([]);
  const [listError, setListError] = useState(""), [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false), [message, setMessage] = useState(""), [error, setError] = useState("");
  const [formError, setFormError] = useState("");
  const [check, setCheck] = useState<StrategyCheckResult | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const [activeTarget, setActiveTarget] = useState<IntentTarget | null>(null);
  const [focusedNodeId, setFocusedNodeId] = useState<string | null>(null);
  const [autoPreview, setAutoPreview] = useState(true);
  const guard = useRef<HTMLDialogElement>(null), errorRef = useRef<HTMLDivElement>(null), pending = useRef<(() => void) | null>(null), returnFocus = useRef<HTMLElement | null>(null);
  const bypassUnloadRef = useRef(false);
  const overflowButtonRef = useRef<HTMLButtonElement>(null);
  const drawerTriggerRef = useRef<HTMLElement | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const menuRef = useFocusTrap<HTMLDivElement>(menuOpen, () => setMenuOpen(false), overflowButtonRef);
  useOutsideClick([menuRef, overflowButtonRef], () => setMenuOpen(false), menuOpen);
  const drawerRef = useFocusTrap<HTMLDivElement>(drawerOpen, () => setDrawerOpen(false), drawerTriggerRef, { lockBodyScroll: true });
  const session = useRef(createStrategyValidationSession()), openSeq = useRef(0), openGenRef = useRef(0), consumedOpenGenRef = useRef(0);
  const yaml = useMemo(() => base ? editDocument(base.source, base.state, state) : buildYamlString(state), [base, state]);
  const dirty = strategyEditorDirty(yaml, savedSource, draft);
  const current = useRef(yaml); current.current = yaml;
  const seenYamlRef = useRef(yaml);
  const myStrategies = useMemo(
    () => items.filter(item => !presets.some(preset => preset.id === item.id)).sort((a, b) => a.name.localeCompare(b.name, "ko")),
    [items, presets],
  );
  const existingIds = useMemo(
    () => [...new Set([...items.map(item => item.id), ...presets.map(preset => preset.id)])],
    [items, presets],
  );
  const [previewDates, setPreviewDates] = useState<{ startDate: string; endDate: string }>(() => ({
    startDate: "",
    endDate: "",
  }));
  useEffect(() => {
    setPreviewDates(buildPreviewDateRange());
  }, []);
  const effectiveTimeframe = normalizeStrategyTimeframe(state.watchBot?.signal_timeframe ?? state.signalTimeframe ?? "1d");
  const previewInitial = useMemo(
    () => ({
      market: "kr" as const,
      symbol: "005930",
      timeframe: effectiveTimeframe,
      startDate: previewDates.startDate,
      endDate: previewDates.endDate,
    }),
    [effectiveTimeframe, previewDates.startDate, previewDates.endDate],
  );
  const handleTimeframeChange = (nextTf: CanonicalStrategyTimeframe) => {
    builder.setWatchBot({ ...state.watchBot, signal_timeframe: nextTf });
  };
  const filteredPresets = useMemo(() => {
    const query = templateQuery.trim().toLowerCase();
    return presets.filter(preset => {
      if (templateFilter !== "all" && templateFilterGroup(preset.category) !== templateFilter) return false;
      if (!query) return true;
      return `${preset.name} ${preset.description ?? ""}`.toLowerCase().includes(query);
    });
  }, [presets, templateFilter, templateQuery]);
  const graphMode = state.algorithm.builderMode === "algorithm_graph";
  const intentSummary = useMemo(() => summarizeStrategyIntent(state, check), [state, check]);
  const canPreviewSignals = useMemo(() => canPreviewStrategySignals(state, check), [state, check]);
  const tradingActiveCount = useMemo(
    () => state.trading?.conditions.filter(condition => condition.stageAction && condition.stageAction.type !== "none").length ?? state.trading?.conditions.length ?? 0,
    [state.trading],
  );
  const showStarters = starterOpen || (!starterDismissed && !artifact && !base && state.indicators.length === 0 && !hasAnyStageCondition(state));

  useEffect(() => {
    if (yaml === seenYamlRef.current) return; // effect re-run (StrictMode) without a yaml change
    seenYamlRef.current = yaml;
    bypassUnloadRef.current = false;
    if (openGenRef.current > consumedOpenGenRef.current) { consumedOpenGenRef.current = openGenRef.current; return; } // open() just loaded this yaml
    session.current.invalidate(); setCheck(null); setMessage(""); setError("");
  }, [yaml]);
  // 500ms debounced automatic check of the current YAML.
  const [checking, setChecking] = useState(false);
  const autoChecked = useRef<string | null>(null);
  const autoChecker = useMemo(() => createAutoChecker({
    run: (source, signal) => session.current.check(source, "document", "rust", {}, signal),
    onResult: (source, result) => { setChecking(false); if (current.current === source) setCheck(result); },
    onSettled: () => setChecking(false),
  }), []);
  useEffect(() => {
    if (draft !== null || busy) { autoChecker.cancel(); autoChecked.current = null; setChecking(false); return; }
    if (autoChecked.current === yaml) return;
    autoChecked.current = yaml; setChecking(true); autoChecker.schedule(yaml);
  }, [yaml, draft, busy, autoChecker]);
  useEffect(() => () => autoChecker.cancel(), [autoChecker]);
  const refresh = useCallback(async () => {
    setLoading(true); setListError("");
    const results = await Promise.allSettled([listStrategies(), listTemplates()]);
    if (results[0].status === "fulfilled") setItems(results[0].value.data);
    if (results[1].status === "fulfilled") setPresets(results[1].value.data);
    if (results.some(r => r.status === "rejected")) setListError("전략 목록을 불러오지 못했습니다. 작성 중인 내용은 유지됩니다.");
    setLoading(false);
  }, []);
  useEffect(() => { void refresh(); }, [refresh]);
  function report(text: string) { setError(text); setTimeout(() => errorRef.current?.focus(), 0); }
  const request = useCallback((action: () => void) => {
    bypassUnloadRef.current = false;
    if (!dirty) return action();
    const active = document.activeElement as HTMLElement | null;
    returnFocus.current = active && document.contains(active) && !active.closest(".se-menu, .se-drawer")
      ? active
      : overflowButtonRef.current;
    pending.current = action; guard.current?.showModal();
  }, [dirty]);
  function closeGuard() { guard.current?.close(); returnFocus.current?.focus(); }
  useEffect(() => {
    const unload = (e: BeforeUnloadEvent) => { if (bypassUnloadRef.current) return; if (dirty) e.preventDefault(); };
    const click = (e: MouseEvent) => { const link = (e.target as Element).closest?.("a[href]") as HTMLAnchorElement | null; if (dirty && link && !e.ctrlKey && !e.metaKey && link.target !== "_blank") { e.preventDefault(); request(() => { bypassUnloadRef.current = true; window.location.href = link.href; }); } };
    window.addEventListener("beforeunload", unload); document.addEventListener("click", click, true);
    return () => { window.removeEventListener("beforeunload", unload); document.removeEventListener("click", click, true); };
  }, [dirty, request]);
  useEffect(() => {
    const currentSession = session.current;
    const seqRef = openSeq;
    return () => {
      seqRef.current++;
      currentSession.invalidate();
    };
  }, []);
  async function open(source: string, next: StrategyYamlArtifact | null, loaded = true) {
    const sequence = ++openSeq.current; setBusy(true); setError("");
    try {
      const parsed = openDocument(source);
      if (!loaded && next?.id !== parsed.metadata.id) next = null;
      const result = await session.current.check(source, "document", "rust");
      if (sequence !== openSeq.current) return;
      setCheck(result);
      if (!result?.document?.valid) throw new Error(result?.document ? "전략 내용을 확인해 주세요. 오류 상세에서 위치를 확인할 수 있습니다." : "전략을 확인하지 못했습니다. 연결을 확인하고 다시 적용해 주세요.");
      if (editDocument(source, parsed, parsed) !== current.current) openGenRef.current++;
      builder.loadState(parsed); setBase({ source, state: parsed }); setArtifact(next); setSavedSource(loaded ? source : savedSource); setDraft(null); setFormError(""); setCheck(result); setMessage("전략을 열었습니다.");
      setStarterOpen(false); setStarterDismissed(true); setActiveTarget(null);
    } catch (e) { report(builderYamlErrorText(e, "전략 파일 형식을 확인해 주세요.")); }
    finally { if (sequence === openSeq.current) setBusy(false); }
  }
  async function select(id: string, preset: boolean) {
    const sequence = ++openSeq.current; setBusy(true);
    try {
      const response = preset ? (await getTemplate(id)).data : (await getStrategyYaml(id)).data;
      if (sequence !== openSeq.current) return;
      await open(response.yaml, preset ? { ...response, storage_id: id, source_sha256: "", readonly: true, template: true } : response as StrategyYamlArtifact);
    } catch { if (sequence !== openSeq.current) return; report("전략을 불러오지 못했습니다. 다시 시도해 주세요."); setBusy(false); }
  }
  async function validate() {
    const result = await session.current.check(yaml, "document", "rust");
    setCheck(result); return result?.document?.valid === true;
  }
  async function save(): Promise<boolean> {
    if (formError) { report(formError); return false; }
    if (draft !== null) { report("YAML 수정 내용을 먼저 적용해 주세요."); return false; }
    let targetId = state.metadata.id;
    let snapshot = yaml;
    let nextState = state;
    if (artifact?.readonly && targetId === artifact.id) {
      targetId = generateStrategySlug(state.metadata.name || targetId, [...existingIds, artifact.id]);
      nextState = { ...state, metadata: { ...state.metadata, id: targetId } };
      snapshot = base ? editDocument(base.source, base.state, nextState) : buildYamlString(nextState);
    }
    const previousYaml = yaml;
    setBusy(true); setError("");
    try {
      const checkResult = await session.current.check(snapshot, "document", "rust");
      setCheck(checkResult);
      if (checkResult?.document?.valid !== true || current.current !== previousYaml) { report("전략 내용을 확인한 뒤 다시 저장해 주세요."); return false; }
      const result = await saveStrategyYaml(targetId, snapshot, artifact && artifact.storage_id === targetId && !artifact.readonly ? artifact.source_sha256 : null);
      if (current.current !== previousYaml) return false;
      if (nextState !== state) {
        openGenRef.current++;
        builder.setMetadata({ id: targetId });
        setBase({ source: snapshot, state: nextState });
      }
      setArtifact(result.data); setSavedSource(snapshot); setMessage("전략을 저장했습니다."); void refresh(); return true;
    } catch (e) { report(strategySaveErrorMessage(e)); return false; }
    finally { setBusy(false); }
  }
  function fresh() {
    ++openSeq.current; session.current.invalidate();
    const nextState: BuilderState = {
      ...INITIAL_STATE,
      metadata: { ...INITIAL_STATE.metadata, id: generateStrategySlug(INITIAL_STATE.metadata.name || "새 전략", existingIds) },
    };
    builder.loadState(nextState);
    setArtifact(null); setBase(null); setSavedSource(buildYamlString(nextState)); setDraft(null); setFormError(""); setTab("entry"); setAdvancedOpen(false); setStarterOpen(true); setStarterDismissed(false); setActiveTarget(null); setError("");
  }
  function applyStarter(kind: StarterKind) {
    ++openSeq.current; session.current.invalidate();
    const next = buildStarterState(kind, existingIds);
    builder.loadState(next); setBase(null); setArtifact(null); setSavedSource(initialSource); setDraft(null); setFormError("");
    setStarterOpen(false); setStarterDismissed(true); setTab("entry"); setAdvancedOpen(false); setActiveTarget(null); setError("");
    setMessage("스타터 전략을 불러왔습니다. 조건과 지표를 자유롭게 고치세요.");
  }
  async function copyOrExport(copy: boolean) {
    if (formError) return report(formError);
    if (draft !== null) return report("YAML 수정 내용을 먼저 적용해 주세요.");
    try { if (copy) await navigator.clipboard.writeText(yaml); else downloadBlob(new Blob([yaml], { type: "application/yaml" }), `${state.metadata.id || "strategy"}.kis.yaml`); setMessage(copy ? "YAML을 복사했습니다." : "YAML 파일을 내보냈습니다."); setMenuOpen(false); } catch { report("복사하지 못했습니다. YAML을 선택해 직접 복사해 주세요."); }
  }
  function handleNameChange(value: string) {
    const keepStorageId = Boolean(artifact && !artifact.readonly && artifact.storage_id === state.metadata.id);
    if (idManualOpen || keepStorageId) {
      builder.setMetadata({ name: value });
    } else {
      builder.setMetadata({ name: value, id: generateStrategySlug(value || "새 전략", existingIds) });
    }
  }
  function handleFocusTarget(target: IntentTarget) {
    setMobilePane("builder");
    setActiveTarget(target);
    setFocusedNodeId(null);
    if (target.stage === "graph") {
      setTab("graph"); setAdvancedOpen(true);
      if (target.nodeId) setFocusedNodeId(target.nodeId);
    } else if (target.stage === "params") {
      setTab("params"); setAdvancedOpen(true);
    } else if (target.stage === "metadata") {
      setTab("metadata"); setAdvancedOpen(true);
    } else if (target.stage === "timing") {
      setTab("entry"); setAdvancedOpen(true);
    } else if (target.stage === "trading") {
      setTab("trading"); setAdvancedOpen(true);
    } else if (target.stage === "risk") {
      setAdvancedOpen(false);
    } else if (target.stage === "entry") {
      setAdvancedOpen(false);
    } else if (target.stage === "exit") {
      setAdvancedOpen(false);
    }
    window.setTimeout(() => {
      const stageId = target.stage === "timing" ? "strategy-timing"
        : target.stage === "risk" ? "strategy-risk-core"
          : `strategy-stage-${target.stage}`;
      const element = (target.conditionId ? document.getElementById(`condition-${target.conditionId}`) : null)
        ?? (target.nodeId ? document.getElementById(`graph-node-${target.nodeId}`) : null)
        ?? document.getElementById(stageId)
        ?? document.getElementById("strategy-intent-summary");
      if (!element) return;
      element.scrollIntoView({ behavior: "smooth", block: "center" });
      element.classList.add("se-focus-flash");
      window.setTimeout(() => element.classList.remove("se-focus-flash"), 1400);
      if (target.conditionId || target.nodeId) {
        element.setAttribute("tabindex", "-1");
        element.focus({ preventScroll: true });
      }
    }, 80);
  }
  const statusText = strategyEditorStatusText(artifact, dirty);
  const compactStatus = artifact
    ? dirty ? "수정됨" : "저장됨 ✓"
    : dirty ? "수정됨" : "새 전략";
  const updateRuntimeDefault = (name: string, value: number | string | boolean) => {
    const nextParams: BuilderRuntimeParam[] = state.algorithm.runtimeParams.map(param =>
      param.name === name ? { ...param, defaultValue: value } : param,
    );
    builder.loadState({ ...state, algorithm: { ...state.algorithm, runtimeParams: nextParams } });
  };
  const runtimeDefaults = useMemo(
    () => Object.fromEntries(state.algorithm.runtimeParams.map(param => [param.name, param.defaultValue ?? ""])) as Record<string, number | string | boolean>,
    [state.algorithm.runtimeParams],
  );
  const openStage = (stage: "timing" | "entry" | "trading" | "exit") => {
    setAdvancedOpen(true);
    if (stage === "timing" || stage === "entry") {
      setTab("entry");
      window.setTimeout(() => document.getElementById(stage === "timing" ? "strategy-timing" : "strategy-stage-entry")?.scrollIntoView({ behavior: "smooth", block: "start" }), 40);
    } else {
      setTab(stage);
      window.setTimeout(() => document.getElementById(`strategy-stage-${stage}`)?.scrollIntoView({ behavior: "smooth", block: "start" }), 40);
    }
  };
  const renderIndicatorBar = () => (
    <div className="se-indicator-bar" aria-label="사용 중인 지표">
      <span className="ds-label">사용 지표</span>
      {state.indicators.length === 0 && <span className="ds-caption">아직 추가한 지표가 없습니다.</span>}
      {state.indicators.map((indicator, index) => {
        const resolvedId = typeof indicator.indicatorId === "string" && indicator.indicatorId.startsWith("$")
          ? String(state.algorithm.runtimeParams.find(param => param.name === indicator.indicatorId!.slice(1).replace(/^params\./, ""))?.defaultValue ?? indicator.indicatorId)
          : indicator.indicatorId;
        const definition = getIndicatorById(resolvedId);
        const period = indicator.params?.period;
        const label = indicator.displayName || `${definition?.nameKo ?? indicator.alias}${period !== undefined ? ` ${typeof period === "string" ? state.algorithm.runtimeParams.find(param => param.name === period.slice(1))?.defaultValue ?? period : period}` : ""}`;
        return (
          <button
            key={indicator.id || index}
            type="button"
            className="se-indicator-chip ds-btn ds-btn--secondary ds-btn--sm"
            onClick={() => {
              setTab("entry"); setAdvancedOpen(true);
              window.setTimeout(() => {
                document.getElementById("strategy-indicators")?.scrollIntoView({ behavior: "smooth", block: "start" });
                document.getElementById("strategy-indicators")?.classList.add("se-focus-flash");
                window.setTimeout(() => document.getElementById("strategy-indicators")?.classList.remove("se-focus-flash"), 1200);
              }, 40);
            }}
          >
            {label}
          </button>
        );
      })}
      <button
        type="button"
        className="ds-btn ds-btn--secondary ds-btn--sm"
        onClick={() => { setTab("entry"); setAdvancedOpen(true); document.getElementById("strategy-indicators")?.scrollIntoView({ behavior: "smooth", block: "start" }); }}
      >
        + 지표 추가·편집
      </button>
    </div>
  );
  const renderGraphPresetView = () => (
    <div className="se-stack" id="strategy-graph-preset-view">
      <div className="se-graph-preset-head">
        <div>
          <h3 className="ds-prose-title">노드 그래프로 정의된 전략</h3>
          <p className="ds-hint">아래 실행 매개변수의 기본값과 차트 타점을 먼저 조정해 보고, 필요할 때 노드 그래프에서 연결을 직접 편집하세요.</p>
        </div>
        <button
          type="button"
          className="ds-btn ds-btn--secondary"
          onClick={() => { setTab("graph"); setAdvancedOpen(true); }}
        >
          구조도 보기
        </button>
      </div>
      {state.algorithm.runtimeParams.length > 0 && (
        <RuntimeParamInputs
          params={state.algorithm.runtimeParams}
          values={runtimeDefaults}
          onChange={updateRuntimeDefault}
          description="이 전략의 실행 매개변수 기본값을 조정합니다. 바꾼 값은 전략 정의와 차트 타점에 바로 반영됩니다."
        />
      )}
      <section className="se-flow-card" aria-label="단계별 흐름 요약">
        <h3 className="ds-prose-title">단계별 흐름 요약</h3>
        <ol className="se-flow-list">
          {intentSummary.clauses.map(clause => (
            <li key={clause.id} className="se-flow-row">
              <strong>{clause.title}</strong>
              <p>{clause.text}</p>
            </li>
          ))}
        </ol>
      </section>
    </div>
  );
  const renderCoreRiskCards = () => {
    const risk = state.risk;
    const sizing = state.positionSizing;
    const sizingEnabled = Boolean(sizing?.enabled);
    const sizingBasis = sizing?.basis ?? "equity_pct";
    const sizingValue = sizing?.value ?? 10;
    const hasFixedCash = typeof sizing?.fixedCash === "number" && sizing.fixedCash > 0;
    const riskPctNeedsStopLoss = sizingEnabled && !hasFixedCash && sizingBasis === "risk_pct" && !risk.stopLoss.enabled;
    const takeProfitNeedsStopLoss = risk.takeProfit.enabled && risk.takeProfit.basis === "r_multiple" && !risk.stopLoss.enabled;
    const setSizing = (updates: Partial<NonNullable<typeof sizing>>) => builder.setPositionSizing(updates);
    return (
      <section className="se-risk-grid" id="strategy-risk-core" aria-label="핵심 손익·위험 관리">
        <div className={`se-risk-card${sizingEnabled ? " is-active" : ""}`}>
          <label className="se-risk-toggle">
            <input type="checkbox" checked={sizingEnabled} onChange={e => setSizing({ enabled: e.target.checked })} />
            <span className="ds-prose-sm">진입 비중</span>
          </label>
          <p className="ds-hint">한 번 진입할 때 투입할 금액·수량 기준</p>
          {sizingEnabled && (
            <div className="se-risk-controls se-risk-controls--wrap">
              <select
                className="ds-select"
                aria-label="진입 비중 기준"
                value={sizingBasis}
                disabled={hasFixedCash}
                onChange={e => {
                  const basis = e.target.value as NonNullable<typeof sizing>["basis"];
                  setSizing(basis === "atr_risk" ? { basis, fixedCash: null } : { basis });
                }}
              >
                <option value="equity_pct">계좌 평가금액+현금 비중 (%)</option>
                <option value="cash_pct">보유 현금 비중 (%)</option>
                <option value="fixed_qty">고정 주수</option>
                <option value="risk_pct">손절폭 기준 위험 (%)</option>
                <option value="atr_risk">ATR 위험 비율 (%)</option>
              </select>
              <span className="se-risk-unit-group">
                <input className="ds-input ds-num" type="number" min={0} aria-label="진입 비중 값" value={sizingValue} disabled={hasFixedCash} onChange={e => setSizing({ value: Number(e.target.value) })} />
                <span className="ds-caption">{sizingBasis === "fixed_qty" ? "주" : "%"}</span>
              </span>
              {sizingBasis === "atr_risk" ? (
                <>
                  <span className="inline-flex items-center gap-1 min-w-0">
                    <span className="ds-caption">ATR 기간</span>
                    <span className="se-risk-unit-group">
                      <input
                        className="ds-input ds-num"
                        type="number"
                        min={1}
                        step={1}
                        aria-label="진입 비중 ATR 기간"
                        value={sizing?.atrPeriod ?? 14}
                        onChange={e => setSizing({ atrPeriod: Math.max(1, Math.trunc(Number(e.target.value) || 14)) })}
                      />
                      <span className="ds-caption">봉</span>
                    </span>
                  </span>
                  <span className="inline-flex items-center gap-1 min-w-0">
                    <span className="ds-caption">ATR 배수</span>
                    <span className="se-risk-unit-group">
                      <input
                        className="ds-input ds-num"
                        type="number"
                        min={0.1}
                        step={0.1}
                        aria-label="진입 비중 ATR 배수"
                        value={sizing?.atrMultiplier ?? 2}
                        onChange={e => setSizing({ atrMultiplier: Number(e.target.value) })}
                      />
                      <span className="ds-caption">배</span>
                    </span>
                  </span>
                </>
              ) : (
                <span className="se-risk-unit-group">
                  <input className="ds-input ds-num" type="number" min={0} aria-label="고정 금액(선택)" placeholder="고정 금액(선택)" value={sizing?.fixedCash ?? ""} onChange={e => setSizing({ fixedCash: e.target.value === "" ? null : Number(e.target.value) })} />
                  <span className="ds-caption">원</span>
                </span>
              )}
              {hasFixedCash && (
                <span data-testid="core-sizing-fixed-cash-chip" className="se-smart-chip se-smart-chip--info">
                  고정 금액 우선 적용
                </span>
              )}
            </div>
          )}
          {riskPctNeedsStopLoss && (
            <div data-testid="core-risk-pct-needs-stoploss" className="se-smart-chip se-smart-chip--warn">
              <span>손절이 꺼져 있으면 0주(미진입)로 건너뛰어요</span>
              <button type="button" className="se-smart-chip-btn" onClick={quickStopLoss}>손절 5% 켜기</button>
            </div>
          )}
        </div>
        <div className={`se-risk-card${risk.stopLoss.enabled ? " is-active" : ""}`}>
          <label className="se-risk-toggle">
            <input type="checkbox" checked={risk.stopLoss.enabled} onChange={e => builder.setRisk({ stopLoss: { ...risk.stopLoss, enabled: e.target.checked } })} />
            <span className="ds-prose-sm">손절</span>
          </label>
          <p className="ds-hint">{risk.stopLoss.basis === "equity_pct" ? "계좌 전체 자본 대비 하락 시 청산" : risk.stopLoss.basis === "atr" ? "ATR×배수 하락 시 청산" : "진입가 대비 하락 시 청산"}</p>
          {risk.stopLoss.enabled && (
            <div className="se-risk-controls se-risk-controls--wrap">
              <select
                className="ds-select"
                aria-label="손절 기준"
                value={risk.stopLoss.basis ?? "entry_pct"}
                onChange={e => builder.setRisk({ stopLoss: setStopLossBasis(risk.stopLoss, e.target.value as StopLossBasisChoice) })}
              >
                <option value="entry_pct">진입가 대비 (%)</option>
                <option value="equity_pct">전체 자본 대비 (%)</option>
                <option value="atr">ATR 기준</option>
              </select>
              {risk.stopLoss.basis === "atr" ? (
                <>
                  <span className="inline-flex items-center gap-1 min-w-0">
                    <span className="ds-caption">기간</span>
                    <input className="ds-input ds-num" type="number" min={1} aria-label="손절 ATR 기간" value={risk.stopLoss.atrPeriod ?? 14} onChange={e => builder.setRisk({ stopLoss: setAtrField(risk.stopLoss, "atrPeriod", Number(e.target.value)) })} />
                    <span className="ds-caption">봉</span>
                  </span>
                  <span className="inline-flex items-center gap-1 min-w-0">
                    <span className="ds-caption">배수</span>
                    <input className="ds-input ds-num" type="number" min={0.1} step={0.1} aria-label="손절 ATR 배수" value={risk.stopLoss.atrMultiplier ?? 2} onChange={e => builder.setRisk({ stopLoss: setAtrField(risk.stopLoss, "atrMultiplier", Number(e.target.value)) })} />
                    <span className="ds-caption">배</span>
                  </span>
                </>
              ) : (
                <span className="se-risk-unit-group">
                  <input className="ds-input ds-num" type="number" min={0.1} max={100} step={0.1} aria-label="손절 퍼센트" value={risk.stopLoss.percent} onChange={e => builder.setRisk({ stopLoss: { ...risk.stopLoss, percent: Number(e.target.value) } })} />
                  <span className="ds-caption">%</span>
                </span>
              )}
            </div>
          )}
        </div>
        <div className={`se-risk-card${risk.takeProfit.enabled ? " is-active" : ""}`}>
          <label className="se-risk-toggle">
            <input type="checkbox" checked={risk.takeProfit.enabled} onChange={e => builder.setRisk({ takeProfit: { ...risk.takeProfit, enabled: e.target.checked } })} />
            <span className="ds-prose-sm">익절</span>
          </label>
          <p className="ds-hint">목표 수익률 도달 시 청산</p>
          {risk.takeProfit.enabled && (
            <div className="se-risk-controls se-risk-controls--wrap">
              <select
                className="ds-select"
                aria-label="익절 기준"
                value={takeProfitBasisOf(risk.takeProfit)}
                onChange={e => builder.setRisk({ takeProfit: setTakeProfitBasis(risk.takeProfit, e.target.value as TakeProfitBasisChoice) })}
              >
                <option value="entry_pct">진입가 대비 (%)</option>
                <option value="atr">ATR 기준</option>
                <option value="r_multiple">R배수</option>
              </select>
              {risk.takeProfit.basis === "atr" ? (
                <>
                  <span className="inline-flex items-center gap-1 min-w-0">
                    <span className="ds-caption">기간</span>
                    <input className="ds-input ds-num" type="number" min={1} aria-label="익절 ATR 기간" value={risk.takeProfit.atrPeriod ?? 14} onChange={e => builder.setRisk({ takeProfit: setAtrField(risk.takeProfit, "atrPeriod", Number(e.target.value)) })} />
                    <span className="ds-caption">봉</span>
                  </span>
                  <span className="inline-flex items-center gap-1 min-w-0">
                    <span className="ds-caption">배수</span>
                    <input className="ds-input ds-num" type="number" min={0.1} step={0.1} aria-label="익절 ATR 배수" value={risk.takeProfit.atrMultiplier ?? 2} onChange={e => builder.setRisk({ takeProfit: setAtrField(risk.takeProfit, "atrMultiplier", Number(e.target.value)) })} />
                    <span className="ds-caption">배</span>
                  </span>
                </>
              ) : risk.takeProfit.basis === "r_multiple" ? (
                <span className="se-risk-unit-group">
                  <input className="ds-input ds-num" type="number" min={0.1} step={0.1} aria-label="익절 R배수" value={risk.takeProfit.rMultiple ?? 2} onChange={e => builder.setRisk({ takeProfit: setAtrField(risk.takeProfit, "rMultiple", Number(e.target.value)) })} />
                  <span className="ds-caption">R</span>
                </span>
              ) : (
                <span className="se-risk-unit-group">
                  <input className="ds-input ds-num" type="number" min={0.1} max={200} step={0.1} aria-label="익절 퍼센트" value={risk.takeProfit.percent} onChange={e => builder.setRisk({ takeProfit: { ...risk.takeProfit, percent: Number(e.target.value) } })} />
                  <span className="ds-caption">%</span>
                </span>
              )}
              {takeProfitNeedsStopLoss && (
                <div role="alert" className="flex flex-wrap items-center gap-2">
                  <p className="ds-hint ds-backtest-danger-text">{TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE}</p>
                  <button type="button" className="se-smart-chip-btn" onClick={quickStopLoss}>손절 5% 켜기</button>
                </div>
              )}
            </div>
          )}
        </div>
        <div className={`se-risk-card${risk.trailingStop.enabled ? " is-active" : ""}`}>
          <label className="se-risk-toggle">
            <input type="checkbox" checked={risk.trailingStop.enabled} onChange={e => builder.setRisk({ trailingStop: { ...risk.trailingStop, enabled: e.target.checked } })} />
            <span className="ds-prose-sm">고점 추적(트레일링)</span>
          </label>
          <p className="ds-hint">진입 후 고점에서 설정 % 하락 시 청산</p>
          {risk.trailingStop.enabled && (
            <div className="se-risk-controls se-risk-controls--wrap">
              <select
                className="ds-select"
                aria-label="트레일링 기준"
                value={trailingBasisOf(risk.trailingStop)}
                onChange={e => builder.setRisk({ trailingStop: setTrailingBasis(risk.trailingStop, e.target.value as TrailingBasisChoice) })}
              >
                <option value="high_pct">고점 대비 (%)</option>
                <option value="atr">ATR 기준</option>
              </select>
              {risk.trailingStop.basis === "atr" ? (
                <>
                  <span className="inline-flex items-center gap-1 min-w-0">
                    <span className="ds-caption">기간</span>
                    <input className="ds-input ds-num" type="number" min={1} aria-label="트레일링 ATR 기간" value={risk.trailingStop.atrPeriod ?? 14} onChange={e => builder.setRisk({ trailingStop: setAtrField(risk.trailingStop, "atrPeriod", Number(e.target.value)) })} />
                    <span className="ds-caption">봉</span>
                  </span>
                  <span className="inline-flex items-center gap-1 min-w-0">
                    <span className="ds-caption">배수</span>
                    <input className="ds-input ds-num" type="number" min={0.1} step={0.1} aria-label="트레일링 ATR 배수" value={risk.trailingStop.atrMultiplier ?? 2} onChange={e => builder.setRisk({ trailingStop: setAtrField(risk.trailingStop, "atrMultiplier", Number(e.target.value)) })} />
                    <span className="ds-caption">배</span>
                  </span>
                </>
              ) : (
                <span className="se-risk-unit-group">
                  <input className="ds-input ds-num" type="number" min={0.1} max={100} step={0.1} aria-label="트레일링 퍼센트" value={risk.trailingStop.percent} onChange={e => builder.setRisk({ trailingStop: { ...risk.trailingStop, percent: Number(e.target.value) } })} />
                  <span className="ds-caption">%</span>
                </span>
              )}
              <span className="inline-flex items-center gap-1 min-w-0">
                <span className="ds-caption">강세장 폭 (선택, %)</span>
                <span className="se-risk-unit-group">
                  <input
                    className="ds-input ds-num"
                    type="number"
                    min={0}
                    max={100}
                    step={0.1}
                    aria-label="트레일링 강세장 폭"
                    value={risk.trailingStop.bullPercent ?? ""}
                    onChange={e => builder.setRisk({ trailingStop: { ...risk.trailingStop, bullPercent: e.target.value === "" ? null : Number(e.target.value) } })}
                  />
                  <span className="ds-caption">%</span>
                </span>
              </span>
              <span className="inline-flex items-center gap-1 min-w-0">
                <span className="ds-caption">작동 수익률 (선택, %)</span>
                <span className="se-risk-unit-group">
                  <input
                    className="ds-input ds-num"
                    type="number"
                    min={0}
                    max={100}
                    step={0.1}
                    aria-label="트레일링 작동 수익률"
                    value={risk.trailingStop.activationProfitPct ?? ""}
                    onChange={e => builder.setRisk({ trailingStop: { ...risk.trailingStop, activationProfitPct: e.target.value === "" ? null : Number(e.target.value) } })}
                  />
                  <span className="ds-caption">%</span>
                </span>
              </span>
            </div>
          )}
        </div>
      </section>
    );
  };
  const activeRiskCount = advancedRiskCount(state);
  const quickStopLoss = () => builder.setRisk({ stopLoss: applyDefaultStopLoss(state.risk).stopLoss });
  const quickReentryCooldown = () => builder.setRisk({ reentryCooldown: { enabled: true, bars: 3, after: "loss_exit" } });
  const runBacktest = async () => {
    if (formError) return report(formError);
    const snapshot = yaml; setBusy(true);
    try {
      if (!await validate() || current.current !== snapshot) return report("전략 내용을 확인한 뒤 다시 보내 주세요.");
      await writeHandoff(sessionStorage, snapshot, state.metadata.name, snapshot !== savedSource);
      router.push("/backtest?strategy_handoff=1");
    } catch {
      report("전략을 보내지 못했습니다. 연결과 브라우저 저장 공간을 확인해 주세요.");
    } finally {
      setBusy(false);
    }
  };
  const renderDrawer = () => (
    <div className="se-drawer-layer" onMouseDown={(event) => { if (event.target === event.currentTarget) setDrawerOpen(false); }}>
      <aside ref={drawerRef} className="se-drawer ds-card" role="dialog" aria-modal="true" aria-label="전략 목록">
        <div className="se-drawer-head">
          <h2 className="ds-prose-title">전략 목록 · 템플릿</h2>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm se-drawer-close" aria-label="서랍 닫기" onClick={() => setDrawerOpen(false)}>✕</button>
        </div>
        <div className="se-drawer-body se-stack">
          <h3 className="ds-prose-title">내 전략 ({myStrategies.length})</h3>
          {loading && <p>목록을 불러오는 중…</p>}
          {listError && <><p role="alert">{listError}</p><button className="ds-btn ds-btn--secondary" onClick={() => void refresh()}>목록 다시 불러오기</button></>}
          {!loading && !listError && myStrategies.length === 0 && <p className="ds-caption">저장한 전략이 없습니다.</p>}
          {myStrategies.map(item => (
            <button className="ds-btn ds-btn--secondary se-list-item" title={item.name} disabled={busy} key={item.id} onClick={() => { setDrawerOpen(false); request(() => void select(item.id, false)); }}>
              <span>{item.name}</span>
              <span className="ds-data-sm" aria-hidden="true">내 전략</span>
            </button>
          ))}

          <div className="se-divider" />
          <h3 className="ds-prose-title">검증된 전략 템플릿 ({filteredPresets.length})</h3>
          <div className="se-template-filters" role="group" aria-label="템플릿 분류">
            {TEMPLATE_FILTERS.map(filter => (
              <button
                key={filter.id}
                type="button"
                className={`ds-btn ds-btn--secondary ds-btn--sm${templateFilter === filter.id ? " is-active" : ""}`}
                aria-pressed={templateFilter === filter.id}
                onClick={() => setTemplateFilter(filter.id)}
              >
                {filter.label}
              </button>
            ))}
          </div>
          <input
            className="ds-input"
            type="search"
            aria-label="템플릿 검색"
            placeholder="템플릿 이름·설명 검색"
            value={templateQuery}
            onChange={e => setTemplateQuery(e.target.value)}
          />
          {filteredPresets.map(item => (
            <button disabled={busy} className="ds-btn ds-btn--secondary se-list-item se-template-item" title={item.name} key={item.id} onClick={() => { setDrawerOpen(false); request(() => void select(item.id, true)); }}>
              <span>{item.name}</span>
              {item.description && <span className="ds-caption se-template-desc">{item.description}</span>}
              <span className="ds-data-sm" aria-hidden="true">템플릿 · {TEMPLATE_FILTERS.find(f => f.id === templateFilterGroup(item.category))?.label}</span>
            </button>
          ))}
          {!loading && !listError && filteredPresets.length === 0 && <p className="ds-caption">조건에 맞는 템플릿이 없습니다.</p>}
          <div className="se-divider" />
          <button type="button" className="ds-btn ds-btn--secondary" disabled={busy} onClick={() => { setDrawerOpen(false); fileInput.current?.click(); }}>↑ YAML 불러오기</button>
        </div>
      </aside>
    </div>
  );

  return <section className="se-page" aria-label="전략 편집기">
    <header className="se-topbar">
      <div className="se-topbar-main">
        <label className="se-name-inline">
          <span className="sr-only">전략 이름</span>
          <input
            className="ds-input se-name-input"
            aria-label="전략 이름"
            value={state.metadata.name}
            placeholder="예: 내 볼린저 스윙"
            onChange={e => handleNameChange(e.target.value)}
          />
          <span className="se-name-edit" aria-hidden="true">✎</span>
        </label>
        <span className="se-topbar-status ds-caption" role="status" title={statusText} data-testid="strategy-save-status">{compactStatus}</span>
      </div>
      <div className="se-topbar-actions">
        <button type="button" className={`ds-btn ds-btn--sm ${dirty ? "ds-btn--primary" : "ds-btn--secondary"}`} disabled={busy || draft !== null} onClick={() => void save()}>{busy ? "처리 중…" : "저장"}</button>
        <button type="button" className={`ds-btn ds-btn--sm ${!dirty ? "ds-btn--primary" : "ds-btn--secondary"}`} disabled={busy || draft !== null} onClick={() => void runBacktest()}>백테스트 →</button>
        <button
          type="button"
          data-testid="strategy-send-to-wts"
          className="ds-btn ds-btn--secondary ds-btn--sm"
          disabled={busy || draft !== null}
          onClick={() => {
            if (formError) {
              report(formError);
              return;
            }
            const byteLength = new TextEncoder().encode(yaml).byteLength;
            if (byteLength > MAX_STRATEGY_HANDOFF_BYTES) {
              report(`전략 YAML 크기가 실매매 전달 한도(${Math.floor(MAX_STRATEGY_HANDOFF_BYTES / 1024)} KiB)를 초과했습니다. YAML 파일로 내보낸 뒤 실매매에서 불러와 주세요.`);
              return;
            }
            const url = buildWtsStrategyHandoffUrl(yaml, theme, window.location);
            window.open(url, "_blank", "noopener,noreferrer");
          }}
        >실매매로 ↗</button>
        <button
          ref={overflowButtonRef}
          type="button"
          className="ds-btn ds-btn--secondary ds-btn--sm se-overflow-btn"
          aria-label="더보기 메뉴"
          aria-haspopup="dialog"
          aria-expanded={menuOpen}
          onClick={() => setMenuOpen(open => !open)}
        >⋯</button>
      </div>
      {menuOpen && (
        <div ref={menuRef} className="se-menu ds-card" role="dialog" aria-label="더보기 메뉴">
          <button type="button" className="ds-btn ds-btn--ghost se-menu-item" onClick={() => { drawerTriggerRef.current = overflowButtonRef.current; setMenuOpen(false); setDrawerOpen(true); }}>전략 목록·템플릿 서랍 열기</button>
          <button type="button" className="ds-btn ds-btn--ghost se-menu-item" disabled={busy} onClick={() => { setMenuOpen(false); request(() => { fresh(); }); }}>새 전략</button>
          <button type="button" className="ds-btn ds-btn--ghost se-menu-item" onClick={() => { setMenuOpen(false); setTab("yaml"); setAdvancedOpen(true); setTimeout(() => document.getElementById("strategy-stage-yaml")?.scrollIntoView({ behavior: "smooth", block: "start" }), 40); }}>YAML 보기·복사·내보내기</button>
          <button type="button" className="ds-btn ds-btn--ghost se-menu-item" onClick={() => void copyOrExport(true)}>YAML 복사</button>
          <button type="button" className="ds-btn ds-btn--ghost se-menu-item" onClick={() => void copyOrExport(false)}>YAML 내보내기</button>
          <button type="button" className="ds-btn ds-btn--ghost se-menu-item" disabled={busy} onClick={() => { setMenuOpen(false); fileInput.current?.click(); }}>YAML 파일 불러오기</button>
          <button type="button" className="ds-btn ds-btn--ghost se-menu-item" onClick={() => { setMenuOpen(false); setTab("yaml"); setAdvancedOpen(true); setTimeout(() => document.getElementById("strategy-history-details")?.scrollIntoView({ behavior: "smooth", block: "center" }), 60); }}>버전 이력</button>
          <button type="button" className="ds-btn ds-btn--ghost se-menu-item" aria-expanded={menuDetailsOpen} onClick={() => setMenuDetailsOpen(open => !open)}>자세히</button>
          {menuDetailsOpen && (
            <div className="se-menu-details">
              <span className="ds-caption">파일 키</span>
              <code>{state.metadata.id || "(자동 생성 대기)"}</code>
              <span className="ds-caption">전체 상태: {statusText}</span>
            </div>
          )}
        </div>
      )}
    </header>
    {error && <div className="se-error-region" ref={errorRef} tabIndex={-1} role="alert"><p className="se-error">{error}</p></div>}

    <StrategyIntentSummaryCard
      state={state}
      check={check}
      checking={checking}
      activeTarget={activeTarget}
      onFocusTarget={handleFocusTarget}
      onAddStopLoss={quickStopLoss}
      onAddReentryCooldown={quickReentryCooldown}
      onValidate={() => void validate()}
      validating={checking}
    />
    <section
      className="ds-card se-exec-bar"
      data-testid="strategy-execution-timeframe-bar"
      aria-label="전략 실행 봉 주기"
    >
      <div className="se-exec-bar-head">
        <div>
          <span className="ds-label">전략 실행 봉 주기</span>
          <p className="ds-caption se-exec-desc">모든 기본 조건·지표와 차트 미리보기·백테스트의 기준 봉입니다.</p>
        </div>
        <div className="se-exec-tf-chips" role="group" aria-label="빠른 실행 봉 주기 선택">
          {QUICK_TIMEFRAMES.map((tf) => (
            <button
              key={tf}
              type="button"
              className={`ds-btn ds-btn--secondary ds-btn--sm${effectiveTimeframe === tf ? " is-active" : ""}`}
              aria-pressed={effectiveTimeframe === tf}
              onClick={() => handleTimeframeChange(tf)}
            >
              {STRATEGY_TIMEFRAME_OPTIONS.find((option) => option.value === tf)?.label ?? tf}
            </button>
          ))}
        </div>
        <select
          className="ds-select se-exec-tf-select"
          aria-label="전략 실행 봉 주기"
          value={effectiveTimeframe}
          onChange={(event) => handleTimeframeChange(event.target.value as CanonicalStrategyTimeframe)}
        >
          {STRATEGY_TIMEFRAME_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
      </div>
    </section>
    {message && <p className="se-toast" role="status">{message}</p>}

    <div className="se-mobile-switch" role="tablist" aria-label="편집 화면 전환">
      <button type="button" role="tab" aria-selected={mobilePane === "builder"} aria-controls="se-pane-builder" className={`se-segment-tab${mobilePane === "builder" ? " is-active" : ""}`} onClick={() => setMobilePane("builder")}>조건</button>
      <button type="button" role="tab" aria-selected={mobilePane === "chart"} aria-controls="se-pane-chart" className={`se-segment-tab${mobilePane === "chart" ? " is-active" : ""}`} onClick={() => setMobilePane("chart")}>차트</button>
    </div>

    <fieldset disabled={busy} className="se-fields"><legend className="sr-only">전략 정의</legend>
      <div className={`se-studio${advancedOpen && tab === "graph" ? " se-studio--graph" : ""}`} data-pane={mobilePane}>
        <div className="se-builder-pane" id="se-pane-builder" role="tabpanel" aria-label="조건 편집">
          {showStarters && !graphMode && (
            <section className="se-starter-panel" aria-label="새 전략 스타터 선택">
              <div className="se-starter-head">
                <strong>어떤 아이디어로 시작할까요?</strong>
                <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" onClick={() => { setStarterDismissed(true); setStarterOpen(false); }}>빈 전략으로 직접 시작</button>
              </div>
              <div className="se-starter-grid">
                {STARTER_CARDS.map(card => (
                  <button
                    key={card.kind}
                    type="button"
                    className="se-starter-card ds-btn ds-btn--secondary"
                    onClick={() => applyStarter(card.kind)}
                  >
                    <span className="se-starter-badge">{card.badge}</span>
                    <span className="se-starter-title">{card.title}</span>
                    <span className="ds-caption se-starter-desc">{card.description}</span>
                  </button>
                ))}
              </div>
            </section>
          )}

          {graphMode ? (
            <div className="se-card se-stack" id="strategy-stage-entry">{renderGraphPresetView()}</div>
          ) : (
            <>
              <section className="se-card se-stack se-stage-card" id="strategy-stage-entry">
                <h3 className="se-stage-title">① 언제 살까</h3>
                <ConditionBuilder
                  title="매수(진입) 조건"
                  stage="entry"
                  conditionGroup={state.entry}
                  indicators={state.indicators}
                  createIndicator={builder.createIndicator}
                  onAddIndicator={builder.addIndicator}
                  runtimeParams={state.algorithm.runtimeParams}
                  onAddCondition={builder.addEntryCondition}
                  onUpdateCondition={builder.updateEntryCondition}
                  onRemoveCondition={builder.removeEntryCondition}
                  onReorderConditions={builder.reorderEntryConditions}
                  onSetLogic={builder.setEntryLogic}
                  onChangeGroup={builder.setEntryGroup}
                  onOpenIndicatorCatalog={() => { setTab("entry"); setAdvancedOpen(true); window.setTimeout(() => document.getElementById("strategy-indicators")?.scrollIntoView({ behavior: "smooth", block: "start" }), 40); }}
                  onRemoveIndicator={builder.removeIndicator}
                  allConditionGroups={allConditionGroups}
                  eventFieldsEnabled
                  signalTimeframe={effectiveTimeframe}
                />
              </section>
              <section className="se-card se-stack se-stage-card" id="strategy-stage-exit">
                <h3 className="se-stage-title">② 언제 팔까</h3>
                <ConditionBuilder
                  title="매도(청산) 조건"
                  stage="exit"
                  conditionGroup={state.exit}
                  indicators={state.indicators}
                  createIndicator={builder.createIndicator}
                  onAddIndicator={builder.addIndicator}
                  runtimeParams={state.algorithm.runtimeParams}
                  onAddCondition={builder.addExitCondition}
                  onUpdateCondition={builder.updateExitCondition}
                  onRemoveCondition={builder.removeExitCondition}
                  onReorderConditions={builder.reorderExitConditions}
                  onSetLogic={builder.setExitLogic}
                  onChangeGroup={builder.setExitGroup}
                  onOpenIndicatorCatalog={() => { setTab("entry"); setAdvancedOpen(true); window.setTimeout(() => document.getElementById("strategy-indicators")?.scrollIntoView({ behavior: "smooth", block: "start" }), 40); }}
                  onRemoveIndicator={builder.removeIndicator}
                  allConditionGroups={allConditionGroups}
                  eventFieldsEnabled
                  signalTimeframe={effectiveTimeframe}
                />
              </section>
              <section className="se-card se-stack se-stage-card" id="strategy-stage-risk" aria-label="③ 위험 관리">
                <h3 className="se-stage-title">③ 위험 관리</h3>
                {!state.risk.stopLoss.enabled && (
                  <div className="se-missing-risk" role="status">
                    <div>
                      <strong>⚠ 손절이 없어요</strong>
                      <p className="ds-caption">진입가 대비 −5%에서 자동으로 청산하도록 추가할 수 있어요.</p>
                    </div>
                    <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={quickStopLoss}>손절 −5% 추가</button>
                  </div>
                )}
                {renderCoreRiskCards()}
                <details className="se-advanced-risk">
                  <summary>고급 위험·시간·주문 규칙 ({activeRiskCount}개 켜짐) 펼치기</summary>
                  <RiskManager
                    risk={state.risk}
                    riskErrors={builder.riskErrors}
                    onChange={builder.setRisk}
                    positionSizing={state.positionSizing}
                    onPositionSizingChange={builder.setPositionSizing}
                    maxPositionSize={state.maxPositionSize}
                    onMaxPositionSizeChange={builder.setMaxPositionSize}
                    watchBot={state.watchBot}
                    onWatchBotChange={builder.setWatchBot}
                    strategyOrder={state.strategyOrder}
                    onStrategyOrderChange={builder.setStrategyOrder}
                    orderErrors={builder.orderErrors}
                    hideCoreRules
                  />
                </details>
              </section>
            </>
          )}

          <details className="se-card se-advanced" open={advancedOpen} onToggle={event => setAdvancedOpen(event.currentTarget.open)}>
            <summary>고급 — 평가 시점·지표·보유 중 분할매매·구조도·매개변수·YAML</summary>
            {advancedOpen && (
              <div className="se-stack se-advanced-body">
                <nav className="se-advanced-tabs" aria-label="고급 편집 항목">
                  {advancedTabs.map(([id, label]) => (
                    <button
                      key={id}
                      type="button"
                      className={`se-tab${id === tab ? " is-active" : ""}`}
                      aria-pressed={id === tab}
                      onClick={() => setTab(id)}
                    >
                      {label}
                      {id === "trading" && tradingActiveCount > 0 && <span className="ds-badge ds-badge--muted">{tradingActiveCount}</span>}
                    </button>
                  ))}
                </nav>

                {tab === "entry" && (
                  <div className="se-stack" id="strategy-stage-advanced-entry">
                    <section className="se-stage-section" id="strategy-timing">
                      <EvaluationTriggerSelector entrypoints={state.algorithm.graph.entrypoints} onChange={builder.setGraphTriggers} />
                    </section>
                    <section className="se-stage-section" aria-label="지표">
                      {renderIndicatorBar()}
                      <div id="strategy-indicators">
                        <IndicatorSelector
                          signalTimeframe={effectiveTimeframe}
                          selectedIndicators={state.indicators}
                          onAddIndicator={builder.addIndicatorWithAutoConditions}
                          onUpdateIndicator={builder.updateIndicator}
                          onRemoveIndicator={builder.removeIndicator}
                          createIndicator={builder.createIndicator}
                          strategyGoal={state.metadata.description}
                          entry={state.entry}
                          trading={state.trading}
                          exit={state.exit}
                          graph={state.algorithm.graph}
                          onOpenStage={openStage}
                          runtimeParams={state.algorithm.runtimeParams}
                        />
                      </div>
                    </section>
                  </div>
                )}
                {tab === "trading" && (
                  <div className="se-stack" id="strategy-stage-trading">
                    {graphMode ? renderGraphPresetView() : (
                      <ConditionBuilder
                        title="보유 중 분할매매 조건"
                        stage="trading"
                        conditionGroup={state.trading ?? { logic: "AND", conditions: [] }}
                        indicators={state.indicators}
                        createIndicator={builder.createIndicator}
                        onAddIndicator={builder.addIndicator}
                        runtimeParams={state.algorithm.runtimeParams}
                        onAddCondition={builder.addTradingCondition}
                        onUpdateCondition={builder.updateTradingCondition}
                        onRemoveCondition={builder.removeTradingCondition}
                        onReorderConditions={builder.reorderTradingConditions}
                        onSetLogic={builder.setTradingLogic}
                        onChangeGroup={builder.setTradingGroup}
                        onOpenIndicatorCatalog={() => { setTab("entry"); setAdvancedOpen(true); window.setTimeout(() => document.getElementById("strategy-indicators")?.scrollIntoView({ behavior: "smooth", block: "start" }), 40); }}
                        onRemoveIndicator={builder.removeIndicator}
                        allConditionGroups={allConditionGroups}
                        eventFieldsEnabled
                        signalTimeframe={effectiveTimeframe}
                      />
                    )}
                  </div>
                )}
                {tab === "graph" && (
                  <div className="se-stack" id="strategy-stage-graph">
                    <GraphEditor state={state} onChange={builder.loadState} onDraftError={setFormError} focusNodeId={focusedNodeId} />
                  </div>
                )}
                {tab === "params" && (
                  <div className="se-stack" id="strategy-stage-params">
                    <DefinitionEditor state={state} onChange={builder.loadState} onDraftError={setFormError} />
                  </div>
                )}
                {tab === "yaml" && (
                  <div className="se-stack" id="strategy-stage-yaml">
                    <h3 className="ds-prose-title">YAML 원문 · 버전 이력</h3>
                    <p className="ds-hint">폼에서 표현하지 못하는 항목은 원문에 보존합니다. YAML을 고친 뒤 적용하세요. 주석·공백은 편집 후 달라질 수 있습니다.</p>
                    <label>전략 YAML<textarea disabled={busy} className="ds-input se-yaml" aria-label="전략 YAML" spellCheck={false} rows={20} value={draft ?? yaml} onChange={e => setDraft(e.target.value)} /></label>
                    <div className="se-row">
                      <button className="ds-btn ds-btn--secondary" disabled={busy || draft === null} onClick={() => void open(draft!, artifact, false)}>YAML 적용</button>
                      <button className="ds-btn ds-btn--secondary" disabled={draft === null} onClick={() => setDraft(null)}>YAML 수정 취소</button>
                      <button className="ds-btn ds-btn--secondary" onClick={() => void copyOrExport(true)}>YAML 복사</button>
                      <button className="ds-btn ds-btn--secondary" onClick={() => void copyOrExport(false)}>파일 내보내기</button>
                    </div>
                    {artifact && !artifact.readonly && artifact.source_sha256 && (
                      <details id="strategy-history-details">
                        <summary>버전 이력 · 비교 · 복원</summary>
                        <StrategyHistoryPanel strategyId={artifact.storage_id} currentYaml={yaml} expectedSha256={artifact.source_sha256} disabled={busy || dirty} onRestored={restored => void open(restored.yaml, restored)} />
                      </details>
                    )}
                  </div>
                )}
                {tab === "metadata" && (
                  <div className="se-stack" id="strategy-stage-metadata">
                    <div className="se-id-box">
                      <div className="se-row">
                        <span className="ds-label">파일 키</span>
                        <code>{state.metadata.id || "(자동 생성)"}</code>
                        <button
                          type="button"
                          className="ds-btn ds-btn--secondary ds-btn--sm"
                          aria-expanded={idManualOpen}
                          onClick={() => setIdManualOpen(open => !open)}
                        >
                          {idManualOpen ? "파일 키 직접 지정 닫기" : "파일 키 직접 지정"}
                        </button>
                      </div>
                      {idManualOpen && (
                        <label>
                          저장 이름 (영문·숫자·밑줄)
                          <input
                            className="ds-input"
                            value={state.metadata.id}
                            onChange={e => builder.setMetadata({ id: e.target.value })}
                          />
                        </label>
                      )}
                    </div>
                    <MetadataEditor metadata={state.metadata} onChange={builder.setMetadata} />
                  </div>
                )}
              </div>
            )}
          </details>
        </div>

        <aside className="se-preview-pane se-card se-signal-card" id="se-pane-chart" role="tabpanel" aria-label="차트에서 확인">
          <SignalPreviewPanel
            yaml={yaml}
            previewable={canPreviewSignals}
            disabled={busy || draft !== null || Boolean(formError)}
            initial={previewInitial}
            autoRun={autoPreview}
            onAutoRunChange={setAutoPreview}
            showQuickPicks
            showPeriodPresets
          />
        </aside>
      </div>
    </fieldset>
    {drawerOpen && renderDrawer()}
    <input ref={fileInput} className="sr-only se-file-input" aria-label="YAML 파일 가져오기" type="file" accept=".yaml,.yml" disabled={busy} onChange={e => { const file = e.target.files?.[0]; if (file) request(() => void file.text().then(source => open(source, null)).catch(() => report("파일을 읽지 못했습니다."))); e.target.value = ""; }} />
    <dialog ref={guard} aria-labelledby="se-guard-title" onCancel={(event) => { event.preventDefault(); pending.current = null; guard.current?.close(); returnFocus.current?.focus(); }}><h2 id="se-guard-title">작성 중인 내용이 있습니다</h2><p>이동하기 전에 저장할 수 있습니다.</p><div className="se-row"><button className="ds-btn ds-btn--secondary" onClick={() => { closeGuard(); pending.current = null; }}>계속 편집</button><button className="ds-btn ds-btn--secondary" onClick={() => { closeGuard(); bypassUnloadRef.current = true; const action = pending.current; pending.current = null; action?.(); }}>저장하지 않고 이동</button><button className="ds-btn ds-btn--primary" onClick={async () => { if (await save()) { closeGuard(); bypassUnloadRef.current = true; const action = pending.current; pending.current = null; action?.(); } }}>저장 후 이동</button></div></dialog>
  </section>;
}
