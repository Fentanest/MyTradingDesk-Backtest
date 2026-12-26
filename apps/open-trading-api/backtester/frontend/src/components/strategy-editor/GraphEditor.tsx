"use client";
import { useEffect, useRef, useState } from "react";
import { createInitialAlgorithmState, graphToStageBuilder, type GraphToStageReason } from "@/generated/frontend-shared/strategy/algorithmGraph";
import { GRAPH_TRIGGER_DEFINITIONS } from "@/generated/frontend-shared/strategy/runtimeSupport";
import {
  ALL_INDICATORS,
  CANDLE_REFERENCE_OPTIONS,
  SERIES_TARGET_OPTIONS,
  SERIES_TIMEFRAME_OPTIONS,
  getIndicatorById,
} from "@/generated/frontend-shared/strategy/constants";
import { GraphCanvas, autoLayout, BRANCH_LABELS } from "./GraphCanvas";
import { DEFAULT_GRAPH_VIEWPORT, NODE_KIND_LABELS, computeFitCanvas } from "@/lib/strategy-editor/graph-fit";
import { summarizeGraphNodeTitle } from "@/lib/strategy-editor/graph-node-summary";
import { paramLabelKo } from "@/lib/strategy-editor/paramLabels";
import type { BuilderState, BuilderAlgorithmNode, BuilderAlgorithmNodeKind, BuilderAlgorithmEdgeBranch, IndicatorParam } from "@/generated/frontend-shared/strategy/builder-types";

const titles: Record<string, string> = { "Entry Logic": "진입 조건 결합", "Trading Logic": "보유 중 조건 결합", "Exit Logic": "청산 조건 결합", "Risk Rules": "위험 규칙", "Bar Close Trigger": "봉 마감", "Buy Action": "매수", "Trading Action": "보유 중 행동", "Position State": "보유 상태", "Sell Action": "매도" };
export const DEFAULT_NODE_DATA: Record<BuilderAlgorithmNodeKind, Record<string, unknown>> = {
  trigger: { trigger: "bar_close" }, indicator: { indicator_id: "sma", alias: "average", params: { period: 20 }, series_target: "self", series_timeframe: "context", candle_reference: "last_closed" },
  condition: { mode: "expression", expression: "close > open" }, state: { state_action: "write", variable: "anchor", write_mode: "overwrite", write_expression: "close" },
  action: { action: "buy" }, risk: { rule: "time_stop", max_bars: 10 }, flow: { flow: "if" },
};

function stripCandlePrefix(indicatorId: string): string {
  return indicatorId.startsWith("candle_") ? indicatorId.slice("candle_".length) : indicatorId;
}

const STRUCTURED_CONDITION_KEYS = [
  "operator",
  "logic",
  "condition_count",
  "negate",
  "compare_scalar",
  "compare_operation",
  "lookback_bars",
  "slope_bars",
  "temporal_kind",
  "temporal_bars",
] as const;

export function toExpressionConditionData(
  data: Record<string, unknown> | undefined,
  expression: string,
): Record<string, unknown> {
  const next: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(data ?? {})) {
    if (
      key.startsWith("left_") ||
      key.startsWith("right_") ||
      key.startsWith("low_") ||
      key.startsWith("high_") ||
      (STRUCTURED_CONDITION_KEYS as readonly string[]).includes(key)
    ) {
      continue;
    }
    next[key] = value;
  }
  next.mode = "expression";
  next.expression = expression;
  return next;
}

function PreservedOption({ value, known }: { value: string; known: readonly string[] }) {
  if (!value || known.includes(value)) return null;
  return <option value={value}>{value} (현재 값)</option>;
}

