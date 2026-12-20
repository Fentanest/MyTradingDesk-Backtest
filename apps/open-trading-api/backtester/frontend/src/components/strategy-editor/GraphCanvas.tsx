"use client";
import { useEffect, useRef, useState, type CSSProperties, type PointerEvent as ReactPointerEvent } from "react";
import type {
  BuilderAlgorithmCanvasState,
  BuilderAlgorithmEdge,
  BuilderAlgorithmEdgeBranch,
  BuilderAlgorithmNode,
  BuilderAlgorithmNodeKind,
} from "@/generated/frontend-shared/strategy/builder-types";
import {
  GRAPH_FIT_MAX_ZOOM,
  GRAPH_FIT_MIN_ZOOM,
  GRAPH_FIT_PADDING,
  GRAPH_NODE_HEIGHT,
  GRAPH_NODE_WIDTH,
  computeFitCanvas,
} from "@/lib/strategy-editor/graph-fit";
import {
  GRAPH_LEGEND_GROUPS,
  summarizeGraphNodeTitle,
} from "@/lib/strategy-editor/graph-node-summary";
import type { BuilderIndicator, BuilderRuntimeParam } from "@/generated/frontend-shared/strategy/builder-types";

export const NODE_WIDTH = GRAPH_NODE_WIDTH;
export const NODE_HEIGHT = GRAPH_NODE_HEIGHT;
export { computeFitCanvas };
const MIN_ZOOM = 0.25;
const MAX_ZOOM = 2;
const DEFAULT_VIEWPORT = { width: 870, height: 440 };

export const NODE_KIND_LABELS: Record<BuilderAlgorithmNodeKind, string> = {
  trigger: "평가 시점", indicator: "지표", condition: "조건·비교·연산", state: "상태 변수",
  action: "매매 행동", risk: "위험 관리", flow: "흐름 제어",
};
const NODE_KIND_COLORS: Record<BuilderAlgorithmNodeKind, string> = {
  trigger: "var(--ds-primary)", flow: "var(--ds-primary)",
  indicator: "var(--ds-warning)", condition: "var(--ds-warning)", state: "var(--ds-warning)",
  action: "var(--ds-success)", risk: "var(--ds-success)",
};
const LEGEND_COLORS: Record<string, string> = {
  when: "var(--ds-primary)", condition: "var(--ds-warning)", action: "var(--ds-success)",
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

export function computeFitViewport(
  nodes: readonly { position: { x: number; y: number } }[],
  viewportWidth: number,
  viewportHeight: number,
) {
  const width = Math.max(1, viewportWidth);
  const height = Math.max(1, viewportHeight);
  const base = computeFitCanvas(nodes, width, height);
  if (nodes.length === 0) return base;
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const node of nodes) {
    minX = Math.min(minX, node.position.x);
    minY = Math.min(minY, node.position.y);
    maxX = Math.max(maxX, node.position.x + NODE_WIDTH);
    maxY = Math.max(maxY, node.position.y + NODE_HEIGHT);
  }
  const boxWidth = Math.max(1, maxX - minX);
  const boxHeight = Math.max(1, maxY - minY);
  const availableWidth = Math.max(1, width - GRAPH_FIT_PADDING * 2);
  const availableHeight = Math.max(1, height - GRAPH_FIT_PADDING * 2);
  const rawZoom = Math.min(
    availableWidth / boxWidth,
    availableHeight / boxHeight,
    GRAPH_FIT_MAX_ZOOM,
  );
  if (rawZoom >= GRAPH_FIT_MIN_ZOOM) return base;
  // 2컬럼처럼 좁은 컨테이너에서도 모든 노드가 들어오도록 0.25까지 허용한다.
  const zoom = Math.min(
    GRAPH_FIT_MAX_ZOOM,
    Math.max(MIN_ZOOM, Math.floor(rawZoom * 100) / 100 || MIN_ZOOM),
  );
  return {
    x: Math.round((width - boxWidth * zoom) / 2 - minX * zoom),
    y: Math.round((height - boxHeight * zoom) / 2 - minY * zoom),
    zoom,
  };
}

