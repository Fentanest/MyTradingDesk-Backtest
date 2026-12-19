"use client";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { writeHandoff } from "@/lib/strategy-editor/handoff";
import { useRouter } from "next/navigation";
import { useStrategyBuilder, INITIAL_STATE } from "@/hooks/useStrategyBuilder";
import { listStrategies, getStrategyYaml, saveStrategyYaml, type StrategyYamlArtifact } from "@/lib/api/strategies";
import { getTemplate, listTemplates, createStrategyValidationSession, downloadBlob } from "@/lib/api/files";
import { ApiError } from "@/lib/api/client";
import { editDocument, openDocument } from "@/lib/strategy-editor/edit-document";
import { buildYamlString, builderYamlErrorText, type BuilderState } from "@/lib/strategy-editor/document";
import type { StrategyCheckResult } from "@/types/file";
import { IndicatorSelector } from "./editors/IndicatorSelector";
import { ConditionBuilder } from "./editors/ConditionBuilder";
import { RiskManager } from "./editors/RiskManager";
import { MetadataEditor } from "./editors/MetadataEditor";
import { EvaluationTriggerSelector } from "./editors/EvaluationTriggerSelector";
import { StrategyHistoryPanel } from "./StrategyHistoryPanel";
import { StrategyCompatibilityPanel } from "./StrategyCompatibilityPanel";
import { createAutoChecker } from "@/lib/strategy-editor/auto-check";
import { GraphEditor } from "./GraphEditor";
import { DefinitionEditor } from "./DefinitionEditor";
import { SignalPreviewPanel } from "@/components/charts/SignalPreviewPanel";
import { strategyEditorDirty, strategyEditorStatusText } from "@/lib/strategy-editor/editor-status";

