"use client";
import { useRef, useState, type CSSProperties, type PointerEvent as ReactPointerEvent } from "react";
import type {
  BuilderAlgorithmCanvasState,
  BuilderAlgorithmEdge,
  BuilderAlgorithmEdgeBranch,
  BuilderAlgorithmNode,
  BuilderAlgorithmNodeKind,
} from "@/generated/frontend-shared/strategy/builder-types";

export const NODE_WIDTH = 180;
export const NODE_HEIGHT = 56;
const MIN_ZOOM = 0.3;
const MAX_ZOOM = 2;

export const NODE_KIND_LABELS: Record<BuilderAlgorithmNodeKind, string> = {
  trigger: "평가 시점", indicator: "지표", condition: "조건·비교·연산", state: "상태 변수",
  action: "매매 행동", risk: "위험 관리", flow: "흐름 제어",
};
const NODE_KIND_COLORS: Record<BuilderAlgorithmNodeKind, string> = {
  trigger: "#8b5cf6", indicator: "#0ea5e9", condition: "#f59e0b", state: "#14b8a6",
  action: "#22c55e", risk: "#ef4444", flow: "#64748b",
};
export const BRANCH_LABELS: Record<BuilderAlgorithmEdgeBranch, string> = { default: "항상", true: "참", false: "거짓", loop: "반복" };
const BRANCH_COLORS: Record<BuilderAlgorithmEdgeBranch, string> = { default: "#94a3b8", true: "#22c55e", false: "#ef4444", loop: "#f97316" };

type Point = { x: number; y: number };
type Drag =
  | { type: "node"; id: string; startX: number; startY: number; origin: Point; moved: boolean }
  | { type: "pan"; startX: number; startY: number; origin: Point };

export function autoLayout(nodes: BuilderAlgorithmNode[], edges: BuilderAlgorithmEdge[]): Record<string, Point> {
  const ids = new Set(nodes.map((n) => n.id));
  const depth = new Map<string, number>(nodes.map((n) => [n.id, 0]));
  // 순환(loop)에서 무한 반복하지 않도록 노드 수만큼만 완화한다.
  for (let pass = 0; pass < nodes.length; pass += 1) {
    let changed = false;
    for (const e of edges) {
      if (e.branch === "loop" || !ids.has(e.source) || !ids.has(e.target)) continue;
      const next = (depth.get(e.source) ?? 0) + 1;
      if (next > (depth.get(e.target) ?? 0) && next <= nodes.length) { depth.set(e.target, next); changed = true; }
    }
    if (!changed) break;
  }
  const rows = new Map<number, number>();
  const out: Record<string, Point> = {};
  for (const n of nodes) {
    const d = depth.get(n.id) ?? 0; const row = rows.get(d) ?? 0; rows.set(d, row + 1);
    out[n.id] = { x: 40 + d * (NODE_WIDTH + 60), y: 30 + row * (NODE_HEIGHT + 34) };
  }
  return out;
}