export function GraphCanvas({
  nodes, edges, canvas, selectedNodeId, selectedEdgeId, fitScope = "", indicators = [], runtimeParams = [], onSelectNode, onSelectEdge, onMoveNode, onCanvasChange, onConnect, onAutoLayout,
}: {
  nodes: BuilderAlgorithmNode[]; edges: BuilderAlgorithmEdge[]; canvas: BuilderAlgorithmCanvasState; fitScope?: string;
  indicators?: readonly BuilderIndicator[]; runtimeParams?: readonly BuilderRuntimeParam[];
  selectedNodeId: string; selectedEdgeId: string;
  onSelectNode: (id: string) => void; onSelectEdge: (id: string) => void;
  onMoveNode: (id: string, position: Point) => void; onCanvasChange: (canvas: BuilderAlgorithmCanvasState) => void;
  onConnect: (source: string, target: string) => void;
  onAutoLayout: (viewport?: { width: number; height: number }) => void;
}) {
  const [drag, setDrag] = useState<Drag | null>(null);
  const [preview, setPreview] = useState<{ id: string; position: Point } | { pan: Point } | null>(null);
  const [connectFrom, setConnectFrom] = useState("");
  const dragRef = useRef<Drag | null>(null);
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const fittedKeyRef = useRef<string | null>(null);
  const userInteractedRef = useRef(false);
  const canvasRef = useRef(canvas);
  canvasRef.current = canvas;
  const nodesRef = useRef(nodes);
  nodesRef.current = nodes;
  const onCanvasChangeRef = useRef(onCanvasChange);
  onCanvasChangeRef.current = onCanvasChange;
  const zoom = canvas.zoom || 1;
  const pan = preview && "pan" in preview ? preview.pan : { x: canvas.x, y: canvas.y };
  const posOf = (n: BuilderAlgorithmNode): Point => (preview && "id" in preview && preview.id === n.id ? preview.position : n.position);
  const byId = new Map(nodes.map((n) => [n.id, n] as const));
  const setZoom = (value: number) => onCanvasChange({ ...canvas, zoom: Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Math.round(value * 100) / 100)) });
  const measureViewport = () => ({
    width: viewportRef.current?.clientWidth || DEFAULT_VIEWPORT.width,
    height: viewportRef.current?.clientHeight || DEFAULT_VIEWPORT.height,
  });
  const measuredViewport = () => {
    const width = viewportRef.current?.clientWidth ?? 0;
    const height = viewportRef.current?.clientHeight ?? 0;
    return width > 0 && height > 0 ? { width, height } : null;
  };
  const autoFit = (items: readonly BuilderAlgorithmNode[] = nodesRef.current) => {
    const size = measuredViewport();
    if (!size) return false;
    const next = computeFitViewport(items, size.width, size.height);
    const current = canvasRef.current;
    if (
      next.x === current.x &&
      next.y === current.y &&
      Math.abs(next.zoom - current.zoom) < 1e-9
    ) return true;
    canvasRef.current = next;
    onCanvasChangeRef.current(next);
    return true;
  };
  const fitToView = (items: readonly BuilderAlgorithmNode[] = nodes) => {
    const { width, height } = measureViewport();
    const next = computeFitViewport(items, width, height);
    canvasRef.current = next;
    onCanvasChangeRef.current(next);
  };
  const fitKey = `${fitScope}|${nodes.map((n) => n.id).join("|")}`;

  useEffect(() => {
    if (!nodes.length) { fittedKeyRef.current = ""; return; }
    if (fittedKeyRef.current === fitKey) return;
    fittedKeyRef.current = fitKey;
    userInteractedRef.current = false;
    // 실제 측정 크기가 있으면 즉시 맞추고, 0이면 ResizeObserver가 첫 실측 시점에 맞춘다.
    autoFit(nodes);
    // 노드 집합·문서가 처음 열리거나 바뀔 때만 맞춘다. 사용자의 패닝·줌·노드 이동은 fitKey를 바꾸지 않는다.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fitKey]);

  useEffect(() => {
    if (typeof ResizeObserver !== "undefined") {
      const el = viewportRef.current;
      if (!el) return;
      const observer = new ResizeObserver(() => {
        if (userInteractedRef.current) return;
        autoFit();
      });
      observer.observe(el);
      if (!userInteractedRef.current) autoFit();
      return () => observer.disconnect();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const begin = (d: Drag) => { dragRef.current = d; setDrag(d); };
  const onMove = (e: ReactPointerEvent) => {
    const d = dragRef.current; if (!d) return;
    const dx = e.clientX - d.startX, dy = e.clientY - d.startY;
    if (d.type === "node") {
      if (!d.moved && Math.abs(dx) + Math.abs(dy) < 3) return;
      d.moved = true;
      setPreview({ id: d.id, position: { x: Math.round(d.origin.x + dx / zoom), y: Math.round(d.origin.y + dy / zoom) } });
    } else {
      userInteractedRef.current = true;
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
    position: "absolute", width: 14, height: 14, minWidth: 0, minHeight: 0, padding: 0,
    boxSizing: "border-box", borderRadius: "9999px", top: NODE_HEIGHT / 2 - 7,
    border: "2px solid var(--ds-surface)",
    background: active ? "var(--ds-warning)" : "var(--ds-ink-muted)",
    cursor: "pointer",
  });

  return <div className="se-stack" data-testid="graph-canvas">
    <div className="se-row" role="toolbar" aria-label="그래프 캔버스 도구">
      <button type="button" className="ds-btn ds-btn--secondary" style={btn} aria-label="축소" onClick={() => { userInteractedRef.current = true; setZoom(zoom - 0.1); }}>-</button>
      <button type="button" className="ds-btn ds-btn--secondary" style={btn} aria-label="확대" onClick={() => { userInteractedRef.current = true; setZoom(zoom + 0.1); }}>+</button>
      <button type="button" className="ds-btn ds-btn--secondary" style={btn} aria-label="배율 100%" title="100%로 초기화" onClick={() => { userInteractedRef.current = true; onCanvasChange({ ...canvas, zoom: 1 }); }}>
        <span aria-live="polite">{Math.round(zoom * 100)}%</span>
      </button>
      <button type="button" className="ds-btn ds-btn--secondary" style={btn} onClick={() => { userInteractedRef.current = true; onCanvasChange({ ...canvas, x: 0, y: 0 }); }}>위치 초기화</button>
      <button type="button" className="ds-btn ds-btn--secondary" style={btn} onClick={() => { userInteractedRef.current = false; onAutoLayout(measureViewport()); }}>자동 정렬</button>
      <button type="button" className="ds-btn ds-btn--secondary" style={btn} onClick={() => { userInteractedRef.current = false; fitToView(); }}>전체 맞춤</button>
      {connectFrom && <span role="status">연결 대상 노드를 클릭하세요 (<button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setConnectFrom("")}>취소</button>)</span>}
    </div>
    <div style={{ display: "flex", flexWrap: "wrap", gap: 8, fontSize: 12 }} aria-label="범례">
      {GRAPH_LEGEND_GROUPS.map((group) => <span key={group.key}><span aria-hidden style={{ display: "inline-block", width: 10, height: 10, background: LEGEND_COLORS[group.key], marginRight: 4 }} />{group.label}</span>)}
    </div>
    <div
      ref={viewportRef}
      role="application" aria-label="전략 노드 그래프 캔버스"
      style={{ position: "relative", height: 440, overflow: "hidden", border: "1px solid var(--ds-hairline)", borderRadius: 8, background: "var(--ds-surface-sunken)", touchAction: "none", cursor: drag?.type === "pan" ? "grabbing" : "grab" }}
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
          const displayTitle = summarizeGraphNodeTitle(n, { nodes, edges, indicators, runtimeParams });
          const borderColor = sel ? color : "var(--ds-hairline-strong)";
          const borderWidth = sel ? 2 : 1;
          return <div
            key={n.id} id={`graph-node-${n.id}`} data-node-id={n.id} role="button" tabIndex={0} aria-pressed={sel} aria-label={`노드 ${displayTitle} (${NODE_KIND_LABELS[n.kind]})`}
            style={{ position: "absolute", left: p.x, top: p.y, width: NODE_WIDTH, height: NODE_HEIGHT, boxSizing: "border-box", padding: "6px 10px", borderRadius: 8, background: "var(--ds-surface)", color: "var(--ds-ink)", borderTop: `${borderWidth}px solid ${borderColor}`, borderRight: `${borderWidth}px solid ${borderColor}`, borderBottom: `${borderWidth}px solid ${borderColor}`, borderLeft: `6px solid ${color}`, boxShadow: sel ? `0 0 0 3px color-mix(in srgb, ${color} 35%, transparent)` : "0 1px 2px #0002", cursor: "move", userSelect: "none", overflow: "visible" }}
            onPointerDown={(e) => { e.stopPropagation(); (e.currentTarget as Element).setPointerCapture?.(e.pointerId); begin({ type: "node", id: n.id, startX: e.clientX, startY: e.clientY, origin: { ...n.position }, moved: false }); }}
            onClick={() => { if (connectFrom && connectFrom !== n.id) { onConnect(connectFrom, n.id); setConnectFrom(""); } else onSelectNode(n.id); }}
            onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); onSelectNode(n.id); } }}
          >
            <div style={{ fontSize: 10, color }}>{NODE_KIND_LABELS[n.kind]}</div>
            <div style={{ fontSize: 12, fontWeight: 600, whiteSpace: "nowrap", textOverflow: "ellipsis", overflow: "hidden" }}>{displayTitle}</div>
            <button type="button" className="se-graph-port" aria-label={`${displayTitle}에서 연결 시작`} title="여기서 연결 시작" style={{ ...portStyle(connectFrom === n.id), right: -7 }}
              onPointerDown={(e) => e.stopPropagation()} onClick={(e) => { e.stopPropagation(); setConnectFrom(connectFrom === n.id ? "" : n.id); }} />
          </div>;
        })}
      </div>
    </div>
  </div>;
}