const tabs = [["timing","평가 시점"],["indicators","지표"],["entry","진입 조건"],["trading","보유 중 조건"],["exit","청산 조건"],["risk","위험 관리"],["metadata","전략 정보"],["graph","노드·연결"],["params","매개변수·상태"]] as const;
type Tab = typeof tabs[number][0];
export function StrategyEditor() {
  const builder = useStrategyBuilder(), state = builder.state;
  const router = useRouter();
  const initialSource = useMemo(() => buildYamlString(INITIAL_STATE), []);
  const [tab, setTab] = useState<Tab>("metadata");
  const [base, setBase] = useState<{ source: string; state: BuilderState } | null>(null);
  const [artifact, setArtifact] = useState<StrategyYamlArtifact | null>(null);
  const [savedSource, setSavedSource] = useState(initialSource);
  const [items, setItems] = useState<{ id: string; name: string }[]>([]), [presets, setPresets] = useState<typeof items>([]);
  const displayItems = useMemo(() => {
    const custom = items.filter(item => !presets.some(preset => preset.id === item.id)).sort((a, b) => a.name.localeCompare(b.name, "ko"));
    let index = 0;
    return items.map(item => presets.some(preset => preset.id === item.id) ? item : custom[index++]);
  }, [items, presets]);
  const [listError, setListError] = useState(""), [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false), [message, setMessage] = useState(""), [error, setError] = useState("");
  const [formError, setFormError] = useState("");
  const [check, setCheck] = useState<StrategyCheckResult | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const guard = useRef<HTMLDialogElement>(null), errorRef = useRef<HTMLDivElement>(null), pending = useRef<(() => void) | null>(null), returnFocus = useRef<HTMLElement | null>(null);
  const session = useRef(createStrategyValidationSession()), openSeq = useRef(0), openGenRef = useRef(0), consumedOpenGenRef = useRef(0);
  const yaml = useMemo(() => base ? editDocument(base.source, base.state, state) : buildYamlString(state), [base, state]);
  const dirty = strategyEditorDirty(yaml, savedSource, draft);
  const current = useRef(yaml); current.current = yaml;
  const seenYamlRef = useRef(yaml);
  useEffect(() => {
    if (yaml === seenYamlRef.current) return; // effect re-run (StrictMode) without a yaml change
    seenYamlRef.current = yaml;
    if (openGenRef.current > consumedOpenGenRef.current) { consumedOpenGenRef.current = openGenRef.current; return; } // open() just loaded this yaml
    session.current.invalidate(); setCheck(null); setMessage(""); setError("");
  }, [yaml]);
  // 500ms debounced automatic check of the current YAML (the manual button below stays).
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
    if (!dirty) return action();
    pending.current = action; returnFocus.current = document.activeElement as HTMLElement; guard.current?.showModal();
  }, [dirty]);
  function closeGuard() { guard.current?.close(); returnFocus.current?.focus(); }
  useEffect(() => {
    const unload = (e: BeforeUnloadEvent) => { if (dirty) e.preventDefault(); };
    const click = (e: MouseEvent) => { const link = (e.target as Element).closest?.("a[href]") as HTMLAnchorElement | null; if (dirty && link && !e.ctrlKey && !e.metaKey && link.target !== "_blank") { e.preventDefault(); request(() => { window.location.href = link.href; }); } };
    window.addEventListener("beforeunload", unload); document.addEventListener("click", click, true);
    return () => { window.removeEventListener("beforeunload", unload); document.removeEventListener("click", click, true); openSeq.current++; session.current.invalidate(); };
  }, [dirty, request]);
  async function open(source: string, next: StrategyYamlArtifact | null, loaded = true) {
    const sequence = ++openSeq.current; setBusy(true); setError("");
    try {
      const parsed = openDocument(source);
      if (!loaded && next?.id !== parsed.metadata.id) next = null;
      const result = await session.current.check(source, "document", "rust");
      if (sequence !== openSeq.current) return;
      setCheck(result);
      if (!result?.document?.valid) throw new Error(result?.document ? "전략 내용을 확인해 주세요. 오류 상세에서 위치를 확인할 수 있습니다." : "전략을 확인하지 못했습니다. 연결을 확인하고 다시 적용해 주세요.");
      if (editDocument(source, parsed, parsed) !== current.current) openGenRef.current++; builder.loadState(parsed); setBase({ source, state: parsed }); setArtifact(next); setSavedSource(loaded ? source : savedSource); setDraft(null); setFormError(""); setCheck(result); setMessage("전략을 열었습니다.");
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
    if (artifact?.readonly && state.metadata.id === artifact.id) { report("프리셋을 바꾸려면 새 저장 이름을 입력해 주세요."); setTab("metadata"); return false; }
    const snapshot = yaml; setBusy(true); setError("");
    try {
      if (!await validate() || current.current !== snapshot) { report("전략 내용을 확인한 뒤 다시 저장해 주세요."); return false; }
      const result = await saveStrategyYaml(state.metadata.id, snapshot, artifact && artifact.storage_id === state.metadata.id && !artifact.readonly ? artifact.source_sha256 : null);
      if (current.current !== snapshot) return false;
      setArtifact(result.data); setSavedSource(snapshot); setMessage("전략을 저장했습니다."); void refresh(); return true;
    } catch (e) { report(e instanceof ApiError && e.statusCode === 409 ? "다른 곳에서 바뀌었거나 같은 이름의 전략이 있습니다. 새 저장 이름으로 저장하거나 다시 불러오세요." : "저장하지 못했습니다. 연결을 확인한 뒤 다시 시도해 주세요."); return false; }
    finally { setBusy(false); }
  }
  function fresh() { ++openSeq.current; session.current.invalidate(); builder.reset(); setArtifact(null); setBase(null); setSavedSource(initialSource); setDraft(null); setFormError(""); setTab("metadata"); setError(""); }
  async function copyOrExport(copy: boolean) {
    if (formError) return report(formError);
    if (draft !== null) return report("YAML 수정 내용을 먼저 적용해 주세요.");
    try { if (copy) await navigator.clipboard.writeText(yaml); else downloadBlob(new Blob([yaml], { type: "application/yaml" }), `${state.metadata.id || "strategy"}.kis.yaml`); setMessage(copy ? "YAML을 복사했습니다." : "YAML 파일을 내보냈습니다."); } catch { report("복사하지 못했습니다. YAML을 선택해 직접 복사해 주세요."); }
  }
  const fileInput = useRef<HTMLInputElement>(null);
  const graphMode = state.algorithm.builderMode === "algorithm_graph";
  const statusText = strategyEditorStatusText(artifact, dirty);
  return <section className="se-page" aria-label="전략 편집기">
    <header className="se-header"><div><span className="ds-eyebrow">전략 작성</span><h1 className="ds-prose-h1">전략 편집기</h1><p>조건을 만들고 저장한 뒤 과거 데이터로 시험하세요.</p></div><div className="se-row"><button className="ds-btn ds-btn--secondary" disabled={busy} onClick={() => request(fresh)}>새 전략</button><button className="ds-btn ds-btn--primary" disabled={busy} onClick={() => void save()}>{busy ? "처리 중…" : "저장"}</button><button className="ds-btn ds-btn--secondary" disabled={busy || draft !== null} onClick={async () => {
      if (formError) return report(formError);
      const snapshot = yaml; setBusy(true);
      try { if (!await validate() || current.current !== snapshot) return report("전략 내용을 확인한 뒤 다시 보내 주세요."); await writeHandoff(sessionStorage, snapshot, state.metadata.name, snapshot !== savedSource); router.push("/backtest?strategy_handoff=1"); }
      catch { report("전략을 보내지 못했습니다. 연결과 브라우저 저장 공간을 확인해 주세요."); } finally { setBusy(false); }
    }}>이 전략으로 백테스트</button></div></header>
    <div className="se-status" role="status">{statusText}{message && ` · ${message}`}</div>
    <div className={error ? "se-error-region" : undefined} ref={errorRef} tabIndex={-1} role={error ? "alert" : undefined}>{error && <p className="se-error">{error}</p>}</div>
    <div className="se-layout"><aside className="se-card se-stack" aria-label="전략 목록"><h2>전략 목록</h2>{loading && <p>목록을 불러오는 중…</p>}{listError && <><p role="alert">{listError}</p><button className="ds-btn ds-btn--secondary" onClick={() => void refresh()}>목록 다시 불러오기</button></>}{!loading && !listError && !items.length && <p>저장한 전략이 없습니다.</p>}{displayItems.map(item => <button className="ds-btn ds-btn--secondary se-list-item" title={item.name} disabled={busy} key={item.id} onClick={() => request(() => void select(item.id, false))}><span>{item.name}</span><span className="ds-data-sm" aria-hidden="true">{presets.some(preset => preset.id === item.id) ? "프리셋" : "내 전략"}</span></button>)}<h2>프리셋으로 시작</h2>{presets.map(item => <button disabled={busy} className="ds-btn ds-btn--secondary se-list-item" title={item.name} key={item.id} onClick={() => request(() => void select(item.id, true))}><span>{item.name}</span></button>)}<button type="button" className="ds-btn ds-btn--secondary" disabled={busy} onClick={() => fileInput.current?.click()}>YAML 파일 선택</button><input ref={fileInput} className="sr-only" aria-label="YAML 파일 가져오기" type="file" accept=".yaml,.yml" disabled={busy} onChange={e => { const file = e.target.files?.[0]; if (file) request(() => void file.text().then(source => open(source, null)).catch(() => report("파일을 읽지 못했습니다."))); e.target.value = ""; }} /></aside>
    <div className="se-card se-stack"><nav className="se-tabs" aria-label="전략 편집 항목">{tabs.map(([id,label]) => <button key={id} type="button" className={`ds-btn ${id === tab ? "ds-btn--primary" : "ds-btn--secondary"}`} aria-pressed={id === tab} onClick={() => setTab(id)}>{label}</button>)}</nav>
      <fieldset disabled={busy} className="se-fields"><legend className="sr-only">전략 정의</legend>
      {tab === "metadata" && <div className="se-stack"><label>저장 이름 (영문·숫자·밑줄)<input value={state.metadata.id} onChange={e => builder.setMetadata({ id: e.target.value })} /></label><MetadataEditor metadata={state.metadata} onChange={builder.setMetadata} /></div>}
      {tab === "timing" && <EvaluationTriggerSelector entrypoints={state.algorithm.graph.entrypoints} onChange={builder.setGraphTriggers} />}
      {tab === "indicators" && (graphMode ? <p>가져온 연결을 보존합니다. 지표 노드는 노드·연결에서 편집하세요.</p> : <IndicatorSelector signalTimeframe={state.signalTimeframe} selectedIndicators={state.indicators} onAddIndicator={builder.addIndicatorWithAutoConditions} onUpdateIndicator={builder.updateIndicator} onRemoveIndicator={builder.removeIndicator} createIndicator={builder.createIndicator} strategyGoal={state.metadata.description} entry={state.entry} trading={state.trading} exit={state.exit} graph={state.algorithm.graph} onOpenStage={setTab} runtimeParams={state.algorithm.runtimeParams} />)}
      {(tab === "entry" || tab === "trading" || tab === "exit") && (graphMode ? <p>조건 노드는 노드·연결에서 편집하세요. 원래 연결과 상태를 유지합니다.</p> : <ConditionBuilder title={tabs.find(t => t[0] === tab)![1]} stage={tab} conditionGroup={state[tab] ?? { logic: "AND", conditions: [] }} indicators={state.indicators} createIndicator={builder.createIndicator} onAddIndicator={builder.addIndicator} runtimeParams={state.algorithm.runtimeParams} onAddCondition={tab === "entry" ? builder.addEntryCondition : tab === "exit" ? builder.addExitCondition : builder.addTradingCondition} onUpdateCondition={tab === "entry" ? builder.updateEntryCondition : tab === "exit" ? builder.updateExitCondition : builder.updateTradingCondition} onRemoveCondition={tab === "entry" ? builder.removeEntryCondition : tab === "exit" ? builder.removeExitCondition : builder.removeTradingCondition} onReorderConditions={tab === "entry" ? builder.reorderEntryConditions : tab === "exit" ? builder.reorderExitConditions : builder.reorderTradingConditions} onSetLogic={tab === "entry" ? builder.setEntryLogic : tab === "exit" ? builder.setExitLogic : builder.setTradingLogic} onChangeGroup={tab === "entry" ? builder.setEntryGroup : tab === "exit" ? builder.setExitGroup : builder.setTradingGroup} eventFieldsEnabled />)}
      {tab === "risk" && <RiskManager risk={state.risk} riskErrors={builder.riskErrors} onChange={builder.setRisk} positionSizing={state.positionSizing} onPositionSizingChange={builder.setPositionSizing} maxPositionSize={state.maxPositionSize} onMaxPositionSizeChange={builder.setMaxPositionSize} watchBot={state.watchBot} onWatchBotChange={builder.setWatchBot} strategyOrder={state.strategyOrder} onStrategyOrderChange={builder.setStrategyOrder} orderErrors={builder.orderErrors} />}
      {tab === "graph" && <GraphEditor state={state} onChange={builder.loadState} onDraftError={setFormError} />}{tab === "params" && <DefinitionEditor state={state} onChange={builder.loadState} onDraftError={setFormError} />}
      </fieldset>
      <details><summary>차트 신호 미리보기</summary><SignalPreviewPanel yaml={yaml} disabled={busy || draft !== null || Boolean(formError)} /></details>
      {artifact && !artifact.readonly && artifact.source_sha256 && <details><summary>버전 이력 · 비교 · 복원</summary><StrategyHistoryPanel strategyId={artifact.storage_id} currentYaml={yaml} expectedSha256={artifact.source_sha256} disabled={busy || dirty} onRestored={restored => void open(restored.yaml, restored)} /></details>}
      <details><summary>YAML 보기·붙여넣기·내보내기</summary><p>폼에서 표현하지 못하는 항목은 원문에 보존합니다. YAML을 고친 뒤 적용하세요. 주석·공백은 편집 후 달라질 수 있습니다.</p><label>전략 YAML<textarea disabled={busy} className="se-yaml" spellCheck={false} rows={20} value={draft ?? yaml} onChange={e => setDraft(e.target.value)} /></label><div className="se-row"><button className="ds-btn ds-btn--primary" disabled={busy || draft === null} onClick={() => void open(draft!, artifact, false)}>YAML 적용</button><button className="ds-btn ds-btn--secondary" disabled={draft === null} onClick={() => setDraft(null)}>YAML 수정 취소</button><button className="ds-btn ds-btn--secondary" onClick={() => void copyOrExport(true)}>YAML 복사</button><button className="ds-btn ds-btn--secondary" onClick={() => void copyOrExport(false)}>파일 내보내기</button></div></details>
      <StrategyCompatibilityPanel check={check} checking={checking} />
      <div className="se-stack"><button className="ds-btn ds-btn--secondary" disabled={busy || draft !== null} onClick={() => void validate()}>저장 가능 여부 확인</button><p role="status">{check?.document ? check.document.valid ? "저장할 수 있습니다. 백테스트 설정에서 실행 가능 여부를 확인합니다." : "전략 내용을 확인해 주세요." : check?.execution?.status === "unavailable" ? "저장 가능 여부를 확인하지 못했습니다. 연결을 확인하고 다시 시도해 주세요." : "아직 확인하지 않았습니다."}</p>{(check?.document?.first_error || check?.execution?.first_error) && <details><summary>오류 상세</summary><pre>{JSON.stringify(check.document?.first_error ?? check.execution?.first_error, null, 2)}</pre></details>}</div>
    </div></div>
    <dialog ref={guard} onCancel={() => { pending.current = null; returnFocus.current?.focus(); }}><h2>작성 중인 내용이 있습니다</h2><p>이동하기 전에 저장할 수 있습니다.</p><div className="se-row"><button className="ds-btn ds-btn--secondary" onClick={() => { closeGuard(); pending.current = null; }}>계속 편집</button><button className="ds-btn ds-btn--secondary" onClick={() => { closeGuard(); pending.current?.(); pending.current = null; }}>저장하지 않고 이동</button><button className="ds-btn ds-btn--primary" onClick={async () => { if (await save()) { closeGuard(); pending.current?.(); pending.current = null; } }}>저장 후 이동</button></div></dialog>
  </section>;
}