export function GraphCanvas({
  nodes, edges, canvas, selectedNodeId, selectedEdgeId, onSelectNode, onSelectEdge, onMoveNode, onCanvasChange, onConnect, onAutoLayout,
}: {
  nodes: BuilderAlgorithmNode[]; edges: BuilderAlgorithmEdge[]; canvas: BuilderAlgorithmCanvasState;
  selectedNodeId: string; selectedEdgeId: string;
  onSelectNode: (id: string) => void; onSelectEdge: (id: string) => void;
  onMoveNode: (id: string, position: Point) => void; onCanvasChange: (canvas: BuilderAlgorithmCanvasState) => void;
  onConnect: (source: string, target: string) => void; onAutoLayout: () => void;
}) {
  const [drag, setDrag] = useState<Drag | null>(null);
  const [preview, setPreview] = useState<{ id: string; position: Point } | { pan: Point } | null>(null);
  const [connectFrom, setConnectFrom] = useState("");
  const dragRef = useRef<Drag | null>(null);
  const zoom = canvas.zoom || 1;
  const pan = preview && "pan" in preview ? preview.pan : { x: canvas.x, y: canvas.y };
  const posOf = (n: BuilderAlgorithmNode): Point => (preview && "id" in preview && preview.id === n.id ? preview.position : n.position);
  const byId = new Map(nodes.map((n) => [n.id, n] as const));
  const setZoom = (value: number) => onCanvasChange({ ...canvas, zoom: Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Math.round(value * 100) / 100)) });

  const begin = (d: Drag) => { dragRef.current = d; setDrag(d); };
  const onMove = (e: ReactPointerEvent) => {
    const d = dragRef.current; if (!d) return;
    const dx = e.clientX - d.startX, dy = e.clientY - d.startY;
    if (d.type === "node") {
      if (!d.moved && Math.abs(dx) + Math.abs(dy) < 3) return;
      d.moved = true;
      setPreview({ id: d.id, position: { x: Math.round(d.origin.x + dx / zoom), y: Math.round(d.origin.y + dy / zoom) } });
    } else {
      setPreview({ pan: { x: Math.round(d.origin.x + dx), y: Math.round(d.origin.y + dy) } });
    }
  };
  const end = () => {
    const d = dragRef.current; dragRef.current = null; setDrag(null);
    if (d && preview) {
      if (d.type === "node" && "id" in preview) onMoveNode(preview.id, preview.position);
      else if (d.type === "pan" && "pan" in preview) onCanvasChange({ ...canvas, x: preview.pan.x, y: preview.pan.y });
    }
    setPreview(null);
  };

  const btn: CSSProperties = { padding: "2px 8px" };
  const portStyle = (active: boolean): CSSProperties => ({
    position: "absolute", width: 14, height: 14, borderRadius: "50%", top: NODE_HEIGHT / 2 - 7, border: "2px solid #fff",
    background: active ? "#f97316" : "#475569", cursor: "pointer", padding: 0,
  });

  return <div className="se-stack" data-testid="graph-canvas">
    <div className="se-row" role="toolbar" aria-label="그래프 캔버스 도구">
      <button type="button" className="ds-btn ds-btn--secondary" style={btn} aria-label="축소" onClick={() => setZoom(zoom - 0.1)}>-</button>
      <button type="button" className="ds-btn ds-btn--secondary" style={btn} aria-label="확대" onClick={() => setZoom(zoom + 0.1)}>+</button>
      <button type="button" className="ds-btn ds-btn--secondary" style={btn} aria-label="배율 100%" onClick={() => onCanvasChange({ ...canvas, zoom: 1 })}>100%</button>
      <span aria-live="polite">{Math.round(zoom * 100)}%</span>
      <button type="button" className="ds-btn ds-btn--secondary" style={btn} onClick={() => onCanvasChange({ ...canvas, x: 0, y: 0 })}>위치 초기화</button>
      <button type="button" className="ds-btn ds-btn--secondary" style={btn} onClick={onAutoLayout}>자동 정렬</button>
      {connectFrom && <span role="status">연결 대상 노드를 클릭하세요 (<button type="button" onClick={() => setConnectFrom("")}>취소</button>)</span>}
    </div>
    <div style={{ display: "flex", flexWrap: "wrap", gap: 8, fontSize: 12 }} aria-label="범례">
      {(Object.keys(NODE_KIND_LABELS) as BuilderAlgorithmNodeKind[]).map((k) => <span key={k}><span aria-hidden style={{ display: "inline-block", width: 10, height: 10, background: NODE_KIND_COLORS[k], marginRight: 4 }} />{NODE_KIND_LABELS[k]}</span>)}
    </div>
    <div
      role="application" aria-label="전략 노드 그래프 캔버스"
      style={{ position: "relative", height: 440, overflow: "hidden", border: "1px solid var(--ds-border, #cbd5e1)", borderRadius: 8, background: "var(--ds-surface-2, #f8fafc)", touchAction: "none", cursor: drag?.type === "pan" ? "grabbing" : "grab" }}
      onPointerMove={onMove} onPointerUp={end} onPointerCancel={end}
      onPointerDown={(e) => { if (e.target === e.currentTarget || (e.target as HTMLElement).dataset?.canvasBg) { onSelectNode(""); onSelectEdge(""); begin({ type: "pan", startX: e.clientX, startY: e.clientY, origin: { x: pan.x, y: pan.y } }); (e.currentTarget as Element).setPointerCapture?.(e.pointerId); } }}
    >
      <div data-canvas-bg="1" style={{ position: "absolute", left: 0, top: 0, width: 4000, height: 3000, transformOrigin: "0 0", transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})` }}>
        <svg width={4000} height={3000} style={{ position: "absolute", left: 0, top: 0, overflow: "visible" }} data-canvas-bg="1">
          <defs>
            {(Object.keys(BRANCH_COLORS) as BuilderAlgorithmEdgeBranch[]).map((b) => <marker key={b} id={`arrow-${b}`} viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0 0L10 5L0 10z" fill={BRANCH_COLORS[b]} /></marker>)}
          </defs>
          {edges.map((edge) => {
            const s = byId.get(edge.source), t = byId.get(edge.target); if (!s || !t) return null;
            const sp = posOf(s), tp = posOf(t), branch = edge.branch ?? "default";
            const x1 = sp.x + NODE_WIDTH, y1 = sp.y + NODE_HEIGHT / 2, x2 = tp.x, y2 = tp.y + NODE_HEIGHT / 2;
            const dx = Math.max(40, Math.abs(x2 - x1) / 2);
            const mx = (x1 + x2) / 2, my = (y1 + y2) / 2, sel = edge.id === selectedEdgeId;
            return <g key={edge.id} onPointerDown={(e) => { e.stopPropagation(); onSelectEdge(edge.id); }} style={{ cursor: "pointer" }}>
              <path d={`M${x1},${y1} C${x1 + dx},${y1} ${x2 - dx},${y2} ${x2},${y2}`} fill="none" stroke={BRANCH_COLORS[branch]} strokeWidth={sel ? 4 : 2} strokeDasharray={branch === "loop" ? "6 4" : undefined} markerEnd={`url(#arrow-${branch})`} />
              <path d={`M${x1},${y1} C${x1 + dx},${y1} ${x2 - dx},${y2} ${x2},${y2}`} fill="none" stroke="transparent" strokeWidth={14} />
              <g transform={`translate(${mx},${my})`}><rect x={-16} y={-10} width={32} height={20} rx={10} fill={BRANCH_COLORS[branch]} /><text textAnchor="middle" dy="4" fontSize="11" fill="#fff">{BRANCH_LABELS[branch]}</text></g>
            </g>;
          })}
        </svg>
        {nodes.map((n) => {
          const p = posOf(n), sel = n.id === selectedNodeId, color = NODE_KIND_COLORS[n.kind];
          return <div
            key={n.id} role="button" tabIndex={0} aria-pressed={sel} aria-label={`노드 ${n.title || n.id} (${NODE_KIND_LABELS[n.kind]})`}
            style={{ position: "absolute", left: p.x, top: p.y, width: NODE_WIDTH, height: NODE_HEIGHT, boxSizing: "border-box", padding: "6px 10px", borderRadius: 8, background: "var(--ds-surface, #fff)", color: "var(--ds-text, #0f172a)", borderLeft: `6px solid ${color}`, border: `${sel ? 2 : 1}px solid ${sel ? color : "#cbd5e1"}`, boxShadow: sel ? `0 0 0 3px ${color}55` : "0 1px 2px #0002", cursor: "move", userSelect: "none", overflow: "hidden" }}
            onPointerDown={(e) => { e.stopPropagation(); (e.currentTarget as Element).setPointerCapture?.(e.pointerId); begin({ type: "node", id: n.id, startX: e.clientX, startY: e.clientY, origin: { ...n.position }, moved: false }); }}
            onClick={() => { if (connectFrom && connectFrom !== n.id) { onConnect(connectFrom, n.id); setConnectFrom(""); } else onSelectNode(n.id); }}
            onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); onSelectNode(n.id); } }}
          >
            <div style={{ fontSize: 10, color }}>{NODE_KIND_LABELS[n.kind]}</div>
            <div style={{ fontSize: 12, fontWeight: 600, whiteSpace: "nowrap", textOverflow: "ellipsis", overflow: "hidden" }}>{n.title || n.id}</div>
            <button type="button" aria-label={`${n.title || n.id}에서 연결 시작`} title="여기서 연결 시작" style={{ ...portStyle(connectFrom === n.id), right: -7 }}
              onPointerDown={(e) => e.stopPropagation()} onClick={(e) => { e.stopPropagation(); setConnectFrom(connectFrom === n.id ? "" : n.id); }} />
          </div>;
        })}
      </div>
    </div>
  </div>;
}