function IndicatorNodeFields({
  node,
  updateNode,
}: {
  node: BuilderAlgorithmNode;
  updateNode: (updates: Partial<BuilderAlgorithmNode>) => void;
}) {
  const data = (node.data ?? {}) as Record<string, unknown>;
  const rawIndicatorId = String(data.indicator_id ?? "");
  const indicatorId = stripCandlePrefix(rawIndicatorId);
  const definition = getIndicatorById(indicatorId);
  const params = (data.params && typeof data.params === "object" && !Array.isArray(data.params)
    ? data.params
    : {}) as Record<string, unknown>;
  const setData = (updates: Record<string, unknown>) => updateNode({ data: { ...data, ...updates } });
  const setParam = (name: string, value: unknown) => setData({ params: { ...params, [name]: value } });
  const renderParam = (param: IndicatorParam) => {
    const current = params[param.name] ?? param.default;
    const label = paramLabelKo(param.name);
    if (param.options && param.options.length > 0) {
      return (
        <label key={param.name}>
          {label.label}
          <select
            className="ds-select"
            value={String(current)}
            title={param.description ?? label.hint}
            onChange={(event) => setParam(param.name, event.target.value)}
          >
            <PreservedOption value={String(current)} known={param.options.map((option) => option.value)} />
            {param.options.map((option) => (
              <option key={option.value} value={option.value}>{option.label}</option>
            ))}
          </select>
        </label>
      );
    }
    if (param.type === "number") {
      return (
        <label key={param.name}>
          {label.label}
          <input
            className="ds-input"
            type="number"
            value={typeof current === "number" || typeof current === "string" ? current : String(current ?? "")}
            min={param.min}
            max={param.max}
            step={param.step ?? 1}
            title={param.description ?? label.hint}
            onChange={(event) => {
              const raw = event.target.value;
              setParam(param.name, raw === "" ? "" : Number(raw));
            }}
          />
        </label>
      );
    }
    return (
      <label key={param.name}>
        {label.label}
        <input
          className="ds-input"
          value={String(current ?? "")}
          title={param.description ?? label.hint}
          onChange={(event) => setParam(param.name, event.target.value)}
        />
      </label>
    );
  };
  const seriesTarget = String(data.series_target ?? "self");
  const seriesTimeframe = String(data.series_timeframe ?? "context");
  const candleReference = String(data.candle_reference ?? "last_closed");
  const output = String(data.output ?? definition?.defaultOutput ?? "value");
  return (
    <>
      <div className="se-grid-2">
        <label>
          지표 종류
          <select
            className="ds-select"
            value={indicatorId}
            onChange={(event) => {
              const nextId = event.target.value;
              const nextDef = getIndicatorById(nextId);
              const storedId = nextDef?.category === "candlestick" ? `candle_${nextId}` : nextId;
              const nextParams = Object.fromEntries((nextDef?.params ?? []).map((param) => [param.name, param.default]));
              setData({
                indicator_id: storedId,
                params: nextParams,
                output: nextDef?.defaultOutput ?? "value",
              });
            }}
          >
            <PreservedOption value={indicatorId} known={ALL_INDICATORS.map((item) => item.id)} />
            {ALL_INDICATORS.map((item) => (
              <option key={item.id} value={item.id}>{item.nameKo} ({item.id})</option>
            ))}
          </select>
        </label>
        <label>
          지표 별칭
          <input
            className="ds-input"
            value={String(data.alias ?? "")}
            onChange={(event) => setData({ alias: event.target.value })}
          />
        </label>
      </div>
      {definition && definition.params.length > 0 && (
        <div className="se-grid-2">
          {definition.params.map(renderParam)}
        </div>
      )}
      <div className="se-grid-2">
        <label>
          출력값
          <select
            className="ds-select"
            value={output}
            onChange={(event) => setData({ output: event.target.value })}
          >
            <PreservedOption value={output} known={(definition?.outputs ?? []).map((item) => item.id)} />
            {(definition?.outputs ?? [{ id: "value", name: "값" }]).map((item) => (
              <option key={item.id} value={item.id}>{item.name}</option>
            ))}
          </select>
        </label>
        <label>
          비교할 대상 (종목·지수)
          <select
            className="ds-select"
            value={seriesTarget}
            onChange={(event) => setData({ series_target: event.target.value })}
          >
            <PreservedOption value={seriesTarget} known={SERIES_TARGET_OPTIONS.map((option) => option.value)} />
            {SERIES_TARGET_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>{option.label}</option>
            ))}
          </select>
        </label>
        <label>
          봉 주기
          <select
            className="ds-select"
            value={seriesTimeframe}
            onChange={(event) => setData({ series_timeframe: event.target.value })}
          >
            <PreservedOption value={seriesTimeframe} known={SERIES_TIMEFRAME_OPTIONS.map((option) => option.value)} />
            {SERIES_TIMEFRAME_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>{option.label}</option>
            ))}
          </select>
        </label>
        <label>
          사용할 봉 기준
          <select
            className="ds-select"
            value={candleReference}
            onChange={(event) => setData({ candle_reference: event.target.value })}
          >
            <PreservedOption value={candleReference} known={CANDLE_REFERENCE_OPTIONS.map((option) => option.value)} />
            {CANDLE_REFERENCE_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>{option.label}</option>
            ))}
          </select>
        </label>
      </div>
    </>
  );
}

