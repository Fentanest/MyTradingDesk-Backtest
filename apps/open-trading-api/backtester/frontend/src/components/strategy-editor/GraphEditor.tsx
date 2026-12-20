"use client";
import { useState } from "react";
import { createInitialAlgorithmState, graphToStageBuilder, type GraphToStageReason } from "@/generated/frontend-shared/strategy/algorithmGraph";
import { GRAPH_TRIGGER_DEFINITIONS } from "@/generated/frontend-shared/strategy/runtimeSupport";
import { GraphCanvas, autoLayout, BRANCH_LABELS } from "./GraphCanvas";
import { computeFitCanvas } from "@/lib/strategy-editor/graph-fit";
import type { BuilderState, BuilderAlgorithmNodeKind, BuilderAlgorithmEdgeBranch } from "@/generated/frontend-shared/strategy/builder-types";

const kinds: Record<BuilderAlgorithmNodeKind, string> = { trigger: "평가 시점", indicator: "지표", condition: "조건·비교·연산", state: "상태 변수", action: "매매 행동", risk: "위험 관리", flow: "흐름 제어" };
const titles: Record<string, string> = { "Entry Logic": "진입 조건 결합", "Trading Logic": "보유 중 조건 결합", "Exit Logic": "청산 조건 결합", "Risk Rules": "위험 규칙", "Bar Close Trigger": "봉 마감", "Buy Action": "매수", "Trading Action": "보유 중 행동", "Position State": "보유 상태", "Sell Action": "매도" };
const defaults: Record<BuilderAlgorithmNodeKind, Record<string, unknown>> = {
  trigger: { trigger: "bar_close" }, indicator: { indicator_id: "sma", alias: "average", params: { period: 20 }, series_target: "self", series_timeframe: "context", candle_reference: "last_closed" },
  condition: { mode: "expression", expression: "close > open" }, state: { state_action: "write", variable: "anchor", write_mode: "overwrite", write_expression: "close" },
  action: { action: "buy" }, risk: { mode: "risk" }, flow: { mode: "and" },
};
const VIEWPORT = { width: 870, height: 440 };
export function GraphEditor({ state, onChange, onDraftError }: { state: BuilderState; onChange: (state: BuilderState) => void; onDraftError: (error: string) => void }) {
  const [selected, select] = useState(""); const [kind, setKind] = useState<BuilderAlgorithmNodeKind>("condition"); const [error, setError] = useState(""); const [selectedEdge, selectEdge] = useState(""); const [backReasons, setBackReasons] = useState<GraphToStageReason[]>([]);
  const a = state.algorithm, g = a.graph, node = g.nodes.find(n => n.id === selected);
  const graph = (updates: Partial<typeof g>) => onChange({ ...state, algorithm: { ...a, graph: { ...g, ...updates } } });
  const updateNode = (updates: Partial<NonNullable<typeof node>>) => graph({ nodes: g.nodes.map(n => n.id === selected ? { ...n, ...updates } : n) });
  if (a.builderMode !== "algorithm_graph") return <div><p>단계별 조건을 노드로 변환하여 연결을 편집할 수 있습니다.</p><button type="button" className="ds-btn ds-btn--secondary" onClick={() => {
    const next = createInitialAlgorithmState(state);
    const nodes = next.graph.nodes.map(n => ({ ...n, title: titles[n.title] ?? n.title }));
    const positions = autoLayout(nodes, next.graph.edges);
    const layouted = nodes.map(n => ({ ...n, position: positions[n.id] ?? n.position }));
    const canvas = computeFitCanvas(layouted, VIEWPORT.width, VIEWPORT.height);
    onChange({ ...state, algorithm: { ...a, builderMode: "algorithm_graph", graph: { ...next.graph, nodes: layouted }, canvas } });
  }}>노드 편집으로 전환</button></div>;
  const applyAutoLayout = (viewport = VIEWPORT) => {
    const positions = autoLayout(g.nodes, g.edges);
    const layouted = g.nodes.map(n => ({ ...n, position: positions[n.id] ?? n.position }));
    const canvas = computeFitCanvas(layouted, viewport.width, viewport.height);
    onChange({ ...state, algorithm: { ...a, graph: { ...g, nodes: layouted }, canvas } });
  };
  return <div className="se-stack">
    <p>노드의 조건식에는 비교, && / || / ! (또는 and / or / not), 사칙 연산, 수학 함수(abs/round/floor/ceil/sqrt), 창 양화사(all_true/any_true), 거래일 요일(weekday())을 사용할 수 있습니다. 보조 계열의 대상·주기·확정봉은 지표 상세에서 설정합니다. 단계 편집으로 돌아가려면 표준 단계 구조로 무손실 복원되는 경우에만 가능하며, 불가하면 사유를 알려 드립니다.</p>
    <GraphCanvas nodes={g.nodes} edges={g.edges} canvas={a.canvas} fitScope={state.metadata.id} selectedNodeId={selected} selectedEdgeId={selectedEdge}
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
    <div className="se-row"><label>추가할 노드 종류<select className="ds-select" value={kind} onChange={e => setKind(e.target.value as typeof kind)}>{Object.entries(kinds).map(([v, text]) => <option key={v} value={v}>{text}</option>)}</select></label><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { const id = `node_${Date.now()}`; graph({ nodes: [...g.nodes, { id, kind, title: kinds[kind], position: { x: 60, y: 90 }, data: { ...defaults[kind] } }] }); select(id); }}>노드 추가</button></div>
    <div className="se-row"><label>편집할 노드<select className="ds-select" value={selected} onChange={e => select(e.target.value)}><option value="">노드 선택</option>{g.nodes.map(n => <option key={n.id} value={n.id}>{n.title || n.id}</option>)}</select></label></div>
    {node && <fieldset key={node.id} className="se-stack"><legend>선택 노드</legend><label>노드 이름<input className="ds-input" value={node.title} onChange={e => updateNode({ title: e.target.value })} /></label><label>노드 종류<select className="ds-select" value={node.kind} onChange={e => updateNode({ kind: e.target.value as typeof kind })}>{Object.entries(kinds).map(([v, text]) => <option key={v} value={v}>{text}</option>)}</select></label>
      {node.kind === "condition" && <label>비교·논리·수학 조건식<input className="ds-input" value={String(node.data?.expression ?? "")} onChange={e => updateNode({ data: { ...node.data, mode: "expression", expression: e.target.value } })} placeholder="close > open && close / open > 1.02" /></label>}
      {node.kind === "indicator" && <div className="se-row">{[["indicator_id","지표 식별자"],["alias","지표 별칭"],["series_target","자료 대상"],["series_timeframe","자료 주기"],["candle_reference","사용할 봉"],["output","출력값"]].map(([key,label]) => <label key={key}>{label}<input className="ds-input" value={String(node.data?.[key] ?? "")} onChange={e => updateNode({ data: { ...node.data, [key]: e.target.value } })} /></label>)}</div>}
      {node.kind === "action" && <label>매매 행동<select className="ds-select" value={String(node.data?.action ?? "")} onChange={e => updateNode({ data: { ...node.data, action: e.target.value } })}>{[["buy","매수"],["sell","매도"],["set_state","상태 갱신"]].map(([v,t]) => <option key={v} value={v}>{t}</option>)}</select></label>}
      {node.kind === "state" && <label>상태 변수 이름<input className="ds-input" value={String(node.data?.variable ?? "")} onChange={e => updateNode({ data: { ...node.data, variable: e.target.value } })} /></label>}
      <details><summary>고급: 노드 상세 JSON 직접 편집</summary><label>연산·계열 상세 (JSON)<textarea className="ds-input se-yaml" key={JSON.stringify(node.data)} rows={9} defaultValue={JSON.stringify(node.data ?? {}, null, 2)} onBlur={e => { try { const data: unknown = JSON.parse(e.target.value); if (!data || typeof data !== "object" || Array.isArray(data)) throw new Error(); updateNode({ data: data as Record<string, unknown> }); setError(""); onDraftError(""); } catch { setError("노드 상세를 JSON 객체로 입력해 주세요."); onDraftError("노드 상세를 JSON 객체로 입력해 주세요."); } }} /></label></details>
      <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { graph({ nodes: g.nodes.filter(n => n.id !== node.id), edges: g.edges.filter(e => e.source !== node.id && e.target !== node.id), entrypoints: g.entrypoints.filter(e => e.id !== node.id) }); select(""); setError(""); onDraftError(""); }}>선택 노드 삭제</button></fieldset>}
    {error && <p role="alert">{error}</p>}
    <fieldset className="se-stack"><legend>평가 시작 노드</legend>{g.entrypoints.map((ep, i) => <div className="se-row" key={i}><label>시작 노드<select className="ds-select" value={ep.id} onChange={e => graph({ entrypoints: g.entrypoints.map((p,j) => j === i ? { ...p, id: e.target.value } : p) })}>{g.nodes.map(n => <option key={n.id} value={n.id}>{n.title || n.id}</option>)}</select></label><label>평가 시점<select className="ds-select" value={ep.trigger} onChange={e => graph({ entrypoints: g.entrypoints.map((p,j) => j === i ? { ...p, trigger: e.target.value as typeof p.trigger } : p) })}>{GRAPH_TRIGGER_DEFINITIONS.map(t => <option key={t.value} value={t.value}>{t.label}</option>)}</select></label><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => graph({ entrypoints: g.entrypoints.filter((_,j) => j !== i) })}>시작 삭제</button></div>)}<button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { if (g.nodes[0]) graph({ entrypoints: [...g.entrypoints, { id: g.nodes[0].id, trigger: "bar_close" }] }); }}>평가 시작 추가</button></fieldset>
    <fieldset className="se-stack"><legend>노드 연결</legend>{g.edges.map((edge, i) => <div className="se-row" key={edge.id}><label>출발<select className="ds-select" value={edge.source} onChange={e => graph({ edges: g.edges.map((v,j) => j === i ? { ...v, source: e.target.value } : v) })}>{g.nodes.map(n => <option key={n.id} value={n.id}>{n.title || n.id}</option>)}</select></label><label>도착<select className="ds-select" value={edge.target} onChange={e => graph({ edges: g.edges.map((v,j) => j === i ? { ...v, target: e.target.value } : v) })}>{g.nodes.map(n => <option key={n.id} value={n.id}>{n.title || n.id}</option>)}</select></label><label>분기<select className="ds-select" value={edge.branch ?? "default"} onChange={e => graph({ edges: g.edges.map((v,j) => j === i ? { ...v, branch: e.target.value as BuilderAlgorithmEdgeBranch } : v) })}>{[["default","항상"],["true","참"],["false","거짓"],["loop","반복"]].map(([v,t]) => <option value={v} key={v}>{t}</option>)}</select></label><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => graph({ edges: g.edges.filter((_,j) => j !== i) })}>연결 삭제</button></div>)}<button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={g.nodes.length < 2} onClick={() => graph({ edges: [...g.edges, { id: `edge_${Date.now()}`, source: g.nodes[0].id, target: g.nodes[1].id, branch: "default" }] })}>연결 추가</button></fieldset>
  </div>;
}