export function GraphEditor({
  state,
  onChange,
  onDraftError,
  focusNodeId,
}: {
  state: BuilderState;
  onChange: (state: BuilderState) => void;
  onDraftError: (error: string) => void;
  focusNodeId?: string | null;
}) {
  const [selected, select] = useState(""); const [kind, setKind] = useState<BuilderAlgorithmNodeKind>("condition"); const [error, setError] = useState(""); const [selectedEdge, selectEdge] = useState(""); const [backReasons, setBackReasons] = useState<GraphToStageReason[]>([]);
  const onDraftErrorRef = useRef(onDraftError);
  onDraftErrorRef.current = onDraftError;
  const a = state.algorithm, g = a.graph, node = g.nodes.find(n => n.id === selected);
  const graph = (updates: Partial<typeof g>) => onChange({ ...state, algorithm: { ...a, graph: { ...g, ...updates } } });
  const updateNode = (updates: Partial<NonNullable<typeof node>>) => graph({ nodes: g.nodes.map(n => n.id === selected ? { ...n, ...updates } : n) });
  useEffect(() => {
    setError("");
    onDraftErrorRef.current("");
  }, [selected]);
  useEffect(() => () => {
    onDraftErrorRef.current("");
  }, []);
  useEffect(() => {
    if (focusNodeId && g.nodes.some((item) => item.id === focusNodeId)) {
      select(focusNodeId);
      selectEdge("");
      window.requestAnimationFrame(() => {
        document.getElementById(`graph-node-${focusNodeId}`)?.scrollIntoView({ block: "center", inline: "center" });
      });
    }
    // Only react to an external focus request.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focusNodeId]);
  if (a.builderMode !== "algorithm_graph") return <div className="se-stack"><p>단계별 조건을 노드로 변환하여 연결을 편집할 수 있습니다.</p><button type="button" className="ds-btn ds-btn--secondary" onClick={() => {
    const next = createInitialAlgorithmState(state);
    const nodes = next.graph.nodes.map(n => ({ ...n, title: titles[n.title] ?? n.title }));
    const positions = autoLayout(nodes, next.graph.edges);
    const layouted = nodes.map(n => ({ ...n, position: positions[n.id] ?? n.position }));
    const existingEntrypoints = a.graph.entrypoints?.length
      ? a.graph.entrypoints
      : a.graph.entryTrigger
        ? [{ id: "trigger_bar_close", trigger: a.graph.entryTrigger }]
        : [];
    const preservedEntryTrigger = existingEntrypoints[0]?.trigger ?? a.graph.entryTrigger ?? next.graph.entryTrigger;
    const layoutNodeIds = new Set(layouted.map((n) => n.id));
    const fallbackTriggerId = layouted.find((n) => n.kind === "trigger")?.id ?? "trigger_bar_close";
    const preservedEntrypoints = existingEntrypoints.length > 0
      ? existingEntrypoints.map((ep) => ({ ...ep, id: layoutNodeIds.has(ep.id) ? ep.id : fallbackTriggerId }))
      : next.graph.entrypoints;
    const triggerDef = GRAPH_TRIGGER_DEFINITIONS.find((t) => t.value === preservedEntryTrigger);
    const syncedNodes = layouted.map((n) =>
      n.id === fallbackTriggerId && n.kind === "trigger"
        ? { ...n, title: triggerDef?.label ?? n.title, data: { ...(n.data ?? {}), trigger: preservedEntryTrigger } }
        : n,
    );
    const canvas = computeFitCanvas(layouted, DEFAULT_GRAPH_VIEWPORT.width, DEFAULT_GRAPH_VIEWPORT.height);
    onChange({
      ...state,
      algorithm: {
        ...a,
        builderMode: "algorithm_graph",
        graph: {
          ...next.graph,
          entryTrigger: preservedEntryTrigger,
          entrypoints: preservedEntrypoints,
          nodes: syncedNodes,
        },
        canvas,
      },
    });
  }}>노드 편집으로 전환</button></div>;
  const applyAutoLayout = (viewport: { width: number; height: number } = DEFAULT_GRAPH_VIEWPORT) => {
    const positions = autoLayout(g.nodes, g.edges);
    const layouted = g.nodes.map(n => ({ ...n, position: positions[n.id] ?? n.position }));
    const canvas = computeFitCanvas(layouted, viewport.width, viewport.height);
    onChange({ ...state, algorithm: { ...a, graph: { ...g, nodes: layouted }, canvas } });
  };
  const nodeData = (node?.data ?? {}) as Record<string, unknown>;
  const nodeTitle = (candidate: BuilderAlgorithmNode) => summarizeGraphNodeTitle(candidate, { nodes: g.nodes, edges: g.edges, indicators: state.indicators, runtimeParams: state.algorithm.runtimeParams });
  return <div className="se-stack">
    <details className="se-graph-help">
      <summary>수식 문법 도움말</summary>
      <p>조건식에는 비교, &amp;&amp; / || / ! (또는 and / or / not), 사칙 연산, 수학 함수(abs/round/floor/ceil/sqrt), 최근 N봉 연속 만족(all_true)/최근 N봉 중 1회 이상 만족(any_true), 거래일 요일(weekday())을 사용할 수 있습니다. 비교할 타 종목·지수 및 봉 기준은 지표 상세에서 설정합니다. 단계 편집으로 돌아가려면 표준 단계 구조로 무손실 복원되는 경우에만 가능하며, 불가하면 사유를 알려 드립니다.</p>
    </details>
    <GraphCanvas nodes={g.nodes} edges={g.edges} canvas={a.canvas} fitScope={state.metadata.id} indicators={state.indicators} runtimeParams={state.algorithm.runtimeParams} selectedNodeId={selected} selectedEdgeId={selectedEdge}
      onSelectNode={id => { select(id); if (id) selectEdge(""); }} onSelectEdge={id => { selectEdge(id); if (id) select(""); }}
      onMoveNode={(id, position) => graph({ nodes: g.nodes.map(n => n.id === id ? { ...n, position } : n) })}
      onCanvasChange={canvas => onChange({ ...state, algorithm: { ...a, canvas } })}
      onConnect={(source, target) => graph({ edges: [...g.edges, { id: `edge_${Date.now()}`, source, target, branch: "default" }] })}
      onAutoLayout={(viewport) => applyAutoLayout(viewport)} />
    {selectedEdge && g.edges.find(e => e.id === selectedEdge) && <div className="se-row" role="group" aria-label="선택한 연결">선택한 연결: {g.edges.find(e => e.id === selectedEdge)?.source} → {g.edges.find(e => e.id === selectedEdge)?.target} ({BRANCH_LABELS[g.edges.find(e => e.id === selectedEdge)?.branch ?? "default"]})<button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { graph({ edges: g.edges.filter(e => e.id !== selectedEdge) }); selectEdge(""); }}>선택한 연결 삭제</button></div>}
    <div className="se-row"><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => {
      const result = graphToStageBuilder(state);
      if (!result.ok) { setBackReasons(result.reasons); return; }
      setBackReasons([]); onChange({ ...state, indicators: result.indicators, entry: result.entry, trading: result.trading, exit: result.exit, algorithm: { ...a, builderMode: "stage_builder" } });
    }}>단계 편집(폼)으로 돌아가기</button></div>
    {backReasons.length > 0 && <div role="alert"><p>단계 편집으로 돌아갈 수 없습니다. 아래 항목을 정리하면 무손실로 전환할 수 있습니다.</p><ul>{backReasons.map((r, i) => <li key={i}>{r.nodeId ? `[노드 ${r.nodeId}] ` : ""}{r.edgeId ? `[연결 ${r.edgeId}] ` : ""}{r.message}</li>)}</ul></div>}
    <div className="se-row"><label>추가할 노드 종류<select className="ds-select" value={kind} onChange={e => setKind(e.target.value as typeof kind)}>{Object.entries(NODE_KIND_LABELS).map(([v, text]) => <option key={v} value={v}>{text}</option>)}</select></label><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { const id = `node_${Date.now()}`; graph({ nodes: [...g.nodes, { id, kind, title: NODE_KIND_LABELS[kind], position: { x: 60, y: 90 }, data: { ...DEFAULT_NODE_DATA[kind] } }] }); select(id); }}>노드 추가</button></div>
    <div className="se-row"><label>편집할 노드<select className="ds-select" value={selected} onChange={e => select(e.target.value)}><option value="">노드 선택</option>{g.nodes.map(n => <option key={n.id} value={n.id}>{nodeTitle(n)}</option>)}</select></label></div>
    {node && <fieldset key={node.id} className="se-stack"><legend>선택 노드</legend><label>노드 이름<input className="ds-input" value={node.title} onChange={e => updateNode({ title: e.target.value })} /></label><label>노드 종류<select className="ds-select" value={node.kind} onChange={e => { const nextKind = e.target.value as BuilderAlgorithmNodeKind; updateNode(nextKind === node.kind ? { kind: nextKind } : { kind: nextKind, data: { ...DEFAULT_NODE_DATA[nextKind] } }); }}>{Object.entries(NODE_KIND_LABELS).map(([v, text]) => <option key={v} value={v}>{text}</option>)}</select></label>
      {node.kind === "condition" && (nodeData.mode === "logic_group" ? (
        <>
          <label>
            논리 결합 방식
            <select
              className="ds-select"
              value={String(nodeData.logic ?? "AND")}
              onChange={e => updateNode({ data: { ...node.data, mode: "logic_group", logic: e.target.value } })}
            >
              <option value="AND">AND (모두 충족)</option>
              <option value="OR">OR (하나 이상 충족)</option>
            </select>
          </label>
          <label>
            결과 부정 (NOT)
            <select
              className="ds-select"
              value={nodeData.negate ? "true" : "false"}
              onChange={e => {
                const next = { ...node.data, mode: "logic_group" } as Record<string, unknown>;
                if (e.target.value === "true") next.negate = true;
                else delete next.negate;
                updateNode({ data: next });
              }}
            >
              <option value="false">유지</option>
              <option value="true">부정 (NOT)</option>
            </select>
          </label>
          <p className="ds-hint">연결된 여러 조건 노드의 결과를 하나로 결합하는 논리 그룹 노드입니다.</p>
        </>
      ) : (
        <>
          {nodeData.mode === "condition" && (
            <p className="ds-hint">단계 편집에서 변환된 구조화 조건 노드입니다. 아래 조건식을 입력하면 수식 모드로 전환됩니다.</p>
          )}
          <label>비교·논리·수학 조건식<input className="ds-input" value={String(nodeData.expression ?? "")} onChange={e => updateNode({ data: toExpressionConditionData(node.data, e.target.value) })} placeholder="close > open && close / open > 1.02" /></label>
          <p className="ds-hint">예: <code>gap.value &lt;= 90</code>, <code>close &gt; sma_20.value &amp;&amp; rsi_1.value &lt; 70</code></p>
        </>
      ))}
      {node.kind === "indicator" && <IndicatorNodeFields node={node} updateNode={updateNode} />}
      {node.kind === "action" && <label>매매 행동<select className="ds-select" value={String(nodeData.action ?? "")} onChange={e => updateNode({ data: { ...node.data, action: e.target.value } })}>{[["buy","매수"],["sell","매도"],["scale_in","추가매수"],["scale_out","분할매도"],["set_state","상태 갱신"]].map(([v,t]) => <option key={v} value={v}>{t}</option>)}</select></label>}
      {node.kind === "trigger" && <label>평가 시점<select className="ds-select" value={String(nodeData.trigger ?? "bar_close")} onChange={e => updateNode({ data: { ...node.data, trigger: e.target.value } })}>{GRAPH_TRIGGER_DEFINITIONS.map(t => <option key={t.value} value={t.value}>{t.label}</option>)}</select></label>}
      {node.kind === "state" && <label>상태 변수 이름<input className="ds-input" value={String(nodeData.variable ?? "")} onChange={e => updateNode({ data: { ...node.data, variable: e.target.value } })} /></label>}
      {node.kind === "risk" && <>
        <label>위험 규칙<select className="ds-select" value={String(nodeData.rule ?? "time_stop")} onChange={e => updateNode({ data: { ...node.data, rule: e.target.value } })}>{[["time_stop","시간 청산 (time_stop)"],["time_window_guard","시간대 보호 (time_window_guard)"],["stop_loss","손절 (stop_loss)"],["take_profit","익절 (take_profit)"],["trailing_stop","추적 손절 (trailing_stop)"],["break_even","본전 보호 (break_even)"]].map(([v,t]) => <option key={v} value={v}>{t}</option>)}</select></label>
        <label>최대 보유 봉 수<input className="ds-input" type="number" min={1} value={String(nodeData.max_bars ?? 10)} onChange={e => updateNode({ data: { ...node.data, max_bars: e.target.value === "" ? 1 : Number(e.target.value) } })} /></label>
        <label>허용 시작 시각 (HH:MM)<input className="ds-input" value={String(nodeData.after ?? "")} placeholder="예: 09:00" onChange={e => { const next = { ...node.data }; if (e.target.value === "") delete next.after; else next.after = e.target.value; updateNode({ data: next }); }} /></label>
        <label>허용 종료 시각 (HH:MM)<input className="ds-input" value={String(nodeData.before ?? "")} placeholder="예: 15:30" onChange={e => { const next = { ...node.data }; if (e.target.value === "") delete next.before; else next.before = e.target.value; updateNode({ data: next }); }} /></label>
      </>}
      {node.kind === "flow" && <>
        <label>흐름 제어<select className="ds-select" value={String(nodeData.flow ?? "if")} onChange={e => updateNode({ data: { ...node.data, flow: e.target.value } })}>{[["if","조건 분기 (if)"],["gate","게이트 (gate)"],["parallel","병렬 (parallel)"],["merge","합류 (merge)"],["trading_window","거래 시간대 (trading_window)"],["cooldown","쿨다운 (cooldown)"],["loop","반복 (loop)"]].map(([v,t]) => <option key={v} value={v}>{t}</option>)}</select></label>
        <label>봉 수 (bars)<input className="ds-input" type="number" min={1} value={String(nodeData.bars ?? "")} placeholder="미지정" onChange={e => { const next = { ...node.data }; if (e.target.value === "") delete next.bars; else next.bars = Number(e.target.value); updateNode({ data: next }); }} /></label>
      </>}
      <details><summary>고급: 노드 상세 JSON 직접 편집</summary><label>연산·계열 상세 (JSON)<textarea className="ds-input se-yaml" key={JSON.stringify(node.data)} rows={9} defaultValue={JSON.stringify(node.data ?? {}, null, 2)} onBlur={e => { try { const data: unknown = JSON.parse(e.target.value); if (!data || typeof data !== "object" || Array.isArray(data)) throw new Error(); updateNode({ data: data as Record<string, unknown> }); setError(""); onDraftError(""); } catch { setError("노드 상세를 JSON 객체로 입력해 주세요."); onDraftError("노드 상세를 JSON 객체로 입력해 주세요."); } }} /></label></details>
      <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { graph({ nodes: g.nodes.filter(n => n.id !== node.id), edges: g.edges.filter(e => e.source !== node.id && e.target !== node.id), entrypoints: g.entrypoints.filter(e => e.id !== node.id) }); select(""); setError(""); onDraftError(""); }}>선택 노드 삭제</button></fieldset>}
    {error && <p role="alert">{error}</p>}
    <fieldset className="se-stack"><legend>평가 시작 노드</legend>{g.entrypoints.map((ep, i) => <div className="se-row" key={i}><label>시작 노드<select className="ds-select" value={ep.id} onChange={e => graph({ entrypoints: g.entrypoints.map((p,j) => j === i ? { ...p, id: e.target.value } : p) })}>{g.nodes.map(n => <option key={n.id} value={n.id}>{nodeTitle(n)}</option>)}</select></label><label>평가 시점<select className="ds-select" value={ep.trigger} onChange={e => graph({ entrypoints: g.entrypoints.map((p,j) => j === i ? { ...p, trigger: e.target.value as typeof p.trigger } : p) })}>{GRAPH_TRIGGER_DEFINITIONS.map(t => <option key={t.value} value={t.value}>{t.label}</option>)}</select></label><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => graph({ entrypoints: g.entrypoints.filter((_,j) => j !== i) })}>시작 삭제</button></div>)}<button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { if (g.nodes[0]) graph({ entrypoints: [...g.entrypoints, { id: g.nodes[0].id, trigger: "bar_close" }] }); }}>평가 시작 추가</button></fieldset>
    <details className="se-graph-connections">
      <summary>연결 목록 표로 편집 펼치기 ({g.edges.length}개)</summary>
      <fieldset className="se-stack"><legend>노드 연결</legend>{g.edges.map((edge, i) => <div className="se-row" key={edge.id}><label>출발<select className="ds-select" value={edge.source} onChange={e => graph({ edges: g.edges.map((v,j) => j === i ? { ...v, source: e.target.value } : v) })}>{g.nodes.map(n => <option key={n.id} value={n.id}>{nodeTitle(n)}</option>)}</select></label><label>도착<select className="ds-select" value={edge.target} onChange={e => graph({ edges: g.edges.map((v,j) => j === i ? { ...v, target: e.target.value } : v) })}>{g.nodes.map(n => <option key={n.id} value={n.id}>{nodeTitle(n)}</option>)}</select></label><label>분기<select className="ds-select" value={edge.branch ?? "default"} onChange={e => graph({ edges: g.edges.map((v,j) => j === i ? { ...v, branch: e.target.value as BuilderAlgorithmEdgeBranch } : v) })}>{[["default","항상"],["true","참"],["false","거짓"],["loop","반복"]].map(([v,t]) => <option value={v} key={v}>{t}</option>)}</select></label><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => graph({ edges: g.edges.filter((_,j) => j !== i) })}>연결 삭제</button></div>)}<button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={g.nodes.length < 2} onClick={() => graph({ edges: [...g.edges, { id: `edge_${Date.now()}`, source: g.nodes[0].id, target: g.nodes[1].id, branch: "default" }] })}>연결 추가</button></fieldset>
    </details>
  </div>;
}
